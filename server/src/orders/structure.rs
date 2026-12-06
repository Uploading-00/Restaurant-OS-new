//! Structural changes that move an order or its lines between tables and
//! orders: transfer, split and merge. The recorded decisions (no split or
//! merge with payments, deterministic lock order for merges) are untouched.

use axum::extract::{Path, State};
use axum::Json;
use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;

use crate::audit::record;
use crate::error::{ApiError, ApiResult};
use crate::money::line_total as line_total_for;
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

use super::actor;
use super::dto::{MergeBody, SplitBody, TransferBody};
use super::payload::load_order_payload;
use super::service;

pub(super) async fn transfer_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<TransferBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    service::check_version(&header, body.expected_version)?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(
            "closed orders cannot be transferred".into(),
        ));
    }
    let Some(from_table) = header.table_id else {
        return Err(ApiError::Validation(
            "order has no table (takeaway); set one via a new order".into(),
        ));
    };

    service::transfer_order_tables(
        &mut tx,
        order_id,
        from_table,
        body.to_table_id,
        Some(auth.user_id),
    )
    .await?;
    sqlx::query(
        "UPDATE orders SET table_id = $2, version = version + 1, updated_at = now() WHERE id = $1",
    )
    .bind(order_id)
    .bind(body.to_table_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "transferred", "to_table": body.to_table_id }),
    ));
    state.hub.publish(crate::events::Event::new(
        "tables.status.changed",
        request_id,
        json!({ "table_id": body.to_table_id, "to": "occupied", "order_id": order_id }),
    ));
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.transferred",
        "order",
        Some(order_id),
        json!({ "from_table": from_table, "to_table": body.to_table_id }),
    )
    .await?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

/// Split items out of an order into a new order (optionally on another table).
/// Payments stay with the source order; the new order starts as draft.
pub(super) async fn split_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<SplitBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    if body.items.is_empty() {
        return Err(ApiError::Validation(
            "at least one item quantity is required to split".into(),
        ));
    }
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(format!(
            "cannot split a {} order",
            header.status
        )));
    }
    if header.paid_total > Decimal::ZERO {
        return Err(ApiError::Conflict(
            "cannot split an order that already has payments (recorded decision)".into(),
        ));
    }

    let new_table = body.to_table_id.or(header.table_id);
    let (new_order_id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO orders (order_type, table_id, guest_count, opened_by, notes, currency, shift_id)
        VALUES ($1, $2, $3, $4, $5, $6, (SELECT id FROM shifts WHERE status = 'open' LIMIT 1))
        RETURNING id
        "#,
    )
    .bind("dine_in")
    .bind(new_table)
    .bind(1)
    .bind(auth.user_id)
    .bind("split")
    .bind(&settings.base_currency)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    if let Some(table_id) = new_table {
        service::occupy_table(&mut tx, table_id, new_order_id, Some(auth.user_id)).await?;
    }

    for item in &body.items {
        if item.quantity <= 0 {
            return Err(ApiError::Validation(
                "split quantity must be positive".into(),
            ));
        }
        // Lock the source item row and validate available quantity.
        let src: Option<(Uuid, Decimal, i32, Option<String>)> = sqlx::query_as(
            r#"
            SELECT product_id, unit_price, quantity, notes FROM order_items
            WHERE id = $1 AND order_id = $2 AND status <> 'void' FOR UPDATE
            "#,
        )
        .bind(item.order_item_id)
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        let Some((product_id, unit_price, available, notes)) = src else {
            return Err(ApiError::NotFound(format!(
                "order item {} not found",
                item.order_item_id
            )));
        };
        if item.quantity > available {
            return Err(ApiError::Validation(format!(
                "cannot split {quantity} of an item with only {available} units",
                quantity = item.quantity,
                available = available
            )));
        }

        // Move modifiers proportionally to one new unit line (same set).
        let modifiers: Vec<(Option<Uuid>, String, Decimal)> = sqlx::query_as(
            "SELECT modifier_id, modifier_name, modifier_price FROM order_item_modifiers WHERE order_item_id = $1",
        )
        .bind(item.order_item_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        let mods_sum: Decimal = modifiers.iter().map(|(_, _, p)| *p).sum();
        let line_total = line_total_for(unit_price, mods_sum, item.quantity);

        let (new_item_id,): (Uuid,) = sqlx::query_as(
            r#"
            INSERT INTO order_items (order_id, product_id, product_name, unit_price, quantity, line_discount, line_total, notes)
            VALUES ($1, $2, (SELECT product_name FROM order_items WHERE id = $3), $4, $5, 0, $6, $7)
            RETURNING id
            "#,
        )
        .bind(new_order_id)
        .bind(product_id)
        .bind(item.order_item_id)
        .bind(unit_price)
        .bind(item.quantity)
        .bind(line_total)
        .bind(notes)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        for (modifier_id, name, price) in &modifiers {
            sqlx::query(
                "INSERT INTO order_item_modifiers (order_item_id, modifier_id, modifier_name, modifier_price) VALUES ($1, $2, $3, $4)",
            )
            .bind(new_item_id)
            .bind(modifier_id)
            .bind(name)
            .bind(price)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        }

        // Reduce or remove the source line.
        if item.quantity == available {
            sqlx::query("DELETE FROM order_items WHERE id = $1")
                .bind(item.order_item_id)
                .execute(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        } else {
            let remaining = available - item.quantity;
            let remaining_total = line_total_for(unit_price, mods_sum, remaining);
            sqlx::query("UPDATE order_items SET quantity = $2, line_total = $3, updated_at = now() WHERE id = $1")
                .bind(item.order_item_id)
                .bind(remaining)
                .bind(remaining_total)
                .execute(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        }
    }

    service::record_transition(
        &mut tx,
        new_order_id,
        "",
        "draft",
        Some(auth.user_id),
        Some("created by split"),
    )
    .await?;
    service::recompute_totals(&mut tx, order_id, &settings).await?;
    service::recompute_totals(&mut tx, new_order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "split" }),
    ));
    state.hub.publish(crate::events::Event::new(
        "orders.created",
        request_id,
        json!({ "order_id": new_order_id, "change": "split_from", "split_from": order_id }),
    ));
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.split",
        "order",
        Some(order_id),
        json!({ "new_order": new_order_id }),
    )
    .await?;

    let payload = load_order_payload(&state.pool, new_order_id).await?;
    Ok(crate::response::created(&request_id.to_string(), payload))
}

