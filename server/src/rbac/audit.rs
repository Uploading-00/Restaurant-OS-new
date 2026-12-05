//! Audit log viewer (spec 14.2: searchable by user/date/source).

use axum::extract::{Query, State};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::middleware::AuthContext;
use crate::error::{ApiError, ApiResult};
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

#[derive(Deserialize)]
pub(super) struct AuditQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    user_id: Option<Uuid>,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    since: Option<String>,
    #[serde(default)]
    until: Option<String>,
}

pub(super) async fn list_audit_logs(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<AuditQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.logs")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 100);
    let action_pattern = q.action.as_deref().map(|s| format!("{s}%"));

    let rows: Vec<(
        Uuid,
        Option<chrono::DateTime<chrono::Utc>>,
        Option<Uuid>,
        Option<String>,
        String,
        Option<String>,
        Option<Uuid>,
        Option<serde_json::Value>,
    )> = sqlx::query_as(
        r#"
            SELECT id, occurred_at, user_id, username, action, entity_type, entity_id, details
            FROM audit_logs
            WHERE ($1::UUID IS NULL OR user_id = $1)
              AND ($2::TEXT IS NULL OR action ILIKE $2)
              AND ($3::TIMESTAMPTZ IS NULL OR occurred_at >= $3)
              AND ($4::TIMESTAMPTZ IS NULL OR occurred_at <= $4)
            ORDER BY occurred_at DESC
            LIMIT $5 OFFSET $6
            "#,
    )
    .bind(q.user_id)
    .bind(action_pattern)
    .bind(q.since.as_deref().and_then(|s| {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&chrono::Utc))
    }))
    .bind(q.until.as_deref().and_then(|s| {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&chrono::Utc))
    }))
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let (total,): (i64,) = sqlx::query_as(
        r#"
        SELECT count(*) FROM audit_logs
        WHERE ($1::UUID IS NULL OR user_id = $1)
          AND ($2::TEXT IS NULL OR action ILIKE $2)
          AND ($3::TIMESTAMPTZ IS NULL OR occurred_at >= $3)
          AND ($4::TIMESTAMPTZ IS NULL OR occurred_at <= $4)
        "#,
    )
    .bind(q.user_id)
    .bind(q.action.as_deref().map(|s| format!("{s}%")))
    .bind(q.since.as_deref().and_then(|s| {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&chrono::Utc))
    }))
    .bind(q.until.as_deref().and_then(|s| {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&chrono::Utc))
    }))
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, occurred_at, user_id, username, action, entity_type, entity_id, details)| {
            json!({ "id": id, "occurred_at": occurred_at, "user_id": user_id, "username": username,
                    "action": action, "entity_type": entity_type, "entity_id": entity_id, "details": details })
        })
        .collect();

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
