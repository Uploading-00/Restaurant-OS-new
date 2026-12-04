use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::audit::record;
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{created, ok, Paged};
use crate::state::{AppState, RequestId};

use super::actor;
use super::create::create_dump;
use super::pitr::pitr_status;
use super::restore::verify_restore;
use super::retention::prune_backups;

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
