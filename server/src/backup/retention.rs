use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::config::Config;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

use super::create::create_dump;

/// Apply the retention policy: delete archives beyond the newest
/// `retention_count` and any archive older than `retention_days` (when set).
/// Files are removed together with their rows; results are logged.
pub async fn prune_backups(pool: &PgPool, config: &Config) -> ApiResult<Vec<String>> {
    let settings: (i32, i32) =
        sqlx::query_as("SELECT retention_count, retention_days FROM backup_settings WHERE id")
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;
    let (retention_count, retention_days) = settings;

    let mut doomed: Vec<(Uuid, String)> = Vec::new();

    if retention_count > 0 {
        // Keep the newest `retention_count` archives; everything ranked after
        // them is removable. A window avoids the off-by-one (and the tie
        // ambiguity) of comparing against the Nth timestamp.
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            r#"
            SELECT id, filename FROM (
                SELECT id, filename,
                       row_number() OVER (ORDER BY created_at DESC, id) AS rank
                FROM backups
            ) ranked
            WHERE rank > $1
            "#,
        )
        .bind(retention_count)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        doomed.extend(rows);
    }

    if retention_days > 0 {
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id, filename FROM backups WHERE created_at < now() - ($1::int * INTERVAL '1 day')",
        )
        .bind(retention_days)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        doomed.extend(rows);
    }

    doomed.sort_by_key(|(id, _)| *id);
    doomed.dedup_by_key(|(id, _)| *id);

    let mut removed = Vec::new();
    for (id, filename) in doomed {
        // Destination copies go with the archive, or extra destinations grow
        // without bound (the rows cascade; the files never did).
        super::remove_backup_files(pool, config, id, &filename).await;
        if sqlx::query("DELETE FROM backups WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await
            .is_ok()
        {
            removed.push(filename);
        }
    }
    if !removed.is_empty() {
        tracing::info!(count = removed.len(), "backup retention pruned archives");
    }
    Ok(removed)
}

// ---------------------------------------------------------------------------
// Phase 9 scheduler (in-process tokio task, still one deployable)
// ---------------------------------------------------------------------------

/// Background loop: every minute, run a scheduled backup when the configured
/// interval has elapsed, then apply retention. Errors are logged and recorded
/// in `backup_settings.last_run_status`; they never crash the server.
pub async fn scheduler_loop(state: AppState) {
    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(60));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first tick resolves immediately; skip it so startup is not delayed
    // by a dump.
    ticker.tick().await;
    loop {
        ticker.tick().await;
        if let Err(e) = scheduler_tick(&state).await {
            tracing::warn!(error = %e, "backup scheduler tick failed");
        }
    }
}

async fn scheduler_tick(state: &AppState) -> ApiResult<()> {
    let row: Option<(bool, i32, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT schedule_enabled, interval_hours, last_run_at FROM backup_settings WHERE id",
    )
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let Some((enabled, interval_hours, last_run_at)) = row else {
        return Ok(());
    };
    if !enabled {
        return Ok(());
    }

    let due = match last_run_at {
        None => true,
        Some(last) => Utc::now() - last >= chrono::Duration::hours(i64::from(interval_hours)),
    };
    if !due {
        return Ok(());
    }

    // Remember the previous status so recovery after a failure can alert too.
    let previous: Option<(Option<String>,)> =
        sqlx::query_as("SELECT last_run_status FROM backup_settings WHERE id")
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let previous_failed = previous
        .and_then(|(s,)| s)
        .as_deref()
        .is_some_and(|s| s == "failed");

    match create_dump(&state.pool, &state.config, "scheduled", None).await {
        Ok(dump) => {
            tracing::info!(filename = %dump.filename, size = dump.size_bytes, "scheduled backup completed");
            let _ = sqlx::query(
                "UPDATE backup_settings SET last_run_at = now(), last_run_status = 'completed', updated_at = now() WHERE id",
            )
            .execute(&state.pool)
            .await;
            if previous_failed {
                notify_alert(
                    &state.config,
                    "backup.recovered",
                    Some(serde_json::json!({ "filename": dump.filename })),
                )
                .await;
            }
            prune_backups(&state.pool, &state.config).await?;
        }
        Err(e) => {
            tracing::error!(error = %e, "scheduled backup failed");
            let _ = sqlx::query(
                "UPDATE backup_settings SET last_run_at = now(), last_run_status = 'failed', updated_at = now() WHERE id",
            )
            .execute(&state.pool)
            .await;
            notify_alert(
                &state.config,
                "backup.failed",
                Some(serde_json::json!({ "error": e.to_string() })),
            )
            .await;
        }
    }
    Ok(())
}

/// Best-effort webhook alert (ROS_ALERT_WEBHOOK): POSTs a JSON payload on
/// scheduled-backup failure and on recovery after a failure. Uses `curl`
/// (same shell-out style as pg_dump/psql — no HTTP client dependency);
/// never blocks backups — a broken webhook is logged, not fatal.
async fn notify_alert(config: &Config, event: &str, details: Option<serde_json::Value>) {
    let Some(url) = config.alert_webhook.as_deref() else {
        return;
    };
    let payload = serde_json::json!({
        "event": event,
        "source": "restaurant-os-backup-scheduler",
        "at": chrono::Utc::now().to_rfc3339(),
        "details": details.unwrap_or(serde_json::Value::Null),
    });
    let output = tokio::process::Command::new("curl")
        .arg("--silent")
        .arg("--show-error")
        .arg("--max-time")
        .arg("10")
        .arg("--request")
        .arg("POST")
        .arg("--header")
        .arg("Content-Type: application/json")
        .arg("--data")
        .arg(payload.to_string())
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .await;
    match output {
        Ok(out) if out.status.success() => {
            tracing::info!(event, "backup alert delivered");
        }
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr);
            tracing::warn!(event, status = %out.status, err = err.trim(), "backup alert failed");
        }
        Err(e) => {
            tracing::warn!(event, error = %e, "backup alert spawn failed (is curl installed?)");
        }
    }
}

// ---------------------------------------------------------------------------
// HTTP — archives
// ---------------------------------------------------------------------------
