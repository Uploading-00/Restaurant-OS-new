//! Payment recording (Phase 3, financial-integrity skill).
//! - Idempotency key unique per order: replays return the original payment.
//! - All money math is Decimal inside one transaction.
//! - Full settlement completes the order and issues the invoice atomically.

pub mod service;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

#[derive(Deserialize)]
struct ListPaymentsQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    order_id: Option<Uuid>,
    #[serde(default)]
    since: Option<String>,
    #[serde(default)]
    until: Option<String>,
}

async fn list_payments(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ListPaymentsQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("payments.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 100);

    let rows: Vec<(Uuid, Uuid, String, rust_decimal::Decimal, String, Option<String>, chrono::DateTime<chrono::Utc>, Option<Uuid>, Option<String>)> = sqlx::query_as(
        r#"
        SELECT p.id, p.order_id, m.name, p.amount, p.status, p.reference, p.received_at, p.received_by, p.idempotency_key
        FROM payments p
        JOIN payment_methods m ON m.id = p.payment_method_id
        WHERE ($1::UUID IS NULL OR p.order_id = $1)
          AND ($2::TIMESTAMPTZ IS NULL OR p.received_at >= $2)
          AND ($3::TIMESTAMPTZ IS NULL OR p.received_at <= $3)
        ORDER BY p.received_at DESC
        LIMIT $4 OFFSET $5
        "#,
    )
    .bind(q.order_id)
    .bind(q.since.as_deref().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&chrono::Utc))))
    .bind(q.until.as_deref().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&chrono::Utc))))
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let (total,): (i64,) = sqlx::query_as(
        r#"
        SELECT count(*) FROM payments p
        WHERE ($1::UUID IS NULL OR p.order_id = $1)
          AND ($2::TIMESTAMPTZ IS NULL OR p.received_at >= $2)
          AND ($3::TIMESTAMPTZ IS NULL OR p.received_at <= $3)
        "#,
    )
    .bind(q.order_id)
    .bind(q.since.as_deref().and_then(|s| {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&chrono::Utc))
    }))
    .bind(q.until.as_deref().and_then(|s| {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&chrono::Utc))
    }))
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, order_id, method, amount, status, reference, received_at, received_by, key)| {
            json!({ "id": id, "order_id": order_id, "method": method, "amount": amount.to_string(),
                    "status": status, "reference": reference, "received_at": received_at,
                    "received_by": received_by, "idempotency_key": key })
        })
        .collect();

    Ok(ok(
        &request_id.to_string(),
        Paged {
            items,
            page,
            page_size,
            total,
        },
    ))
}

async fn list_payment_methods(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require_any(&["payments.view", "orders.view"])?;
    let rows: Vec<(Uuid, String, String, bool)> = sqlx::query_as(
        "SELECT id, code, name, is_active FROM payment_methods WHERE is_active = TRUE ORDER BY id",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, code, name, is_active)| json!({ "id": id, "code": code, "name": name, "is_active": is_active }))
        .collect();
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

#[derive(Deserialize)]
struct CreatePaymentBody {
    payment_method_id: Uuid,
    #[serde(with = "crate::money::decimal_string")]
    amount: rust_decimal::Decimal,
    /// Client-generated unique key; replays return the original payment.
    idempotency_key: String,
    #[serde(default)]
    reference: Option<String>,
}

async fn create_payment(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<CreatePaymentBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("payments.create")?;
    if body.amount <= rust_decimal::Decimal::ZERO {
        return Err(ApiError::Validation(
            "payment amount must be positive".into(),
        ));
    }
    if body.idempotency_key.trim().is_empty() || body.idempotency_key.len() > 200 {
        return Err(ApiError::Validation(
            "idempotency_key is required (1-200 chars)".into(),
        ));
    }

    let (result, replayed) = service::record_payment(
        &state.pool,
        order_id,
        &auth,
        &body.payment_method_id,
        body.amount,
        &body.idempotency_key,
        body.reference.as_deref(),
    )
    .await?;

    if !replayed {
        state.hub.publish(crate::events::Event::new(
            "payments.created",
            request_id,
            json!({ "payment_id": result.payment_id, "order_id": order_id, "amount": result.amount.to_string() }),
        ));
        if let Some(invoice_id) = result.invoice_id {
            state.hub.publish(crate::events::Event::new(
                "orders.completed",
                request_id,
                json!({ "order_id": order_id, "invoice_id": invoice_id, "invoice_number": result.invoice_number }),
            ));

            // Phase 4: receipt print job for the settled invoice (best-effort —
            // no printer configured or send failure leaves the job in spool).
            let _ = crate::printing::enqueue_receipt(&state, invoice_id).await;
        }
        // Phase 5 (D-11): warn the floor about ingredients that ran low.
        if !result.low_items.is_empty() {
            state.hub.publish(crate::events::Event::new(
                "inventory.low_stock",
                request_id,
                json!({ "order_id": order_id, "items": result.low_items }),
            ));
        }
        let actor = AuditActor {
            user_id: Some(auth.user_id),
            username: Some(auth.username.clone()),
            ip: None,
        };
        record(&state.pool, request_id, &actor, "payment.created", "payment", Some(result.payment_id), json!({
            "order_id": order_id, "amount": result.amount.to_string(), "invoice": result.invoice_number
        }))
        .await?;
    } else {
        state.hub.publish(crate::events::Event::new(
            "payments.updated",
            request_id,
            json!({ "payment_id": result.payment_id, "order_id": order_id, "replayed": true }),
        ));
    }

    Ok(ok(
        &request_id.to_string(),
        json!({
            "payment_id": result.payment_id,
            "amount": result.amount.to_string(),
            "paid_total": result.paid_total.to_string(),
            "due_total": result.due_total.to_string(),
            "order_status": result.order_status,
            "invoice_id": result.invoice_id,
            "invoice_number": result.invoice_number,
            "replayed": replayed,
        }),
    ))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/payments", get(list_payments))
        .route("/payment-methods", get(list_payment_methods))
        .route("/orders/{id}/payments", post(create_payment))
}
