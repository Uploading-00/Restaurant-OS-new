//! The KDS read API: stations and the open tickets with their items. Split
//! out of `kds`.

use axum::extract::{Query, State};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

#[derive(Deserialize)]
pub(super) struct TicketsQuery {
    #[serde(default)]
    station_id: Option<Uuid>,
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

pub(super) async fn list_stations(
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

pub(super) async fn list_tickets(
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
