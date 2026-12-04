//! Backup registry and lifecycle (Phase 6) + scheduling, retention,
//! destinations and verified restore drills (Phase 9).
//!
//! The server runs `pg_dump --format=plain` (restorable with plain `psql`)
//! into `ROS_BACKUP_DIR`, records the file with size/sha256, streams it back
//! for download and copies it to the configured extra destinations.
//!
//! Restore is never an API action: restoring into the live database must stay
//! a deliberate, offline operator step (docs/OPERATIONS.md §5). What the API
//! *can* do is prove that an archive is restorable: `POST
//! /system/backups/{id}/verify-restore` restores the dump into a throw-away
//! database with `psql`, checks the schema version and row counts, drops the
//! scratch database and records the outcome in `restore_drills`.
//!
//! PITR is deliberately NOT claimed. `/system/backups/pitr-status` reports
//! what PostgreSQL itself says (archive_mode, wal_level, archiver health) and
//! how many restore drills actually passed — an operator who has not run a
//! drill will not see a green "recoverable" story.

use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::config::Config;
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{created, ok, Paged};
use crate::state::{AppState, RequestId};

fn actor(auth: &AuthContext) -> AuditActor {
    AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    }
}

fn safe_filename(base: &str) -> String {
    format!("{}-{}", base, chrono::Utc::now().format("%Y%m%d-%H%M%S"))
}

// ---------------------------------------------------------------------------
// Dump creation (shared by the manual endpoint and the scheduler)
// ---------------------------------------------------------------------------

pub struct DumpResult {
    pub id: Uuid,
    pub filename: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub duration_ms: i32,
}

/// Run pg_dump into `config.backup_dir`, record the archive, and fan it out to
/// the enabled extra destinations. A failed dump is recorded with status
/// `failed` and returned as an error — never silently swallowed.
pub async fn create_dump(
    pool: &PgPool,
    config: &Config,
    kind: &str,
    created_by: Option<Uuid>,
) -> ApiResult<DumpResult> {
    std::fs::create_dir_all(&config.backup_dir)
        .map_err(|e| ApiError::Internal(format!("backup dir: {e}")))?;

    let url = url::Url::parse(&config.database_url)
        .map_err(|e| ApiError::Internal(format!("database url: {e}")))?;
    let host = url.host_str().unwrap_or("localhost").to_string();
    let port = url.port().unwrap_or(5432);
    let dbname = url.path().trim_start_matches('/').to_string();
    let username = url.username().to_string();
    let password = url.password().unwrap_or("").to_string();

    let filename = safe_filename("restaurant-os-backup");
    let path = std::path::Path::new(&config.backup_dir).join(&filename);

    let started = std::time::Instant::now();
    let mut cmd = tokio::process::Command::new(&config.pg_dump_path);
    cmd.arg("--host")
        .arg(&host)
        .arg("--port")
        .arg(port.to_string())
        .arg("--username")
        .arg(&username)
        .arg("--format=plain")
        .arg("--no-owner")
        .arg("--file")
        .arg(&path)
        .arg(&dbname)
        .env("PGPASSWORD", &password)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());

    let output = cmd
        .output()
        .await
        .map_err(|e| ApiError::Internal(format!("pg_dump spawn: {e}")))?;
    let duration_ms = started.elapsed().as_millis() as i32;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr)
            .lines()
            .last()
            .unwrap_or("pg_dump failed")
            .to_string();
        sqlx::query(
            "INSERT INTO backups (filename, size_bytes, sha256, kind, status, error, duration_ms, created_by) VALUES ($1, 0, '', $2, 'failed', $3, $4, $5)",
        )
        .bind(&filename)
        .bind(kind)
        .bind(&err)
        .bind(duration_ms)
        .bind(created_by)
        .execute(pool)
        .await
        .map_err(ApiError::from)?;
        tracing::error!(filename = %filename, error = %err, "backup failed");
        return Err(ApiError::Internal(format!("backup failed: {err}")));
    }

    let bytes =
        std::fs::read(&path).map_err(|e| ApiError::Internal(format!("backup read: {e}")))?;
    let size = bytes.len() as i64;
    let sha = hex::encode(Sha256::digest(&bytes));

    let id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO backups (filename, size_bytes, sha256, kind, status, duration_ms, created_by)
        VALUES ($1, $2, $3, $4, 'completed', $5, $6) RETURNING id
        "#,
    )
    .bind(&filename)
    .bind(size)
    .bind(&sha)
    .bind(kind)
    .bind(duration_ms)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;

    copy_to_destinations(pool, config, id, &filename, &sha).await;

    Ok(DumpResult {
        id,
        filename,
        size_bytes: size,
        sha256: sha,
        duration_ms,
    })
}

