//! Invoice routes (Phase 3). Invoices are immutable once issued; the only
//! change is cancellation via the refund flow, which voids the payments and
//! reopens the order (recorded decision in docs/DECISIONS.md).

pub mod dto;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::orders::service as order_service;
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

use self::dto::{Invoice, InvoiceCancellation, InvoiceItem, InvoiceStatus, InvoiceSummary};

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    status: Option<String>,
}

async fn list_invoices(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ListQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("payments.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 100);

    let items: Vec<InvoiceSummary> = sqlx::query_as(
        r#"
        SELECT id, invoice_number, order_id, issue_date, subtotal, discount_total, tax_total, total, currency, status
        FROM invoices
        WHERE ($1::TEXT IS NULL OR status = $1)
        ORDER BY issue_date DESC
        LIMIT $2 OFFSET $3
        "#,
    )
    .bind(q.status.clone())
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let (total,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM invoices WHERE ($1::TEXT IS NULL OR status = $1)")
            .bind(q.status.clone())
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;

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

async fn get_invoice(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(invoice_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("payments.view")?;
    #[derive(sqlx::FromRow)]
    struct InvoiceRow {
        #[sqlx(flatten)]
        summary: InvoiceSummary,
        cancelled_by: Option<Uuid>,
        cancel_reason: Option<String>,
    }

    let row: Option<InvoiceRow> = sqlx::query_as(
        r#"
        SELECT id, invoice_number, order_id, issue_date, subtotal, discount_total, tax_total, total, currency, status,
               cancelled_by, cancel_reason
        FROM invoices WHERE id = $1
        "#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let Some(InvoiceRow {
        summary,
        cancelled_by,
        cancel_reason,
    }) = row
    else {
        return Err(ApiError::NotFound("invoice not found".into()));
    };
    let InvoiceSummary {
        id,
        invoice_number,
        order_id,
        issue_date,
        subtotal,
        discount_total,
        tax_total,
        total,
        currency,
        status,
    } = summary;

    // Line snapshot comes from the order items (source-linked).
    let items: Vec<InvoiceItem> = sqlx::query_as(
        r#"
        SELECT product_name AS name, unit_price, quantity, line_total
        FROM order_items WHERE order_id = $1 AND status <> 'void'
        ORDER BY created_at
        "#,
    )
    .bind(order_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    Ok(ok(
        &request_id.to_string(),
        Invoice {
            id,
            invoice_number,
            order_id,
            issue_date,
            subtotal,
            discount_total,
            tax_total,
            total,
            currency,
            status,
            cancelled_by,
            cancel_reason,
            items,
        },
    ))
}

#[derive(Deserialize)]
struct CancelInvoiceBody {
    reason: String,
}

/// Refund/cancellation flow: voids the invoice, voids its completed payments,
/// reopens the order to `submitted`, recomputes paid_total. One transaction.
async fn cancel_invoice(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(invoice_id): Path<Uuid>,
    Json(body): Json<CancelInvoiceBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.refund")?;
    if body.reason.trim().is_empty() {
        return Err(ApiError::Validation(
            "cancellation reason is required".into(),
        ));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let invoice: Option<(Uuid, String, InvoiceStatus)> =
        sqlx::query_as("SELECT id, invoice_number, status FROM invoices WHERE id = $1 FOR UPDATE")
            .bind(invoice_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    let Some((id, number, status)) = invoice else {
        return Err(ApiError::NotFound("invoice not found".into()));
    };
    if status != InvoiceStatus::Issued {
        return Err(ApiError::Conflict("invoice is already cancelled".into()));
    }

    let (order_id,): (Uuid,) = sqlx::query_as("SELECT order_id FROM invoices WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    sqlx::query(
        "UPDATE invoices SET status = 'cancelled', cancelled_by = $2, cancelled_at = now(), cancel_reason = $3 WHERE id = $1",
    )
    .bind(id)
    .bind(auth.user_id)
    .bind(body.reason.trim())
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    sqlx::query(
        r#"
        UPDATE payments
        SET status = 'void', voided_by = $2, voided_at = now(), void_reason = $3
        WHERE order_id = $1 AND status = 'completed'
        "#,
    )
    .bind(order_id)
    .bind(auth.user_id)
    .bind(format!("invoice {number} cancelled"))
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    // Reopen the order if it was completed (paid_total recomputed from data).
    let header = order_service::fetch_order_header_conn(&mut tx, order_id).await?;
    if header.status == "completed" {
        sqlx::query("UPDATE orders SET status = 'submitted', completed_at = NULL, closed_by = NULL, version = version + 1, updated_at = now() WHERE id = $1")
            .bind(order_id)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        order_service::record_transition(
            &mut tx,
            order_id,
            "completed",
            "submitted",
            Some(auth.user_id),
            Some(&format!("invoice {number} cancelled")),
        )
        .await?;
    }
    sqlx::query(
        r#"
        UPDATE orders SET paid_total = (
            SELECT COALESCE(SUM(amount), 0) FROM payments WHERE order_id = $1 AND status = 'completed'
        ), version = version + 1, updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(order_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    // A refunded sale must release the ingredients it consumed; otherwise the
    // stock keeps shrinking against a cancelled sale (F-18).
    crate::catalog::inventory::reverse_for_order(&mut tx, order_id, auth.user_id).await?;

    // Re-open the order's table: releasing it on completion must not leave a
    // live (submitted) order without a table after the refund.
    if let Some(table_id) = header.table_id {
        let freed = sqlx::query(
            "UPDATE dining_tables SET status = 'occupied', current_order_id = $2, updated_at = now() WHERE id = $1 AND current_order_id IS NULL",
        )
        .bind(table_id)
        .bind(order_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        if freed.rows_affected() > 0 {
            sqlx::query(
                "INSERT INTO table_status_history (table_id, from_status, to_status, order_id, changed_by, reason) VALUES ($1, 'available', 'occupied', $2, $3, 'invoice cancelled')",
            )
            .bind(table_id)
            .bind(order_id)
            .bind(auth.user_id)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        }
    }

    // Ledger (D-16): a refund is a reversal, never an edit of posted history.
    // The invoice entry and every payment entry of the order are reversed in
    // the same transaction; a locked period refuses the whole cancellation.
    let ledger_date = crate::ledger::business_date_conn(&mut tx).await?;
    let voided_payments: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM payments WHERE order_id = $1 AND status = 'void' ORDER BY received_at",
    )
    .bind(order_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    for (payment_id,) in voided_payments {
        if let Some(entry_id) = crate::ledger::find_entry(&mut tx, "payment", payment_id).await? {
            crate::ledger::reverse_entry(
                &mut tx,
                entry_id,
                ledger_date,
                &format!("invoice {number} cancelled"),
                Some(auth.user_id),
            )
            .await?;
        }
    }
    if let Some(entry_id) = crate::ledger::find_entry(&mut tx, "invoice", id).await? {
        crate::ledger::reverse_entry(
            &mut tx,
            entry_id,
            ledger_date,
            &format!("invoice {number} cancelled"),
            Some(auth.user_id),
        )
        .await?;
    }

    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "payments.updated",
        request_id,
        json!({ "order_id": order_id, "invoice_id": id, "status": "voided" }),
    ));
    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "invoice_cancelled", "invoice_number": number }),
    ));

    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "invoice.cancelled",
        "invoice",
        Some(id),
        json!({ "order_id": order_id, "reason": body.reason }),
    )
    .await?;

    Ok(ok(
        &request_id.to_string(),
        InvoiceCancellation {
            cancelled: true,
            invoice_number: number,
        },
    ))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/invoices", get(list_invoices))
        .route("/invoices/{id}", get(get_invoice))
        .route("/invoices/{id}/cancel", post(cancel_invoice))
}
