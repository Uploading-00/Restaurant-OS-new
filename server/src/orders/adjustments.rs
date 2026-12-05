//! Adjustments to an open order: discounts (with their server-computed
//! amount), free-text notes and the status history read.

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
use super::dto::{DiscountBody, NoteBody};
use super::payload::load_order_payload;
use super::service;

pub(super) async fn add_discount(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<DiscountBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.discount")?;
    if !["percentage", "fixed_amount"].contains(&body.discount_type.as_str()) {
        return Err(ApiError::Validation(
            "discount_type must be percentage or fixed_amount".into(),
        ));
    }
    if body.value < Decimal::ZERO {
        return Err(ApiError::Validation("discount value must be >= 0".into()));
    }
    if body.discount_type == "percentage" && body.value > Decimal::from(100) {
        return Err(ApiError::Validation(
            "percentage discount must be <= 100".into(),
        ));
    }

    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(format!(
            "cannot discount a {} order",
            header.status
        )));
    }
    // Changing totals after a payment would desynchronise paid_total and the
    // invoice; the refund path must run first (F-05).
    if header.paid_total > Decimal::ZERO {
        return Err(ApiError::Conflict(
            "order has payments; refund the invoice before changing discounts".into(),
        ));
    }

    // Amount is computed server-side from the subtotal remaining after
    // previously applied discounts; cumulative discounts cannot exceed subtotal.
    let amount = if body.discount_type == "percentage" {
        round2((header.subtotal - header.discount_total) * body.value / Decimal::from(100))
    } else {
        round2(body.value)
    };
    if amount + header.discount_total > header.subtotal {
        return Err(ApiError::Validation(
            "total discounts cannot exceed the order subtotal".into(),
        ));
    }
    if amount <= Decimal::ZERO {
        return Err(ApiError::Validation(
            "discount amount computes to zero".into(),
        ));
    }

    sqlx::query(
        "INSERT INTO order_discounts (order_id, discount_type, value, amount, name, created_by) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(order_id)
    .bind(&body.discount_type)
    .bind(body.value)
    .bind(amount)
    .bind(&body.name)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    service::recompute_totals(&mut tx, order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "discount_added" }),
    ));
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.discount_added",
        "order",
        Some(order_id),
        json!({ "type": body.discount_type, "amount": amount.to_string() }),
    )
    .await?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

pub(super) async fn remove_discount(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path((order_id, discount_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.discount")?;
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(format!(
            "cannot change discounts of a {} order",
            header.status
        )));
    }
    if header.paid_total > Decimal::ZERO {
        return Err(ApiError::Conflict(
            "order has payments; refund the invoice before changing discounts".into(),
        ));
    }
    let result = sqlx::query("DELETE FROM order_discounts WHERE id = $1 AND order_id = $2")
        .bind(discount_id)
        .bind(order_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("discount not found".into()));
    }
    service::recompute_totals(&mut tx, order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

pub(super) async fn add_note(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<NoteBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    if body.note.trim().is_empty() {
        return Err(ApiError::Validation("note is empty".into()));
    }
    // Verify the order exists so a bad id surfaces as 404, not as a raw FK
    // violation mapped to the generic 409 constraint error.
    let exists: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::from)?;
    if exists.is_none() {
        return Err(ApiError::NotFound("order not found".into()));
    }
    sqlx::query("INSERT INTO order_notes (order_id, note, created_by) VALUES ($1, $2, $3)")
        .bind(order_id)
        .bind(body.note.trim())
        .bind(auth.user_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

pub(super) async fn order_history(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.view")?;
    let rows: Vec<(
        Uuid,
        Option<String>,
        String,
        Option<Uuid>,
        Option<String>,
        chrono::DateTime<chrono::Utc>,
    )> = sqlx::query_as(
        r#"
        SELECT id, from_status, to_status, changed_by, reason, created_at
        FROM order_status_history WHERE order_id = $1 ORDER BY created_at
        "#,
    )
    .bind(order_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, from, to, by, reason, at)| json!({ "id": id, "from_status": from, "to_status": to, "changed_by": by, "reason": reason, "at": at }))
        .collect();
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}