/// Copy a completed archive to every enabled destination. Failures are
/// recorded per destination and logged; they never invalidate the primary
/// backup, which already succeeded.
async fn copy_to_destinations(
    pool: &PgPool,
    config: &Config,
    backup_id: Uuid,
    filename: &str,
    sha: &str,
) {
    let dests: Vec<(Uuid, String, String)> =
        match sqlx::query_as("SELECT id, label, path FROM backup_destinations WHERE enabled")
            .fetch_all(pool)
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                tracing::warn!(error = %e, "could not load backup destinations");
                return;
            }
        };

    let source = std::path::Path::new(&config.backup_dir).join(filename);
    for (id, label, dest_path) in dests {
        let target_dir = std::path::Path::new(&dest_path);
        let target = target_dir.join(filename);
        let result = async {
            tokio::fs::create_dir_all(target_dir)
                .await
                .map_err(|e| e.to_string())?;
            tokio::fs::copy(&source, &target)
                .await
                .map_err(|e| e.to_string())?;
            let copied = tokio::fs::read(&target).await.map_err(|e| e.to_string())?;
            let copied_sha = hex::encode(Sha256::digest(&copied));
            if copied_sha != sha {
                return Err(format!("checksum mismatch after copy to {label}"));
            }
            Ok::<(), String>(())
        }
        .await;

        match result {
            Ok(()) => {
                let _ = sqlx::query(
                    r#"
                    INSERT INTO backup_copies (backup_id, destination_id, status, sha256)
                    VALUES ($1, $2, 'copied', $3)
                    ON CONFLICT (backup_id, destination_id)
                    DO UPDATE SET status = 'copied', sha256 = EXCLUDED.sha256, error = NULL, copied_at = now()
                    "#,
                )
                .bind(backup_id)
                .bind(id)
                .bind(sha)
                .execute(pool)
                .await;
                let _ = sqlx::query("UPDATE backup_destinations SET last_copy_at = now(), last_error = NULL WHERE id = $1")
                    .bind(id)
                    .execute(pool)
                    .await;
            }
            Err(err) => {
                tracing::warn!(destination = %label, error = %err, "backup copy failed");
                let _ = sqlx::query(
                    r#"
                    INSERT INTO backup_copies (backup_id, destination_id, status, error)
                    VALUES ($1, $2, 'failed', $3)
                    ON CONFLICT (backup_id, destination_id)
                    DO UPDATE SET status = 'failed', error = EXCLUDED.error, copied_at = now()
                    "#,
                )
                .bind(backup_id)
                .bind(id)
                .bind(&err)
                .execute(pool)
                .await;
                let _ = sqlx::query("UPDATE backup_destinations SET last_error = $2 WHERE id = $1")
                    .bind(id)
                    .bind(&err)
                    .execute(pool)
                    .await;
            }
        }
    }
}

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
        let path = std::path::Path::new(&config.backup_dir).join(&filename);
        let _ = std::fs::remove_file(&path);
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

#[derive(Deserialize)]
struct BackupBody {
    #[serde(default)]
    kind: Option<String>, // manual | scheduled
}

