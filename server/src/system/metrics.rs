//! Operational metrics (authenticated). Split out of `system`.

use axum::extract::State;

use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

use super::wire::{Metrics, MetricsBackups, MetricsDevices, MetricsLedger, MetricsPrintJobs};

/// GET /system/metrics — authenticated basic counters (full monitoring: Phase 9).
pub(super) async fn metrics(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("users.view")?;

    let start = std::time::Instant::now();
    sqlx::query("SELECT 1")
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;
    let db_latency_ms = start.elapsed().as_millis() as u64;

    let (users,): (i64,) = sqlx::query_as("SELECT count(*) FROM users WHERE deleted_at IS NULL")
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::from)?;
    let (open_orders,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM orders WHERE status IN ('draft','held','submitted')")
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let (devices,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM devices WHERE status = 'authorized'")
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let (pending_devices,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM devices WHERE status = 'pending'")
            .fetch_one(&state.pool)
            .await
            .unwrap_or((0,));
    // An authorized terminal that has not been seen for a week is either off
    // at night or broken; the operator needs to see the count.
    let (stale_devices,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM devices WHERE status = 'authorized'
           AND (last_seen_at IS NULL OR last_seen_at < now() - interval '7 days')",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap_or((0,));
    let (active_sessions,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM sessions WHERE revoked_at IS NULL AND expires_at > now()",
    )
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    // Phase 9 operational monitoring: size, load and the health of the two
    // background pipelines an operator actually watches (backups, printing).
    let (database_size,): (i64,) = sqlx::query_as("SELECT pg_database_size(current_database())")
        .fetch_one(&state.pool)
        .await
        .unwrap_or((0,));
    let (db_connections,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM pg_stat_activity WHERE datname = current_database()")
            .fetch_one(&state.pool)
            .await
            .unwrap_or((0,));
    let (schema_version,): (i64,) =
        sqlx::query_as("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
            .fetch_one(&state.pool)
            .await
            .unwrap_or((0,));

    let backups: Option<(
        i64,
        Option<chrono::DateTime<chrono::Utc>>,
        Option<String>,
        i64,
    )> = sqlx::query_as(
        "SELECT count(*), max(created_at), (array_agg(status ORDER BY created_at DESC))[1],
                    COALESCE(sum(size_bytes), 0)::bigint
             FROM backups WHERE status = 'completed'",
    )
    .fetch_optional(&state.pool)
    .await
    .unwrap_or(None);
    let schedule: Option<(bool, i32, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "SELECT schedule_enabled, interval_hours, last_run_at FROM backup_settings WHERE id",
    )
    .fetch_optional(&state.pool)
    .await
    .unwrap_or(None);
    let (pending_prints,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM print_jobs WHERE status = 'pending'")
            .fetch_one(&state.pool)
            .await
            .unwrap_or((0,));
    let (failed_prints,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM print_jobs WHERE status = 'failed'")
            .fetch_one(&state.pool)
            .await
            .unwrap_or((0,));
    let (ledger_entries,): (i64,) = sqlx::query_as("SELECT count(*) FROM ledger_entries")
        .fetch_one(&state.pool)
        .await
        .unwrap_or((0,));
    let (locked_periods,): (i64,) = sqlx::query_as("SELECT count(*) FROM ledger_periods")
        .fetch_one(&state.pool)
        .await
        .unwrap_or((0,));

    let (backup_count, last_backup_at, last_backup_status, backup_bytes) =
        backups.unwrap_or((0, None, None, 0));
    let (schedule_enabled, interval_hours, last_run_at) = schedule.unwrap_or((false, 24, None));
    // Host metrics shell out on some platforms; keep it off the async reactor.
    let host: Option<crate::host::HostSnapshot> =
        tokio::task::spawn_blocking(crate::host::snapshot)
            .await
            .ok();
    let next_run_at = if schedule_enabled {
        match last_run_at {
            Some(last) => Some(last + chrono::Duration::hours(i64::from(interval_hours))),
            None => Some(chrono::Utc::now()),
        }
    } else {
        None
    };

    Ok(ok(
        &request_id.to_string(),
        Metrics {
            database_latency_ms: db_latency_ms,
            uptime_secs: state.started_at.elapsed().as_secs(),
            users,
            open_orders,
            authorized_devices: devices,
            devices: MetricsDevices {
                authorized: devices,
                pending: pending_devices,
                stale: stale_devices,
            },
            active_sessions,
            version: state.version.to_string(),
            schema_version,
            database_size_bytes: database_size,
            database_connections: db_connections,
            ws_connections: state.hub.subscriber_count(),
            backups: MetricsBackups {
                completed: backup_count,
                last_at: last_backup_at,
                last_status: last_backup_status,
                total_bytes: backup_bytes,
                schedule_enabled,
                interval_hours,
                next_run_at,
            },
            print_jobs: MetricsPrintJobs {
                pending: pending_prints,
                failed: failed_prints,
            },
            ledger: MetricsLedger {
                entries: ledger_entries,
                locked_periods,
            },
            host,
        },
    ))
}
