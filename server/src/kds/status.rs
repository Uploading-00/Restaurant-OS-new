//! The KDS mutations: ticket and item status, and recalling a ready ticket.
//! Split out of `kds`.

use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

#[derive(Deserialize)]
pub(super) struct TicketStatusBody {
    status: String, // cooking | ready | void
}

#[derive(Deserialize)]
pub(super) struct ItemStatusBody {
    status: String, // cooking | done | void
}

pub(super) async fn set_ticket_status(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(ticket_id): Path<Uuid>,
    Json(body): Json<TicketStatusBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("kds.manage")?;
    if !["cooking", "ready", "void"].contains(&body.status.as_str()) {
        return Err(ApiError::Validation(
            "status must be cooking|ready|void".into(),
        ));
    }

    let result = sqlx::query(
        r#"
        UPDATE kds_tickets
        SET status = $2,
            ready_at = CASE WHEN $2 = 'ready' THEN now() ELSE ready_at END,
            recalled_at = CASE WHEN $2 = 'cooking' THEN now() ELSE recalled_at END,
            updated_at = now()
        WHERE id = $1 AND status <> 'void'
        "#,
    )
    .bind(ticket_id)
    .bind(&body.status)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("active ticket not found".into()));
    }

    // Voiding the ticket voids its items; cooking resets them to pending.
    match body.status.as_str() {
        "void" => {
            sqlx::query("UPDATE kds_ticket_items SET status = 'void', updated_at = now() WHERE ticket_id = $1")
                .bind(ticket_id)
                .execute(&state.pool)
                .await
                .map_err(ApiError::from)?;
        }
        "cooking" => {
            sqlx::query("UPDATE kds_ticket_items SET status = 'cooking', updated_at = now() WHERE ticket_id = $1 AND status = 'pending'")
                .bind(ticket_id)
                .execute(&state.pool)
                .await
                .map_err(ApiError::from)?;
        }
        _ => {}
    }

    state.hub.publish(crate::events::Event::new(
        "kds.ticket.updated",
        request_id,
        json!({ "ticket_id": ticket_id, "status": body.status }),
    ));
    record(
        &state.pool,
        request_id,
        &AuditActor {
            user_id: Some(auth.user_id),
            username: Some(auth.username.clone()),
            ip: None,
        },
        "kds.ticket_status",
        "kds_ticket",
        Some(ticket_id),
        json!({ "status": body.status }),
    )
    .await?;

    Ok(ok(
        &request_id.to_string(),
        json!({ "id": ticket_id, "status": body.status }),
    ))
}

pub(super) async fn set_ticket_item_status(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path((ticket_id, item_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<ItemStatusBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("kds.manage")?;
    if !["cooking", "done", "void"].contains(&body.status.as_str()) {
        return Err(ApiError::Validation(
            "status must be cooking|done|void".into(),
        ));
    }

    let result = sqlx::query(
        "UPDATE kds_ticket_items SET status = $3, updated_at = now() WHERE id = $2 AND ticket_id = $1",
    )
    .bind(ticket_id)
    .bind(item_id)
    .bind(&body.status)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("ticket item not found".into()));
    }

    // All non-void items done → the ticket itself is ready.
    if body.status == "done" {
        sqlx::query(
            r#"
            UPDATE kds_tickets SET status = 'ready', ready_at = now(), updated_at = now()
            WHERE id = $1
              AND NOT EXISTS (
                SELECT 1 FROM kds_ticket_items
                WHERE ticket_id = $1 AND status NOT IN ('done', 'void')
              )
            "#,
        )
        .bind(ticket_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;
    }

    state.hub.publish(crate::events::Event::new(
        "kds.ticket.updated",
        request_id,
        json!({ "ticket_id": ticket_id, "item_id": item_id, "status": body.status }),
    ));
    Ok(ok(
        &request_id.to_string(),
        json!({ "id": item_id, "status": body.status }),
    ))
}

pub(super) async fn recall_ticket(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(ticket_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("kds.manage")?;

    let result = sqlx::query(
        r#"
        UPDATE kds_tickets
        SET status = 'cooking', recalled_at = now(), ready_at = NULL, updated_at = now()
        WHERE id = $1 AND status = 'ready'
        "#,
    )
    .bind(ticket_id)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("ready ticket not found".into()));
    }
    sqlx::query(
        "UPDATE kds_ticket_items SET status = 'cooking', updated_at = now() WHERE ticket_id = $1 AND status = 'done'",
    )
    .bind(ticket_id)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "kds.ticket.updated",
        request_id,
        json!({ "ticket_id": ticket_id, "status": "cooking", "recalled": true }),
    ));
    record(
        &state.pool,
        request_id,
        &AuditActor {
            user_id: Some(auth.user_id),
            username: Some(auth.username.clone()),
            ip: None,
        },
        "kds.ticket_recalled",
        "kds_ticket",
        Some(ticket_id),
        json!({}),
    )
    .await?;
    Ok(ok(
        &request_id.to_string(),
        json!({ "id": ticket_id, "status": "cooking" }),
    ))
}