async fn run_backup(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<BackupBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;

    let kind = body.kind.unwrap_or_else(|| "manual".into());
    if !["manual", "scheduled"].contains(&kind.as_str()) {
        return Err(ApiError::Validation("kind must be manual|scheduled".into()));
    }

    let dump = create_dump(&state.pool, &state.config, &kind, Some(auth.user_id)).await?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "system.backup_created",
        "backup",
        Some(dump.id),
        json!({ "filename": dump.filename, "size": dump.size_bytes }),
    )
    .await?;

    Ok(created(
        &request_id.to_string(),
        json!({
            "id": dump.id, "filename": dump.filename, "size_bytes": dump.size_bytes,
            "sha256": dump.sha256, "duration_ms": dump.duration_ms,
        }),
    ))
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
}

async fn list_backups(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ListQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(25).clamp(1, 100);

    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM backups")
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::from)?;

    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Row {
        id: Uuid,
        filename: String,
        size_bytes: i64,
        sha256: String,
        kind: String,
        status: String,
        error: Option<String>,
        duration_ms: i32,
        created_by_name: Option<String>,
        created_at: DateTime<Utc>,
        copies: Option<Value>,
    }
    let items: Vec<Row> = sqlx::query_as(
        r#"
        SELECT b.id, b.filename, b.size_bytes, b.sha256, b.kind, b.status, b.error,
               b.duration_ms, u.username AS created_by_name, b.created_at,
               (SELECT json_agg(json_build_object(
                           'destination_id', c.destination_id,
                           'label', d.label,
                           'status', c.status,
                           'error', c.error))
                FROM backup_copies c JOIN backup_destinations d ON d.id = c.destination_id
                WHERE c.backup_id = b.id) AS copies
        FROM backups b LEFT JOIN users u ON u.id = b.created_by
        ORDER BY b.created_at DESC LIMIT $1 OFFSET $2
        "#,
    )
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    Ok(ok(
        &request_id.to_string(),
        Paged {
            items,
            page,
            page_size,
            total,
        },
    ))
}

async fn download_backup(
    State(state): State<AppState>,
    RequestId(_request_id): RequestId,
    auth: AuthContext,
    Path(backup_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    #[derive(sqlx::FromRow)]
    struct Row {
        filename: String,
        status: String,
    }
    let row: Row = sqlx::query_as("SELECT filename, status FROM backups WHERE id = $1")
        .bind(backup_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("backup not found".into()))?;
    if row.status != "completed" {
        return Err(ApiError::Conflict(
            "backup did not complete — nothing to download".into(),
        ));
    }

    let path = std::path::Path::new(&state.config.backup_dir).join(&row.filename);
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| ApiError::NotFound("backup file missing on disk".into()))?;

    let headers = [
        (
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/sql"),
        ),
        (
            axum::http::header::CONTENT_DISPOSITION,
            axum::http::HeaderValue::from_str(&format!(
                "attachment; filename=\"{}\"",
                row.filename
            ))
            .map_err(|_| ApiError::Internal("header".into()))?,
        ),
    ];
    Ok((headers, bytes).into_response())
}

async fn delete_backup(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(backup_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    let filename: Option<String> = sqlx::query_scalar("SELECT filename FROM backups WHERE id = $1")
        .bind(backup_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::from)?;

    let Some(filename) = filename else {
        return Err(ApiError::NotFound("backup not found".into()));
    };

    let path = std::path::Path::new(&state.config.backup_dir).join(&filename);
    if path.exists() {
        std::fs::remove_file(&path)
            .map_err(|e| ApiError::Internal(format!("backup delete: {e}")))?;
    }
    sqlx::query("DELETE FROM backups WHERE id = $1")
        .bind(backup_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "system.backup_deleted",
        "backup",
        Some(backup_id),
        json!({ "filename": filename }),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "deleted": filename })))
}

// ---------------------------------------------------------------------------
// HTTP — schedule & retention settings
// ---------------------------------------------------------------------------

#[derive(serde::Serialize)]
struct ScheduleView {
    schedule_enabled: bool,
    interval_hours: i32,
    retention_count: i32,
    retention_days: i32,
    last_run_at: Option<DateTime<Utc>>,
    last_run_status: Option<String>,
    next_run_at: Option<DateTime<Utc>>,
}

