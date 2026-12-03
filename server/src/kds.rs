//! Kitchen Display System (Phase 4).
//!
//! Submitting an order — or adding items to an already-submitted order (the
//! D-2 re-fire rule) — snapshots the affected order items into one ticket
//! per (order, station). The KDS UI consumes tickets over REST and receives
//! live notifications through the `kds.*` WebSocket channels.

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

// ---------------------------------------------------------------------------
// Queries & DTOs
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct TicketsQuery {
    #[serde(default)]
    station_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct TicketStatusBody {
    status: String, // cooking | ready | void
}

#[derive(Deserialize)]
struct ItemStatusBody {
    status: String, // cooking | done | void
}

#[derive(sqlx::FromRow, serde::Serialize)]
struct Station {
    id: Uuid,
    name: String,
    display_order: i32,
    is_active: bool,
}

#[derive(sqlx::FromRow, serde::Serialize)]
struct TicketRow {
    id: Uuid,
    ticket_number: i64,
    order_id: Uuid,
    order_number: i64,
    order_type: String,
    table_name: Option<String>,
    station_id: Uuid,
    station_name: String,
    status: String,
    sent_at: chrono::DateTime<chrono::Utc>,
    ready_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(sqlx::FromRow, serde::Serialize)]
struct TicketItemRow {
    id: Uuid,
    ticket_id: Uuid,
    product_name: String,
    quantity: i32,
    notes: Option<String>,
    status: String,
}

#[derive(sqlx::FromRow)]
struct FireSource {
    order_item_id: Uuid,
    product_id: Uuid,
    product_name: String,
    quantity: i32,
    notes: Option<String>,
}

// ---------------------------------------------------------------------------
// Ticket firing (called from the orders module inside its transaction)
// ---------------------------------------------------------------------------

/// Fire the given order items into per-station tickets. Idempotent per item
/// (unique index on order_item_id) — re-firing the same items is a no-op.
/// Must run inside the caller's transaction.
pub async fn fire_items(
    tx: &mut sqlx::PgConnection,
    order_id: Uuid,
    item_ids: &[Uuid],
) -> ApiResult<Vec<Uuid>> {
    if item_ids.is_empty() {
        return Ok(vec![]);
    }

    // Snapshot the items (non-void only).
    let sources: Vec<FireSource> = sqlx::query_as(
        r#"
        SELECT oi.id AS order_item_id, oi.product_id, oi.product_name, oi.quantity, oi.notes
        FROM order_items oi
        WHERE oi.order_id = $1 AND oi.id = ANY($2) AND oi.status <> 'void'
        "#,
    )
    .bind(order_id)
    .bind(item_ids)
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    if sources.is_empty() {
        return Ok(vec![]);
    }

    // The station each product belongs to; products without a station go to
    // the lowest-numbered active station ('Main' seeds display_order = 0).
    let mut ticket_ids: Vec<Uuid> = Vec::new();
    let mut by_station: std::collections::HashMap<Uuid, Vec<&FireSource>> =
        std::collections::HashMap::new();

    for src in &sources {
        let station_id: Option<Uuid> =
            sqlx::query_scalar("SELECT kds_station_id FROM products WHERE id = $1")
                .bind(src.product_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(ApiError::from)?
                .flatten();

        let station_id = match station_id {
            Some(id) => id,
            None => sqlx::query_scalar(
                r#"
                SELECT id FROM kds_stations WHERE is_active = TRUE
                ORDER BY display_order ASC, name ASC LIMIT 1
                "#,
            )
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::Validation("no active KDS station configured".into()))?,
        };
        by_station.entry(station_id).or_default().push(src);
    }

    for (station_id, items) in by_station {
        let ticket_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO kds_tickets (order_id, station_id)
            VALUES ($1, $2)
            RETURNING id
            "#,
        )
        .bind(order_id)
        .bind(station_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        for src in items {
            sqlx::query(
                r#"
                INSERT INTO kds_ticket_items (ticket_id, order_item_id, product_name, quantity, notes)
                VALUES ($1, $2, $3, $4, $5)
                ON CONFLICT (order_item_id) DO NOTHING
                "#,
            )
            .bind(ticket_id)
            .bind(src.order_item_id)
            .bind(&src.product_name)
            .bind(src.quantity)
            .bind(&src.notes)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        }
        ticket_ids.push(ticket_id);
    }

    Ok(ticket_ids)
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

async fn list_stations(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("kds.view")?;
    let stations: Vec<Station> = sqlx::query_as(
        "SELECT id, name, display_order, is_active FROM kds_stations ORDER BY display_order, name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    Ok(ok(&request_id.to_string(), json!({ "items": stations })))
}

async fn list_tickets(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<TicketsQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("kds.view")?;

    let tickets: Vec<TicketRow> = sqlx::query_as(
        r#"
        SELECT t.id, t.ticket_number, t.order_id, o.order_number, o.order_type,
               dt.name AS table_name, t.station_id, s.name AS station_name,
               t.status, t.sent_at, t.ready_at
        FROM kds_tickets t
        JOIN orders o ON o.id = t.order_id
        JOIN kds_stations s ON s.id = t.station_id
        LEFT JOIN dining_tables dt ON dt.id = o.table_id
        WHERE t.status <> 'void'
          AND ($1::uuid IS NULL OR t.station_id = $1)
        ORDER BY t.sent_at ASC
        LIMIT 200
        "#,
    )
    .bind(q.station_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let items: Vec<TicketItemRow> = sqlx::query_as(
        r#"
        SELECT ti.id, ti.ticket_id, ti.product_name, ti.quantity, ti.notes, ti.status
        FROM kds_ticket_items ti
        JOIN kds_tickets t ON t.id = ti.ticket_id
        WHERE t.status <> 'void'
          AND ($1::uuid IS NULL OR t.station_id = $1)
          AND ti.status <> 'void'
        ORDER BY ti.created_at ASC
        "#,
    )
    .bind(q.station_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let mut tickets_json: Vec<serde_json::Value> = Vec::with_capacity(tickets.len());
    for t in &tickets {
        let mut ticket = serde_json::to_value(t).unwrap_or(serde_json::Value::Null);
        if let Some(obj) = ticket.as_object_mut() {
            obj.insert(
                "items".into(),
                serde_json::to_value(
                    items
                        .iter()
                        .filter(|i| i.ticket_id == t.id)
                        .collect::<Vec<_>>(),
                )
                .unwrap_or(json!([])),
            );
        }
        tickets_json.push(ticket);
    }

    Ok(ok(
        &request_id.to_string(),
        json!({ "items": tickets_json }),
    ))
}

async fn set_ticket_status(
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

async fn set_ticket_item_status(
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

async fn recall_ticket(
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

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/kds/stations", get(list_stations))
        .route("/kds/tickets", get(list_tickets))
        .route("/kds/tickets/{id}/status", post(set_ticket_status))
        .route(
            "/kds/tickets/{id}/items/{item_id}/status",
            post(set_ticket_item_status),
        )
        .route("/kds/tickets/{id}/recall", post(recall_ticket))
}
