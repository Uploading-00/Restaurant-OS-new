//! Order routes (Phase 3). Every handler delegates to the domain service;
//! permissions, state transitions, and financial effects are enforced
//! server-side inside transactions (order-workflows skill).
//!
//! Split by concern: `queries` (list/read), `lifecycle` (create, submit, hold,
//! resume, complete, cancel), `items` (line edits), `structure` (transfer,
//! split, merge), `adjustments` (discounts, notes, history), `dto` (request
//! bodies) and `payload` (the canonical order payload). This module keeps the
//! shared helpers, the public surface and the router, so every existing path
//! (`orders::router`, `orders::NewItemInput`, `orders::create_order_core`,
//! `orders::load_order_payload`) is unchanged. `wire` holds the response DTOs
//! exported to `packages/types`.

pub mod device_channel;
pub mod device_wire;
pub mod service;
pub mod wire;

mod dto;
mod payload;

mod adjustments;
mod items;
mod lifecycle;
mod queries;
mod structure;

use axum::routing::{get, post};
use axum::Router;
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::audit::AuditActor;
use crate::error::{ApiError, ApiResult};
use crate::money::round2;
use crate::rbac::middleware::AuthContext;
use crate::state::AppState;

pub use dto::NewItemInput;
pub(crate) use lifecycle::{create_order_core, CreateOrderCore};
pub(crate) use payload::load_order_payload;

use self::adjustments::{add_discount, add_note, order_history, remove_discount};
use self::items::{add_items, update_item, void_item};
use self::lifecycle::{cancel_order, complete_order, hold_order, resume_order, submit_order};
use self::queries::{get_order, list_orders};
use self::structure::{merge_order, split_order, transfer_order};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn actor(auth: &AuthContext) -> AuditActor {
    AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    }
}

fn validate_transition(from: &str, to: &str) -> ApiResult<()> {
    if service::transition_allowed(from, to) {
        Ok(())
    } else {
        Err(ApiError::Conflict(format!(
            "cannot transition order from {from} to {to}"
        )))
    }
}

/// Insert one order item with server-sourced pricing.
async fn insert_item_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    input: &NewItemInput,
) -> ApiResult<Uuid> {
    if input.quantity <= 0 {
        return Err(ApiError::Validation("quantity must be positive".into()));
    }
    if input.line_discount < Decimal::ZERO {
        return Err(ApiError::Validation("line_discount must be >= 0".into()));
    }

    // Server-side price: client-sent prices are ignored (financial integrity).
    let product: Option<(Uuid, String, Decimal)> = sqlx::query_as(
        "SELECT id, name, price FROM products WHERE id = $1 AND deleted_at IS NULL AND is_active = TRUE",
    )
    .bind(input.product_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    let Some((_, product_name, unit_price)) = product else {
        return Err(ApiError::Validation("product not found or inactive".into()));
    };

    // Modifiers must be linked to the product and active.
    let mut modifier_prices = Vec::new();
    for modifier_id in &input.modifier_ids {
        let row: Option<(String, Decimal)> = sqlx::query_as(
            r#"
            SELECT m.name, m.price FROM product_modifiers pm
            JOIN modifiers m ON m.id = pm.modifier_id AND m.is_active = TRUE
            WHERE pm.product_id = $1 AND m.id = $2
            "#,
        )
        .bind(input.product_id)
        .bind(modifier_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        let Some((name, price)) = row else {
            return Err(ApiError::Validation(format!(
                "modifier {modifier_id} is not available for this product"
            )));
        };
        modifier_prices.push((*modifier_id, name, price));
    }

    let mods_sum: Decimal = modifier_prices.iter().map(|(_, _, p)| *p).sum();
    let line_total =
        round2((unit_price + mods_sum) * Decimal::from(input.quantity)) - input.line_discount;
    if line_total < Decimal::ZERO {
        return Err(ApiError::Validation(
            "line discount exceeds line amount".into(),
        ));
    }

    let (item_id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO order_items (order_id, product_id, product_name, unit_price, quantity, line_discount, line_total, notes)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id
        "#,
    )
    .bind(order_id)
    .bind(input.product_id)
    .bind(&product_name)
    .bind(unit_price)
    .bind(input.quantity)
    .bind(input.line_discount)
    .bind(line_total)
    .bind(&input.notes)
    .fetch_one(&mut **tx)
    .await
    .map_err(ApiError::from)?;

    for (modifier_id, name, price) in modifier_prices {
        sqlx::query(
            "INSERT INTO order_item_modifiers (order_item_id, modifier_id, modifier_name, modifier_price) VALUES ($1, $2, $3, $4)",
        )
        .bind(item_id)
        .bind(modifier_id)
        .bind(name)
        .bind(price)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
    }

    Ok(item_id)
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/orders", get(list_orders).post(lifecycle::create_order))
        .route("/orders/{id}", get(get_order))
        .route("/orders/{id}/items", post(add_items))
        .route(
            "/orders/{id}/items/{item_id}",
            axum::routing::patch(update_item),
        )
        .route("/orders/{id}/items/{item_id}/void", post(void_item))
        .route("/orders/{id}/submit", post(submit_order))
        .route("/orders/{id}/hold", post(hold_order))
        .route("/orders/{id}/resume", post(resume_order))
        .route("/orders/{id}/complete", post(complete_order))
        .route("/orders/{id}/cancel", post(cancel_order))
        .route("/orders/{id}/transfer", post(transfer_order))
        .route("/orders/{id}/split", post(split_order))
        .route("/orders/{id}/merge", post(merge_order))
        .route("/orders/{id}/discounts", post(add_discount))
        .route(
            "/orders/{id}/discounts/{discount_id}",
            axum::routing::delete(remove_discount),
        )
        .route("/orders/{id}/notes", post(add_note))
        .route("/orders/{id}/history", get(order_history))
        .layer(axum::extract::DefaultBodyLimit::max(1_000_000))
}