async fn get_schedule(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    let row: (
        bool,
        i32,
        i32,
        i32,
        Option<DateTime<Utc>>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT schedule_enabled, interval_hours, retention_count, retention_days, last_run_at, last_run_status FROM backup_settings WHERE id",
    )
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let (enabled, interval_hours, retention_count, retention_days, last_run_at, last_run_status) =
        row;
    let next_run_at = if enabled {
        match last_run_at {
            Some(last) => Some(last + chrono::Duration::hours(i64::from(interval_hours))),
            None => Some(Utc::now()),
        }
    } else {
        None
    };

    Ok(ok(
        &request_id.to_string(),
        json!(ScheduleView {
            schedule_enabled: enabled,
            interval_hours,
            retention_count,
            retention_days,
            last_run_at,
            last_run_status,
            next_run_at,
        }),
    ))
}

#[derive(Deserialize)]
struct ScheduleBody {
    schedule_enabled: bool,
    interval_hours: i32,
    retention_count: i32,
    #[serde(default)]
    retention_days: Option<i32>,
}

async fn update_schedule(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<ScheduleBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    if !(1..=168).contains(&body.interval_hours) {
        return Err(ApiError::Validation(
            "interval_hours must be between 1 and 168".into(),
        ));
    }
    if !(0..=365).contains(&body.retention_count) {
        return Err(ApiError::Validation(
            "retention_count must be between 0 and 365 (0 = keep all)".into(),
        ));
    }
    let retention_days = body.retention_days.unwrap_or(0);
    if !(0..=3650).contains(&retention_days) {
        return Err(ApiError::Validation(
            "retention_days must be between 0 and 3650 (0 = no age limit)".into(),
        ));
    }
    // An enabled schedule with no retention rule grows the disk forever.
    if body.schedule_enabled && body.retention_count == 0 && retention_days == 0 {
        return Err(ApiError::Validation(
            "enable a retention rule (count or days) before turning the schedule on".into(),
        ));
    }

    sqlx::query(
        r#"
        UPDATE backup_settings
        SET schedule_enabled = $1, interval_hours = $2, retention_count = $3,
            retention_days = $4, updated_at = now()
        WHERE id
        "#,
    )
    .bind(body.schedule_enabled)
    .bind(body.interval_hours)
    .bind(body.retention_count)
    .bind(retention_days)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "system.backup_schedule_updated",
        "backup_settings",
        None,
        json!({
            "schedule_enabled": body.schedule_enabled,
            "interval_hours": body.interval_hours,
            "retention_count": body.retention_count,
            "retention_days": retention_days,
        }),
    )
    .await?;

    Ok(ok(
        &request_id.to_string(),
        json!({ "schedule_enabled": body.schedule_enabled }),
    ))
}

async fn prune_now(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    let removed = prune_backups(&state.pool, &state.config).await?;
    Ok(ok(&request_id.to_string(), json!({ "removed": removed })))
}

// ---------------------------------------------------------------------------
// HTTP — extra destinations
// ---------------------------------------------------------------------------

async fn list_destinations(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Row {
        id: Uuid,
        label: String,
        path: String,
        enabled: bool,
        last_copy_at: Option<DateTime<Utc>>,
        last_error: Option<String>,
    }
    let items: Vec<Row> = sqlx::query_as(
        "SELECT id, label, path, enabled, last_copy_at, last_error FROM backup_destinations ORDER BY label",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

#[derive(Deserialize)]
struct DestinationBody {
    label: String,
    path: String,
    #[serde(default = "default_true")]
    enabled: bool,
}

fn default_true() -> bool {
    true
}

fn validate_destination(label: &str, path: &str) -> ApiResult<()> {
    if label.trim().is_empty() {
        return Err(ApiError::Validation("destination label is required".into()));
    }
    if path.trim().is_empty() || !std::path::Path::new(path).is_absolute() {
        return Err(ApiError::Validation(
            "destination path must be an absolute directory".into(),
        ));
    }
    Ok(())
}

async fn create_destination(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<DestinationBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    validate_destination(&body.label, &body.path)?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO backup_destinations (label, path, enabled) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(body.label.trim())
    .bind(body.path.trim())
    .bind(body.enabled)
    .fetch_one(&state.pool)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict("that destination path already exists".into())
        }
        _ => ApiError::from(e),
    })?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "system.backup_destination_added",
        "backup_destination",
        Some(id),
        json!({ "label": body.label, "path": body.path }),
    )
    .await?;

    Ok(created(
        &request_id.to_string(),
        json!({ "id": id, "label": body.label.trim(), "path": body.path.trim(), "enabled": body.enabled }),
    ))
}

