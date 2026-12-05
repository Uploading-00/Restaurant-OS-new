//! Line-level edits: append items, change a quantity or note, void a line.
//! Money rules are enforced here and in `super::insert_item_tx`; nothing about
//! them changed in the split.

use axum::extract::{Path, State};
use axum::Json;
use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;

use crate::audit::record;
use crate::error::{ApiError, ApiResult};
use crate::money::round2;
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

use super::actor;
use super::dto::{AddItemsBody, UpdateItemBody};
use super::insert_item_tx;
use super::payload::load_order_payload;
use super::service;

pub(super) async fn add_items(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<AddItemsBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    service::check_version(&header, body.expected_version)?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(format!(
            "cannot add items to a {} order",
            header.status
        )));
    }

    let mut added = Vec::new();
    for item in &body.items {
        let item_id = insert_item_tx(&mut tx, order_id, item).await?;
        added.push(item_id);
    }
    service::recompute_totals(&mut tx, order_id, &settings).await?;

    // Phase 4 re-fire rule (D-2): items added to an already-submitted order
    // fire new kitchen tickets for exactly those items.
    let mut fired_tickets = Vec::new();
    if header.status == "submitted" {
        fired_tickets = crate::kds::fire_items(&mut tx, order_id, &added).await?;
    }
    tx.commit().await.map_err(ApiError::from)?;

    for ticket_id in &fired_tickets {
        state.hub.publish(crate::events::Event::new(
            "kds.ticket.created",
            request_id,
            json!({ "ticket_id": ticket_id, "order_id": order_id }),
        ));
        // Best-effort kitchen print — failures only leave the job pending.
        let _ = crate::printing::enqueue_kitchen(&state, *ticket_id).await;
    }

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "items_added", "items": added.len() }),
    ));
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.items_added",
        "order",
        Some(order_id),
        json!({ "count": added.len() }),
    )
    .await?;

    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

pub(super) async fn update_item(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path((order_id, item_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateItemBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    service::check_version(&header, body.expected_version)?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(format!(
            "cannot edit items of a {} order",
            header.status
        )));
    }
    if header.paid_total > Decimal::ZERO {
        return Err(ApiError::Conflict(
            "order has payments; refund the invoice before editing items".into(),
        ));
    }

    let item: Option<(String, Decimal, i32)> = sqlx::query_as(
        "SELECT status, unit_price, quantity FROM order_items WHERE id = $1 AND order_id = $2 FOR UPDATE",
    )
    .bind(item_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    let Some((item_status, unit_price, _qty)) = item else {
        return Err(ApiError::NotFound("order item not found".into()));
    };
    if item_status == "void" {
        return Err(ApiError::Conflict("cannot edit a voided item".into()));
    }

    if let Some(quantity) = body.quantity {
        if quantity <= 0 {
            return Err(ApiError::Validation("quantity must be positive".into()));
        }
        // line_total recomputed server-side from stored unit_price + modifiers.
        let (mods_sum,): (Decimal,) = sqlx::query_as(
            "SELECT COALESCE(SUM(modifier_price), 0) FROM order_item_modifiers WHERE order_item_id = $1",
        )
        .bind(item_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        let (line_discount,): (Decimal,) =
            sqlx::query_as("SELECT line_discount FROM order_items WHERE id = $1")
                .bind(item_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        let line_total = round2((unit_price + mods_sum) * Decimal::from(quantity)) - line_discount;
        if line_total < Decimal::ZERO {
            return Err(ApiError::Validation(
                "line discount exceeds line amount".into(),
            ));
        }
        sqlx::query("UPDATE order_items SET quantity = $2, line_total = $3, updated_at = now() WHERE id = $1")
            .bind(item_id)
            .bind(quantity)
            .bind(line_total)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    }
    if let Some(notes) = &body.notes {
        sqlx::query("UPDATE order_items SET notes = $2, updated_at = now() WHERE id = $1")
            .bind(item_id)
            .bind(notes)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    }

    service::recompute_totals(&mut tx, order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "item_updated" }),
    ));
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

pub(super) async fn void_item(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path((order_id, item_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(format!(
            "cannot void items of a {} order",
            header.status
        )));
    }
    // Voiding after money was taken would drop `total` below `paid_total`,
    // leaving an un-invoiceable order with collected cash (F-05). The only
    // correct path is a refund of the invoice.
    if header.paid_total > Decimal::ZERO {
        return Err(ApiError::Conflict(
            "order has payments; cancel/refund the invoice before voiding items".into(),
        ));
    }

    let item: Option<(String, String, Decimal)> = sqlx::query_as(
        "SELECT status, product_name, line_total FROM order_items WHERE id = $1 AND order_id = $2",
    )
    .bind(item_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    let Some((item_status, item_name, item_total)) = item else {
        return Err(ApiError::NotFound("order item not found".into()));
    };
    if item_status == "void" {
        return Err(ApiError::NotFound("voidable item not found".into()));
    }
    // Once an item reached the kitchen, voiding it is a supervisor action
    // ("Void/Comp requires approval"): orders.edit alone is not enough.
    if item_status == "sent" {
        auth.require("orders.void")?;
    }

    sqlx::query("UPDATE order_items SET status = 'void', updated_at = now() WHERE id = $1 AND order_id = $2 AND status <> 'void'")
        .bind(item_id)
        .bind(order_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    service::recompute_totals(&mut tx, order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "item_voided" }),
    ));
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.item_voided",
        "order",
        Some(order_id),
        json!({
            "item_id": item_id,
            "product_name": item_name,
            "line_total": item_total.to_string(),
            "previous_status": item_status,
        }),
    )
    .await?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}
