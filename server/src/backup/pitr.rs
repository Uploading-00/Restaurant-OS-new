use axum::extract::State;
use chrono::{DateTime, Utc};

use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

use super::wire::{PitrArchiver, PitrDrills, PitrStatus};

pub(super) async fn pitr_status(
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
        PitrStatus {
            pitr_ready,
            wal_archiving,
            archive_mode,
            wal_level,
            archive_command,
            archiver: archiver.map(|a| PitrArchiver {
                archived_count: a.archived_count,
                failed_count: a.failed_count,
                last_archived_time: a.last_archived_time,
                last_failed_time: a.last_failed_time,
            }),
            restore_drills: PitrDrills {
                passed: drills.0,
                total: drills.1,
                last_passed_at: last_drill,
            },
            note: "PITR requires archive_mode=on on PostgreSQL plus a passed restore drill. \
                   Restoring into the live database is always a manual, offline step."
                .into(),
        },
    ))
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------
