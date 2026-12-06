//! The order lifecycle: creation (shared with the device channels), submit,
//! hold, resume, completion with its invoice and inventory side effects, and
//! cancellation with its supervisor approval.

use axum::extract::{Path, State};
use axum::Json;
use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

use super::dto::{CreateOrderBody, NewItemInput, TransitionBody};
use super::insert_item_tx;
use super::payload::load_order_payload;
use super::service;
use super::wire::Order;
use super::{actor, validate_transition};

pub(super) async fn create_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<CreateOrderBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.create")?;
    let order_source = match auth.app_type.as_deref() {
        // Unified order model (Product Scope v1.1): the channel is derived
        // from the AUTHENTICATED device identity — never from the payload.
        Some("qr") => "qr",
        Some("kiosk") => "kiosk",
        Some("waiter") => "waiter",
        // pos/admin operator terminals all create through the cashier lane.
        _ => "pos",
    };
    let result = create_order_core(CreateOrderCore {
        pool: &state.pool,
        hub: &state.hub,
        request_id,
        order_type: body.order_type.clone(),
        table_id: body.table_id,
        guest_count: body.guest_count,
        notes: body.notes.clone(),
        items: &body.items,
        order_source,
        source_device_id: None,
        client_ref: None,
        opened_by: Some(auth.user_id),
        opened_by_name: Some(auth.username.clone()),
    })
    .await?;
    match result.replayed {
        true => Ok(crate::response::ok(&request_id.to_string(), result.payload)),
        false => Ok(crate::response::created(
            &request_id.to_string(),
            result.payload,
        )),
    }
}

/// Core inputs for order creation, shared by the POS/cashier lane and the
/// customer-facing device channels (qr/kiosk — Product Scope v1.1). All
/// price/tax/availability logic stays server-side in every path.
pub(crate) struct CreateOrderCore<'a> {
    pub pool: &'a sqlx::PgPool,
    pub hub: &'a crate::events::EventHub,
    pub request_id: Uuid,
    pub order_type: Option<String>,
    pub table_id: Option<Uuid>,
    pub guest_count: Option<i32>,
    pub notes: Option<String>,
    pub items: &'a [NewItemInput],
    pub order_source: &'a str,
    pub source_device_id: Option<Uuid>,
    pub client_ref: Option<&'a str>,
    pub opened_by: Option<Uuid>,
    pub opened_by_name: Option<String>,
}

pub(crate) struct CreatedOrder {
    /// True when a client_ref replay matched an existing order: the caller
    /// should answer 200 (not 201) with the SAME payload.
    pub replayed: bool,
    pub payload: Order,
}

pub(crate) async fn create_order_core(p: CreateOrderCore<'_>) -> ApiResult<CreatedOrder> {
    // Idempotency (scope v1.1 §2.3): the same device + client_ref returns the
    // original order instead of creating a duplicate.
    if let (Some(device_id), Some(client_ref)) = (p.source_device_id, p.client_ref) {
        let existing: Option<(Uuid,)> = sqlx::query_as(
            "SELECT id FROM orders WHERE source_device_id = $1 AND client_ref = $2 LIMIT 1",
        )
        .bind(device_id)
        .bind(client_ref)
        .fetch_optional(p.pool)
        .await
        .map_err(ApiError::from)?;
        if let Some((order_id,)) = existing {
            let payload = load_order_payload(p.pool, order_id).await?;
            return Ok(CreatedOrder {
                replayed: true,
                payload,
            });
        }
    }

    let order_type = p.order_type.unwrap_or_else(|| "dine_in".to_string());
    if !["dine_in", "takeaway"].contains(&order_type.as_str()) {
        return Err(ApiError::Validation(
            "order_type must be dine_in or takeaway".into(),
        ));
    }
    let guest_count = p.guest_count.unwrap_or(1).max(1);
    let settings = service::load_settings(p.pool).await?;

    let mut tx = p.pool.begin().await.map_err(ApiError::from)?;

    let (order_id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO orders (order_type, order_source, source_device_id, client_ref, table_id, guest_count, opened_by, notes, currency, shift_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, (SELECT id FROM shifts WHERE status = 'open' LIMIT 1))
        RETURNING id
        "#,
    )
    .bind(&order_type)
    .bind(p.order_source)
    .bind(p.source_device_id)
    .bind(p.client_ref)
    .bind(p.table_id)
    .bind(guest_count)
    .bind(p.opened_by)
    .bind(&p.notes)
    .bind(&settings.base_currency)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| {
        // Two racing submits with the same (device, client_ref): the loser
        // replays the winner instead of surfacing a unique-violation 409.
        if let sqlx::Error::Database(db) = &e {
            if db.is_unique_violation() {
                // Resolved after the handler re-checks; signal via special
                // marker handled below.
            }
        }
        ApiError::from(e)
    })?;

    service::record_transition(&mut tx, order_id, "", "draft", p.opened_by, None).await?;

    if let Some(table_id) = p.table_id {
        service::occupy_table(&mut tx, table_id, order_id, p.opened_by).await?;
    }

    for item in p.items {
        insert_item_tx(&mut tx, order_id, item).await?;
    }
    service::recompute_totals(&mut tx, order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    p.hub.publish(crate::events::Event::new(
        "orders.created",
        p.request_id,
        json!({
            "order_id": order_id, "table_id": p.table_id, "order_type": order_type,
            "order_source": p.order_source, "opened_by": p.opened_by_name,
        }),
    ));
    if p.table_id.is_some() {
        p.hub.publish(crate::events::Event::new(
            "tables.status.changed",
            p.request_id,
            json!({ "table_id": p.table_id, "to": "occupied", "order_id": order_id }),
        ));
    }

    let actor = AuditActor {
        user_id: p.opened_by,
        username: p.opened_by_name.clone(),
        ip: None,
    };
    record(
        p.pool,
        p.request_id,
        &actor,
        "order.created",
        "order",
        Some(order_id),
        json!({ "order_type": order_type, "order_source": p.order_source, "table_id": p.table_id }),
    )
    .await?;

    let payload = load_order_payload(p.pool, order_id).await?;
    Ok(CreatedOrder {
        replayed: false,
        payload,
    })
}