async fn delete_destination(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    let affected = sqlx::query("DELETE FROM backup_destinations WHERE id = $1")
        .bind(id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?
        .rows_affected();
    if affected == 0 {
        return Err(ApiError::NotFound("destination not found".into()));
    }
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "system.backup_destination_removed",
        "backup_destination",
        Some(id),
        json!({}),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "deleted": true })))
}

// ---------------------------------------------------------------------------
// HTTP — restore drill (a real restore of the dump into a scratch database)
// ---------------------------------------------------------------------------

/// Replace the database name in the connection URL.
fn with_database_url(database_url: &str, database: &str) -> ApiResult<String> {
    let mut url = url::Url::parse(database_url)
        .map_err(|e| ApiError::Internal(format!("database url: {e}")))?;
    url.set_path(&format!("/{database}"));
    Ok(url.to_string())
}

async fn verify_restore(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(backup_id): Path<Uuid>,
    body: Option<Json<DrillBody>>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    let notes = body.and_then(|Json(b)| b.notes);

    #[derive(sqlx::FromRow)]
    struct Row {
        filename: String,
        status: String,
    }
    let backup: Row = sqlx::query_as("SELECT filename, status FROM backups WHERE id = $1")
        .bind(backup_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("backup not found".into()))?;
    if backup.status != "completed" {
        return Err(ApiError::Conflict(
            "backup did not complete — nothing to verify".into(),
        ));
    }
    let dump_path = std::path::Path::new(&state.config.backup_dir).join(&backup.filename);
    if !dump_path.exists() {
        return Err(ApiError::NotFound("backup file missing on disk".into()));
    }

    // A scratch database distinguishes "the file looks fine" from "PostgreSQL
    // accepted every statement". Requires CREATEDB for the server's role.
    let scratch = format!("ros_restore_verify_{}", Utc::now().format("%Y%m%d%H%M%S"));
    let admin_url = with_database_url(&state.config.database_url, "postgres")?;
    let scratch_url = with_database_url(&state.config.database_url, &scratch)?;

    let admin = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&admin_url)
        .await
        .map_err(|e| {
            ApiError::Conflict(format!(
                "cannot open an administrative connection to create the scratch database: {e}"
            ))
        })?;

    let started = std::time::Instant::now();
    sqlx::query(&format!("DROP DATABASE IF EXISTS {scratch} WITH (FORCE)"))
        .execute(&admin)
        .await
        .map_err(ApiError::from)?;
    sqlx::query(&format!("CREATE DATABASE {scratch}"))
        .execute(&admin)
        .await
        .map_err(|e| {
            ApiError::Conflict(format!(
                "cannot create the scratch database (does the server role have CREATEDB?): {e}"
            ))
        })?;

    // Restore with psql, exactly as an operator would.
    let mut cmd = tokio::process::Command::new(&state.config.psql_path);
    cmd.arg("--no-psqlrc")
        .arg("--quiet")
        .arg("-v")
        .arg("ON_ERROR_STOP=1")
        .arg("-f")
        .arg(&dump_path)
        .arg(&scratch_url)
        .env(
            "PGPASSWORD",
            url::Url::parse(&state.config.database_url)
                .ok()
                .and_then(|u| u.password().map(str::to_string))
                .unwrap_or_default(),
        )
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let output = match cmd.output().await {
        Ok(out) => out,
        Err(e) => {
            let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {scratch} WITH (FORCE)"))
                .execute(&admin)
                .await;
            return Err(ApiError::Conflict(format!(
                "psql could not be started ({}): {e}",
                state.config.psql_path
            )));
        }
    };

    let psql_error = if output.status.success() {
        None
    } else {
        Some(
            String::from_utf8_lossy(&output.stderr)
                .lines()
                .last()
                .unwrap_or("psql failed")
                .to_string(),
        )
    };

    // Inspect what was actually restored, then always drop the scratch DB.
    let (schema_version, users, tables, rows) = if psql_error.is_none() {
        let verify = async {
            let pool = sqlx::postgres::PgPoolOptions::new()
                .max_connections(1)
                .connect(&scratch_url)
                .await
                .map_err(|e| e.to_string())?;
            let schema: i64 =
                sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
                    .fetch_one(&pool)
                    .await
                    .map_err(|e| e.to_string())?;
            let users: i64 =
                sqlx::query_scalar("SELECT count(*) FROM users WHERE deleted_at IS NULL")
                    .fetch_one(&pool)
                    .await
                    .map_err(|e| e.to_string())?;
            let tables: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'public'",
            )
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
            let rows: i64 = sqlx::query_scalar(
                r#"
                SELECT COALESCE((SELECT count(*) FROM orders), 0)
                     + COALESCE((SELECT count(*) FROM invoices), 0)
                     + COALESCE((SELECT count(*) FROM ledger_entries), 0)
                "#,
            )
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
            pool.close().await;
            Ok::<(i64, i64, i64, i64), String>((schema, users, tables, rows))
        }
        .await;
        match verify {
            Ok(values) => values,
            Err(e) => {
                let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {scratch} WITH (FORCE)"))
                    .execute(&admin)
                    .await;
                return Err(ApiError::Internal(format!(
                    "the dump restored but could not be inspected: {e}"
                )));
            }
        }
    } else {
        (0, 0, 0, 0)
    };

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {scratch} WITH (FORCE)"))
        .execute(&admin)
        .await;
    admin.close().await;

    let current_schema: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;

    let mut problems: Vec<String> = Vec::new();
    if let Some(err) = &psql_error {
        problems.push(format!("psql restore failed: {err}"));
    }
    if psql_error.is_none() {
        if schema_version != current_schema {
            problems.push(format!(
                "schema version {schema_version} in the dump, {current_schema} on the server"
            ));
        }
        if users < 1 {
            problems.push("restored database has no active user".into());
        }
        if tables < 10 {
            problems.push(format!("only {tables} tables restored"));
        }
    }
    let passed = problems.is_empty();
    let duration_ms = started.elapsed().as_millis() as i32;

    let drill_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO restore_drills
            (backup_id, status, target_database, schema_version, tables_checked,
             rows_checked, duration_ms, details, error, performed_by, notes)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        RETURNING id
        "#,
    )
    .bind(backup_id)
    .bind(if passed { "passed" } else { "failed" })
    .bind(&scratch)
    .bind(schema_version)
    .bind(tables as i32)
    .bind(rows)
    .bind(duration_ms)
    .bind(json!({ "problems": problems, "verified_schema_version": current_schema }))
    .bind(problems.first())
    .bind(auth.user_id)
    .bind(notes.as_deref())
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "system.restore_drill",
        "backup",
        Some(backup_id),
        json!({ "passed": passed, "drill_id": drill_id }),
    )
    .await?;

    let payload = json!({
        "id": drill_id,
        "backup_id": backup_id,
        "status": if passed { "passed" } else { "failed" },
        "schema_version": schema_version,
        "tables_checked": tables,
        "rows_checked": rows,
        "duration_ms": duration_ms,
        "problems": problems,
        "restored_into": scratch,
        "note": "the scratch database was dropped after verification; the live database was never touched",
    });

    if passed {
        Ok(created(&request_id.to_string(), payload))
    } else {
        // The drill itself was recorded; the outcome is a failure, not a
        // broken request. 200 keeps the recorded evidence visible to clients.
        Ok(ok(&request_id.to_string(), payload))
    }
}

