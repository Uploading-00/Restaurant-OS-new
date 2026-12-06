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

use super::wire::{KdsStation, KdsTicket, KdsTicketItem};

#[derive(Deserialize)]
pub(super) struct TicketsQuery {
    #[serde(default)]
    station_id: Option<Uuid>,
}

/// The ticket header columns; [`KdsTicket`] adds the grouped items.
#[derive(sqlx::FromRow)]
struct TicketRow {
    id: Uuid,
    ticket_number: i64,
    order_id: Uuid,
    order_number: i64,
    order_type: crate::orders::wire::OrderType,
    table_name: Option<String>,
    station_id: Uuid,
    station_name: String,
    status: super::wire::KdsTicketStatus,
    sent_at: chrono::DateTime<chrono::Utc>,
    ready_at: Option<chrono::DateTime<chrono::Utc>>,
}

pub(super) async fn list_stations(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("kds.view")?;
    let stations: Vec<KdsStation> = sqlx::query_as(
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

    let rows: Vec<TicketRow> = sqlx::query_as(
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

    let items: Vec<KdsTicketItem> = sqlx::query_as(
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

    // Items arrive grouped by their `created_at` order; keep that order per
    // ticket while attaching them to their header.
    let tickets: Vec<KdsTicket> = rows
        .into_iter()
        .map(|row| KdsTicket {
            id: row.id,
            ticket_number: row.ticket_number,
            order_id: row.order_id,
            order_number: row.order_number,
            order_type: row.order_type,
            table_name: row.table_name,
            station_id: row.station_id,
            station_name: row.station_name,
            status: row.status,
            sent_at: row.sent_at,
            ready_at: row.ready_at,
            items: items
                .iter()
                .filter(|i| i.ticket_id == row.id)
                .map(|i| KdsTicketItem {
                    id: i.id,
                    ticket_id: i.ticket_id,
                    product_name: i.product_name.clone(),
                    quantity: i.quantity,
                    notes: i.notes.clone(),
                    status: i.status,
                })
                .collect(),
        })
        .collect();

    Ok(ok(&request_id.to_string(), json!({ "items": tickets })))
}