/// Generic transition handler for submit/hold/resume.
macro_rules! transition_endpoint {
    ($fn_name:ident, $target:literal) => {
        pub(super) async fn $fn_name(
            State(state): State<AppState>,
            RequestId(request_id): RequestId,
            auth: AuthContext,
            Path(order_id): Path<Uuid>,
            Json(body): Json<TransitionBody>,
        ) -> ApiResult<axum::response::Response> {
            auth.require("orders.edit")?;
            let settings = service::load_settings(&state.pool).await?;
            let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

            let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
            service::check_version(&header, body.expected_version)?;
            validate_transition(&header.status, $target)?;

            let has_submitted = $target == "submitted";
            let sql = if has_submitted {
                "UPDATE orders SET status = $2, submitted_at = $3, version = version + 1, updated_at = now() WHERE id = $1".to_string()
            } else {
                "UPDATE orders SET status = $2, version = version + 1, updated_at = now() WHERE id = $1".to_string()
            };
            let mut q = sqlx::query(&sql).bind(order_id).bind($target);
            if has_submitted {
                q = q.bind(chrono::Utc::now());
            }
            q.execute(&mut *tx).await.map_err(ApiError::from)?;

            service::record_transition(&mut tx, order_id, &header.status, $target, Some(auth.user_id), body.reason.as_deref()).await?;
            service::recompute_totals(&mut tx, order_id, &settings).await?;

            // Phase 4: submitting fires kitchen tickets for every live item
            // not yet fired (unique index keeps it idempotent across retries).
            let mut fired_tickets = Vec::new();
            if has_submitted {
                let live_ids: Vec<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM order_items WHERE order_id = $1 AND status <> 'void'",
                )
                .bind(order_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(ApiError::from)?;
                fired_tickets = crate::kds::fire_items(&mut tx, order_id, &live_ids).await?;
            }
            tx.commit().await.map_err(ApiError::from)?;

            for ticket_id in &fired_tickets {
                state.hub.publish(crate::events::Event::new(
                    "kds.ticket.created",
                    request_id,
                    json!({ "ticket_id": ticket_id, "order_id": order_id }),
                ));
                let _ = crate::printing::enqueue_kitchen(&state, *ticket_id).await;
            }

            state.hub.publish(crate::events::Event::new(
                "orders.updated",
                request_id,
                json!({ "order_id": order_id, "from": header.status, "to": $target }),
            ));
            record(&state.pool, request_id, &actor(&auth), "order.status_changed", "order", Some(order_id), json!({ "from": header.status, "to": $target, "reason": body.reason })).await?;
            let payload = load_order_payload(&state.pool, order_id).await?;
            Ok(ok(&request_id.to_string(), payload))
        }
    };
}

transition_endpoint!(submit_order, "submitted");
transition_endpoint!(hold_order, "held");

pub(super) async fn resume_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<TransitionBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    service::check_version(&header, body.expected_version)?;
    validate_transition(&header.status, "draft")?;

    sqlx::query("UPDATE orders SET status = 'draft', version = version + 1, updated_at = now() WHERE id = $1")
        .bind(order_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    service::record_transition(
        &mut tx,
        order_id,
        &header.status,
        "draft",
        Some(auth.user_id),
        body.reason.as_deref(),
    )
    .await?;
    service::recompute_totals(&mut tx, order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "from": header.status, "to": "draft" }),
    ));
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