#[derive(Deserialize)]
struct DrillBody {
    #[serde(default)]
    notes: Option<String>,
}

async fn list_drills(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Row {
        id: Uuid,
        backup_id: Option<Uuid>,
        status: String,
        target_database: String,
        schema_version: Option<i64>,
        tables_checked: i32,
        rows_checked: i64,
        duration_ms: i32,
        details: Value,
        error: Option<String>,
        notes: Option<String>,
        performed_by_name: Option<String>,
        created_at: DateTime<Utc>,
    }
    let items: Vec<Row> = sqlx::query_as(
        r#"
        SELECT d.id, d.backup_id, d.status, d.target_database, d.schema_version,
               d.tables_checked, d.rows_checked, d.duration_ms, d.details, d.error,
               d.notes, u.username AS performed_by_name, d.created_at
        FROM restore_drills d LEFT JOIN users u ON u.id = d.performed_by
        ORDER BY d.created_at DESC LIMIT 50
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

// ---------------------------------------------------------------------------
// HTTP — PITR readiness (reporting only; no false recovery claim)
// ---------------------------------------------------------------------------

async fn pitr_status(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;

    let archive_mode: String = sqlx::query_scalar("SHOW archive_mode")
        .fetch_one(&state.pool)
        .await
        .unwrap_or_else(|_| "unknown".into());
    let wal_level: String = sqlx::query_scalar("SHOW wal_level")
        .fetch_one(&state.pool)
        .await
        .unwrap_or_else(|_| "unknown".into());
    let archive_command: String = sqlx::query_scalar("SHOW archive_command")
        .fetch_one(&state.pool)
        .await
        .unwrap_or_else(|_| "unknown".into());

    #[derive(sqlx::FromRow)]
    struct Archiver {
        archived_count: i64,
        failed_count: i64,
        last_archived_time: Option<DateTime<Utc>>,
        last_failed_time: Option<DateTime<Utc>>,
    }
    let archiver: Option<Archiver> = sqlx::query_as(
        "SELECT archived_count, failed_count, last_archived_time, last_failed_time FROM pg_stat_archiver",
    )
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let drills: (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE status = 'passed'), count(*) FROM restore_drills",
    )
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let last_drill: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT max(created_at) FROM restore_drills WHERE status = 'passed'")
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;

    let wal_archiving = archive_mode == "on" && !archive_command.trim().is_empty();
    // PITR is only "ready" when PostgreSQL archives WAL AND a restore drill has
    // actually passed. Anything less is reported as not ready.
    let pitr_ready = wal_archiving && drills.0 > 0;

    Ok(ok(
        &request_id.to_string(),
        json!({
            "pitr_ready": pitr_ready,
            "wal_archiving": wal_archiving,
            "archive_mode": archive_mode,
            "wal_level": wal_level,
            "archive_command": archive_command,
            "archiver": archiver.map(|a| json!({
                "archived_count": a.archived_count,
                "failed_count": a.failed_count,
                "last_archived_time": a.last_archived_time,
                "last_failed_time": a.last_failed_time,
            })),
            "restore_drills": { "passed": drills.0, "total": drills.1, "last_passed_at": last_drill },
            "note": "PITR requires archive_mode=on on PostgreSQL plus a passed restore drill. \
                     Restoring into the live database is always a manual, offline step.",
        }),
    ))
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/system/backups", post(run_backup).get(list_backups))
        .route(
            "/system/backups/schedule",
            get(get_schedule).put(update_schedule),
        )
        .route("/system/backups/prune", post(prune_now))
        .route(
            "/system/backups/destinations",
            get(list_destinations).post(create_destination),
        )
        .route(
            "/system/backups/destinations/{id}",
            delete(delete_destination),
        )
        .route("/system/backups/drills", get(list_drills))
        .route("/system/backups/pitr", get(pitr_status))
        .route("/system/backups/{id}/download", get(download_backup))
        .route("/system/backups/{id}/verify-restore", post(verify_restore))
        .route("/system/backups/{id}", delete(delete_backup))
}
