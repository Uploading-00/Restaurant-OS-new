//! Kitchen Display System (Phase 4).
//!
//! Submitting an order — or adding items to an already-submitted order (the
//! D-2 re-fire rule) — snapshots the affected order items into one ticket
//! per (order, station). The KDS UI consumes tickets over REST and receives
//! live notifications through the `kds.*` WebSocket channels.
//!
//! Split by responsibility: `fire` (ticket creation, a library called inside
//! the order transaction), `tickets` (the read API) and `status` (mutations).
//! `fire_items` is re-exported, so `crate::kds::fire_items` is unchanged.

pub mod fire;
pub mod status;
pub mod tickets;
pub mod wire;

pub use fire::fire_items;

use axum::routing::{get, post};
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/kds/stations", get(tickets::list_stations))
        .route("/kds/tickets", get(tickets::list_tickets))
        .route("/kds/tickets/{id}/status", post(status::set_ticket_status))
        .route(
            "/kds/tickets/{id}/items/{item_id}/status",
            post(status::set_ticket_item_status),
        )
        .route("/kds/tickets/{id}/recall", post(status::recall_ticket))
}