/// Merge source order into target. Both must be open with zero payments
/// (recorded decision — merge-with-payments needs an owner decision).
pub(super) async fn merge_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>, // target
    Json(body): Json<MergeBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    if order_id == body.source_order_id {
        return Err(ApiError::Validation(
            "cannot merge an order into itself".into(),
        ));
    }
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    // Lock both orders in a deterministic (id) order first: fetching headers
    // in handler-argument order locks target-then-source in one direction and
    // source-then-target in the opposite one, deadlocking concurrent reverse
    // merges.
    let _lock_order: Vec<(Uuid,)> =
        sqlx::query_as("SELECT id FROM orders WHERE id = ANY($1) ORDER BY id FOR UPDATE")
            .bind(vec![order_id, body.source_order_id])
            .fetch_all(&mut *tx)
            .await
            .map_err(ApiError::from)?;

    let target = service::fetch_order_header_conn(&mut tx, order_id).await?;
    let source = service::fetch_order_header_conn(&mut tx, body.source_order_id).await?;

    for (label, h) in [("target", &target), ("source", &source)] {
        if h.status == "completed" || h.status == "cancelled" {
            let status = h.status.clone();
            return Err(ApiError::Conflict(format!(
                "cannot merge: {label} order is {status}"
            )));
        }
        if h.paid_total > Decimal::ZERO {
            return Err(ApiError::Conflict(format!(
                "cannot merge: {label} order has payments; settle or refund first (recorded decision)"
            )));
        }
    }

    // Move all live items to the target.
    sqlx::query("UPDATE order_items SET order_id = $2, updated_at = now() WHERE order_id = $1 AND status <> 'void'")
        .bind(source.id)
        .bind(target.id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    sqlx::query("UPDATE order_notes SET order_id = $2 WHERE order_id = $1")
        .bind(source.id)
        .bind(target.id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    // Close the source as cancelled with a merge reason (history preserved).
    sqlx::query("UPDATE orders SET status = 'cancelled', cancelled_at = now(), cancel_reason = $2, cancelled_by = $3, version = version + 1, updated_at = now() WHERE id = $1")
        .bind(source.id)
        .bind(format!("merged into order {target_id}", target_id = target.id))
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    service::record_transition(
        &mut tx,
        source.id,
        &source.status,
        "cancelled",
        Some(auth.user_id),
        Some("merged"),
    )
    .await?;
    let freed_table = service::release_table(&mut tx, source.id, Some(auth.user_id)).await?;

    service::recompute_totals(&mut tx, target.id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.cancelled",
        request_id,
        json!({ "order_id": source.id, "reason": "merged" }),
    ));
    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": target.id, "change": "merged_from", "merged_from": source.id }),
    ));
    if let Some(table_id) = freed_table {
        state.hub.publish(crate::events::Event::new(
            "tables.status.changed",
            request_id,
            json!({ "table_id": table_id, "to": "available" }),
        ));
    }
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.merged",
        "order",
        Some(target.id),
        json!({ "source": source.id }),
    )
    .await?;

    let payload = load_order_payload(&state.pool, target.id).await?;
    Ok(ok(&request_id.to_string(), payload))
}
