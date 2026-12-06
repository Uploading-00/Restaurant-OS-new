//! Inventory (Phase 5): items, ingredient links, stock movements.
//!
//! Every balance change is a ledger row (`stock_movements`); `current_qty`
//! is maintained transactionally. Order completion deducts ingredients in
//! the same transaction (order-workflows + inventory skills); a shortfall
//! does NOT block service (D-11) — the balance may go negative and an
//! `inventory.low_stock` event warns the UI.
//!
//! Stock is warehouse-scoped (migration 0012): each movement names the
//! warehouse it happened in and updates that warehouse's `stock_levels` row.
//! `inventory_items.current_qty` remains the global total so existing
//! reports and low-stock alerts keep working; the invariant
//! `current_qty = SUM(stock_levels.quantity)` is maintained in the same
//! transaction as every movement.
//!
//! - [`ledger`] — movement helpers shared with purchasing and order consumption.
//! - `items` — inventory item CRUD, recount, waste, item list.
//! - `movements` — the stock-movement log.
//! - `ingredients` — per-product recipe links.
//! - `warehouses` — warehouse list/create, per-warehouse balances, transfers.
//! - [`wire`] — the response types, exported to TypeScript by ts-rs.

mod ingredients;
mod items;
mod ledger;
mod movements;
mod warehouses;
pub mod wire;

pub use ledger::{
    consume_for_order, default_warehouse_id, post_movement, post_movement_in, resolve_warehouse,
    reverse_for_order,
};

use axum::routing::{get, post};
use axum::Router;

use crate::audit::AuditActor;
use crate::rbac::middleware::AuthContext;
use crate::state::AppState;

/// Audit actor built from the signed-in user (shared by the handlers).
pub(super) fn actor(auth: &AuthContext) -> AuditActor {
    AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/inventory",
            post(items::create_item).get(items::list_items),
        )
        .route("/inventory/{id}", axum::routing::patch(items::update_item))
        .route("/inventory/{id}/adjust", post(items::adjust_item))
        .route("/inventory/{id}/waste", post(items::waste_item))
        .route("/inventory/{id}/stock", get(warehouses::item_stock))
        .route("/inventory/movements", get(movements::list_movements))
        .route("/inventory/transfers", post(warehouses::transfer_stock))
        .route(
            "/warehouses",
            post(warehouses::create_warehouse).get(warehouses::list_warehouses),
        )
        .route(
            "/products/{id}/ingredients",
            get(ingredients::get_product_ingredients).put(ingredients::set_product_ingredients),
        )
}
