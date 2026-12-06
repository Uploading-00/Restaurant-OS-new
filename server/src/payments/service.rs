//! Payment domain service: one authoritative settlement path shared by the
//! REST handler and any future integrations. Idempotency is enforced at the
//! storage layer (unique (order_id, idempotency_key)) and honoured at the
//! domain layer (replay returns the original payment, never a second one).

use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::money::outstanding;
use crate::orders::service as order_service;
use crate::orders::wire::OrderStatus;
use crate::rbac::middleware::AuthContext;

pub struct PaymentResult {
    pub payment_id: Uuid,
    pub amount: Decimal,
    pub paid_total: Decimal,
    pub due_total: Decimal,
    pub order_status: OrderStatus,
    pub invoice_id: Option<Uuid>,
    pub invoice_number: Option<String>,
    /// Inventory items that fell low when the settlement consumed them.
    pub low_items: Vec<String>,
}

/// Record a payment for an order inside one transaction.
/// Returns (result, replayed). On replay the stored payment is returned and
/// no financial effect is re-applied.
#[allow(clippy::too_many_arguments)]
pub async fn record_payment(
    pool: &PgPool,
    order_id: Uuid,
    auth: &AuthContext,
    payment_method_id: &Uuid,
    amount: Decimal,
    idempotency_key: &str,
    reference: Option<&str>,
) -> ApiResult<(PaymentResult, bool)> {
    let settings = order_service::load_settings(pool).await?;
    let mut low_items: Vec<String> = Vec::new();
    let mut tx = pool.begin().await.map_err(ApiError::from)?;

    // Idempotency check FIRST: a replayed request returns the original
    // payment regardless of the order's current state (a completed order
    // must never turn a retry into a conflict or a second settlement).
    let existing: Option<(Uuid, Decimal)> = sqlx::query_as(
        "SELECT id, amount FROM payments WHERE order_id = $1 AND idempotency_key = $2",
    )
    .bind(order_id)
    .bind(idempotency_key)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    if let Some((payment_id, stored_amount)) = existing {
        // A retry with a different amount is a client bug, not a replay. Hiding
        // it would silently record the wrong figure on the caller's side.
        if stored_amount != amount {
            return Err(ApiError::Conflict(format!(
                "idempotency key already used for amount {stored_amount}, not {amount}"
            )));
        }
        let (order_status, paid, total, invoice_id, invoice_number): (
            String,
            Decimal,
            Decimal,
            Option<Uuid>,
            Option<String>,
        ) = sqlx::query_as(
            r#"
            SELECT o.status, o.paid_total, o.total, i.id, i.invoice_number
            FROM orders o
            LEFT JOIN invoices i ON i.order_id = o.id
            WHERE o.id = $1
            "#,
        )
        .bind(order_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        let order_status = OrderStatus::from_code(&order_status)
            .ok_or_else(|| ApiError::internal("order has an unknown status"))?;

        tx.commit().await.map_err(ApiError::from)?;
        return Ok((
            PaymentResult {
                payment_id,
                amount: stored_amount,
                paid_total: paid,
                due_total: total - paid,
                order_status,
                invoice_id,
                invoice_number,
                low_items: Vec::new(),
            },
            true,
        ));
    }

    // Lock the order row: serializes concurrent settlements of the same order.
    let header = order_service::fetch_order_header_conn(&mut tx, order_id).await?;
    if header.status == "draft" || header.status == "held" {
        return Err(ApiError::Conflict(
            "order must be submitted to the kitchen before payment".into(),
        ));
    }
    if header.status == "cancelled" {
        return Err(ApiError::Conflict("cannot pay a cancelled order".into()));
    }
    if header.status == "completed" {
        return Err(ApiError::Conflict("order is already fully settled".into()));
    }

    // The method must exist and be enabled; otherwise the insert would fail
    // with a raw FK error (500) or accept a disabled method (F-20).
    let method_active: Option<(bool,)> =
        sqlx::query_as("SELECT is_active FROM payment_methods WHERE id = $1")
            .bind(payment_method_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    match method_active {
        Some((true,)) => {}
        Some((false,)) => return Err(ApiError::Unprocessable("payment method is disabled".into())),
        None => return Err(ApiError::Validation("unknown payment method".into())),
    }

    let due = outstanding(header.total, header.paid_total);
    if amount > due {
        return Err(ApiError::Validation(format!(
            "payment {amount} exceeds outstanding {due}",
        )));
    }

    // Idempotent insert: duplicate key ⇒ fetch and return the stored payment.
    // The open-shift lookup takes FOR UPDATE so it serializes against
    // close_shift's own row lock: a payment either commits before the close
    // snapshot (and is counted in the variance) or lands shift-less on a
    // closed shift — it can never straddle both.
    let inserted = sqlx::query_as::<_, (Uuid,)>(
        r#"
        INSERT INTO payments (order_id, payment_method_id, amount, currency, reference, idempotency_key, received_by, shift_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, (SELECT id FROM shifts WHERE status = 'open' LIMIT 1 FOR UPDATE))
        ON CONFLICT (order_id, idempotency_key) DO NOTHING
        RETURNING id
        "#,
    )
    .bind(order_id)
    .bind(payment_method_id)
    .bind(amount)
    .bind(&settings.base_currency)
    .bind(reference)
    .bind(idempotency_key)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    let (payment_id, replayed): (Uuid, bool) = match inserted {
        Some((id,)) => (id, false),
        None => {
            let row: Option<(Uuid, Decimal)> = sqlx::query_as(
                "SELECT id, amount FROM payments WHERE order_id = $1 AND idempotency_key = $2",
            )
            .bind(order_id)
            .bind(idempotency_key)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
            let Some((id, _stored_amount)) = row else {
                return Err(ApiError::internal(
                    "idempotency insert failed without a stored row",
                ));
            };
            (id, true)
            // stored_amount reserved for strict-equality replay checks later
        }
    };

    let _ = replayed;

    // Update paid_total; complete the order + issue the invoice when settled.
    let now_paid = header.paid_total + if replayed { Decimal::ZERO } else { amount };
    let mut invoice_id: Option<Uuid> = None;
    let mut invoice_number: Option<String> = None;
    let mut order_status = OrderStatus::from_code(&header.status)
        .ok_or_else(|| ApiError::internal("order has an unknown status"))?;

    if !replayed {
        sqlx::query("UPDATE orders SET paid_total = $2, version = version + 1, updated_at = now() WHERE id = $1")
            .bind(order_id)
            .bind(now_paid)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    }

    if now_paid >= header.total && header.status == "submitted" {
        // Full settlement: complete the order atomically.
        sqlx::query(
            "UPDATE orders SET status = 'completed', completed_at = now(), closed_by = $2, version = version + 1, updated_at = now() WHERE id = $1",
        )
        .bind(order_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        order_service::record_transition(
            &mut tx,
            order_id,
            "submitted",
            "completed",
            Some(auth.user_id),
            Some("fully paid"),
        )
        .await?;
        order_service::release_table(&mut tx, order_id, Some(auth.user_id)).await?;
        order_status = OrderStatus::Completed;

        // Phase 5 (D-11): deduct linked ingredients with the settlement,
        // same transaction — shortfall never blocks service (low-stock event
        // is published by the caller after commit).
        low_items =
            crate::catalog::inventory::consume_for_order(&mut tx, order_id, auth.user_id).await?;

        // Invoice issued in the same transaction (source-linked, actor recorded).
        let number = order_service::next_invoice_number(&mut tx).await?;
        let (inv_id,): (Uuid,) = sqlx::query_as(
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
        .bind(&settings.base_currency)
        .bind(auth.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        invoice_id = Some(inv_id);
        invoice_number = Some(number);
    }

    // Ledger (D-16): the payment and its invoice post inside the same
    // transaction as the settlement, so cash, revenue, VAT, discounts and
    // customer deposits can never diverge from the payment row.
    if !replayed {
        let method_code: String =
            sqlx::query_scalar("SELECT code FROM payment_methods WHERE id = $1")
                .bind(payment_method_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        crate::ledger::post_payment(
            &mut tx,
            payment_id,
            &method_code,
            amount,
            &order_id.to_string(),
        )
        .await?;
        if let (Some(invoice_id), Some(number)) = (invoice_id, invoice_number.as_deref()) {
            crate::ledger::post_invoice(
                &mut tx,
                invoice_id,
                number,
                header.subtotal,
                header.discount_total,
                header.tax_total,
                header.total,
            )
            .await?;
        }
    }

    tx.commit().await.map_err(ApiError::from)?;

    if !low_items.is_empty() {
        tracing::warn!(order_id = %order_id, items = ?low_items, "inventory low after order completion");
    }

    Ok((
        PaymentResult {
            payment_id,
            amount,
            paid_total: now_paid,
            due_total: header.total - now_paid,
            order_status,
            invoice_id,
            invoice_number,
            low_items,
        },
        replayed,
    ))
}