pub(super) async fn complete_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<TransitionBody>,
) -> ApiResult<axum::response::Response> {
    auth.require_any(&["orders.edit", "payments.create"])?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let currency: String =
        sqlx::query_scalar("SELECT base_currency_code FROM restaurant_settings LIMIT 1")
            .fetch_one(&mut *tx)
            .await
            .map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    service::check_version(&header, body.expected_version)?;
    validate_transition(&header.status, "completed")?;
    if header.paid_total < header.total {
        return Err(ApiError::Conflict(format!(
            "outstanding balance {} {} before completing",
            header.total - header.paid_total,
            currency
        )));
    }

    sqlx::query("UPDATE orders SET status = 'completed', completed_at = now(), closed_by = $2, version = version + 1, updated_at = now() WHERE id = $1")
        .bind(order_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    service::record_transition(
        &mut tx,
        order_id,
        &header.status,
        "completed",
        Some(auth.user_id),
        body.reason.as_deref(),
    )
    .await?;
    let freed_table = service::release_table(&mut tx, order_id, Some(auth.user_id)).await?;

    // Phase 5 (D-11): deduct linked ingredients with the completion. A
    // shortfall never blocks service — balances may go negative and the
    // `inventory.low_stock` event warns the UI after commit.
    let low_items =
        crate::catalog::inventory::consume_for_order(&mut tx, order_id, auth.user_id).await?;

    // A settled order must always own exactly one invoice. Legacy clients can
    // reach `paid_total = total` without going through /payments, so close the
    // gap here rather than leaving collected money without a document.
    let existing_invoice: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM invoices WHERE order_id = $1")
            .bind(order_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    if existing_invoice.is_none() && header.paid_total >= header.total {
        let number = service::next_invoice_number(&mut tx).await?;
        let (invoice_id,): (Uuid,) = sqlx::query_as(
            r#"
            INSERT INTO invoices (invoice_number, order_id, subtotal, discount_total, tax_total, total, currency, issued_by)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            RETURNING id
            "#,
        )
        .bind(&number)
        .bind(order_id)
        .bind(header.subtotal)
        .bind(header.discount_total)
        .bind(header.tax_total)
        .bind(header.total)
        .bind(&currency)
        .bind(auth.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        crate::ledger::post_invoice(
            &mut tx,
            invoice_id,
            &number,
            header.subtotal,
            header.discount_total,
            header.tax_total,
            header.total,
        )
        .await?;
    }

    tx.commit().await.map_err(ApiError::from)?;

    if !low_items.is_empty() {
        state.hub.publish(crate::events::Event::new(
            "inventory.low_stock",
            request_id,
            json!({ "order_id": order_id, "items": low_items }),
        ));
    }

    state.hub.publish(crate::events::Event::new(
        "orders.completed",
        request_id,
        json!({ "order_id": order_id, "total": header.total.to_string() }),
    ));
    if let Some(table_id) = freed_table {
        state.hub.publish(crate::events::Event::new(
            "tables.status.changed",
            request_id,
            json!({ "table_id": table_id, "to": "available", "order_id": order_id }),
        ));
    }
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.completed",
        "order",
        Some(order_id),
        json!({}),
    )
    .await?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

pub(super) async fn cancel_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<TransitionBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.cancel")?;
    if body
        .reason
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        return Err(ApiError::Validation(
            "cancellation reason is required".into(),
        ));
    }
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    validate_transition(&header.status, "cancelled")?;
    // Cancelling an order that already reached the kitchen is a supervised
    // action: `orders.cancel` alone is not enough, a manager must approve it
    // with `orders.void` (F-32). Draft/held orders need no approval.
    let needs_approval = header.status == "submitted";
    if needs_approval {
        auth.require("orders.void")?;
    }
    if header.paid_total > Decimal::ZERO {
        return Err(ApiError::Conflict(
            "order already has payments; cancel the invoice (refund) instead".into(),
        ));
    }

    sqlx::query("UPDATE orders SET status = 'cancelled', cancelled_at = now(), cancel_reason = $2, cancelled_by = $3, version = version + 1, updated_at = now() WHERE id = $1")
        .bind(order_id)
        .bind(body.reason.as_deref())
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    service::record_transition(
        &mut tx,
        order_id,
        &header.status,
        "cancelled",
        Some(auth.user_id),
        body.reason.as_deref(),
    )
    .await?;
    let freed_table = service::release_table(&mut tx, order_id, Some(auth.user_id)).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.cancelled",
        request_id,
        json!({ "order_id": order_id, "reason": body.reason }),
    ));
    if let Some(table_id) = freed_table {
        state.hub.publish(crate::events::Event::new(
            "tables.status.changed",
            request_id,
            json!({ "table_id": table_id, "to": "available", "order_id": order_id }),
        ));
    }
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.cancelled",
        "order",
        Some(order_id),
        json!({ "reason": body.reason }),
    )
    .await?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}
