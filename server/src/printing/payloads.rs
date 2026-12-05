//! Server-computed ESC/POS payloads (the client never prints numbers).

use rust_decimal::Decimal;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

use super::escpos;

pub(super) async fn receipt_payload(
    pool: &sqlx::PgPool,
    invoice_id: Uuid,
    footer: &str,
) -> ApiResult<(Vec<u8>, String)> {
    #[derive(sqlx::FromRow)]
    struct Inv {
        invoice_number: String,
        issue_date: chrono::DateTime<chrono::Utc>,
        subtotal: Decimal,
        discount_total: Decimal,
        tax_total: Decimal,
        total: Decimal,
        currency: String,
        order_id: Uuid,
        issued_by_name: String,
        order_number: i64,
        table_name: Option<String>,
    }
    let inv: Inv = sqlx::query_as(
        r#"
        SELECT i.invoice_number, i.issue_date, i.subtotal, i.discount_total, i.tax_total,
               i.total, i.currency, i.order_id, u.username AS issued_by_name,
               o.order_number, dt.name AS table_name
        FROM invoices i
        JOIN users u ON u.id = i.issued_by
        JOIN orders o ON o.id = i.order_id
        LEFT JOIN dining_tables dt ON dt.id = o.table_id
        WHERE i.id = $1
        "#,
    )
    .bind(invoice_id)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::NotFound("invoice not found".into()))?;

    #[derive(sqlx::FromRow)]
    struct Item {
        product_name: String,
        quantity: i32,
        unit_price: Decimal,
        line_total: Decimal,
    }
    let items: Vec<Item> = sqlx::query_as(
        r#"
        SELECT product_name, quantity, unit_price, line_total
        FROM order_items WHERE order_id = $1 AND status <> 'void'
        ORDER BY created_at
        "#,
    )
    .bind(inv.order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    #[derive(sqlx::FromRow)]
    struct Pay {
        method: String,
        amount: Decimal,
    }
    let pays: Vec<Pay> = sqlx::query_as(
        r#"
        SELECT pm.code AS method, p.amount
        FROM payments p JOIN payment_methods pm ON pm.id = p.payment_method_id
        WHERE p.order_id = $1 AND p.status = 'completed'
        ORDER BY p.received_at
        "#,
    )
    .bind(inv.order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let restaurant_name: String =
        sqlx::query_scalar("SELECT restaurant_name FROM restaurant_settings LIMIT 1")
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;

    let f2 = |d: Decimal| d.to_string();
    let data = escpos::ReceiptData {
        restaurant_name,
        invoice_number: inv.invoice_number.clone(),
        issue_date: inv.issue_date,
        cashier: inv.issued_by_name,
        order_number: inv.order_number,
        table_name: inv.table_name,
        items: items
            .into_iter()
            .map(|i| {
                (
                    i.product_name,
                    i.quantity,
                    f2(i.unit_price),
                    f2(i.line_total),
                )
            })
            .collect(),
        subtotal: f2(inv.subtotal),
        discount: f2(inv.discount_total),
        tax: f2(inv.tax_total),
        total: f2(inv.total),
        payments: pays.into_iter().map(|p| (p.method, f2(p.amount))).collect(),
        currency: inv.currency.clone(),
        footer: footer.to_string(),
    };
    Ok((escpos::build_receipt(&data), inv.invoice_number))
}

pub(super) async fn ticket_payload(
    pool: &sqlx::PgPool,
    ticket_id: Uuid,
) -> ApiResult<(Vec<u8>, String)> {
    #[derive(sqlx::FromRow)]
    struct T {
        ticket_number: i64,
        order_number: i64,
        station: String,
        table_name: Option<String>,
        order_type: String,
        sent_at: chrono::DateTime<chrono::Utc>,
    }
    let t: T = sqlx::query_as(
        r#"
        SELECT t.ticket_number, o.order_number, s.name AS station,
               dt.name AS table_name, o.order_type, t.sent_at
        FROM kds_tickets t
        JOIN orders o ON o.id = t.order_id
        JOIN kds_stations s ON s.id = t.station_id
        LEFT JOIN dining_tables dt ON dt.id = o.table_id
        WHERE t.id = $1
        "#,
    )
    .bind(ticket_id)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::NotFound("ticket not found".into()))?;

    #[derive(sqlx::FromRow)]
    struct It {
        product_name: String,
        quantity: i32,
        notes: Option<String>,
    }
    let items: Vec<It> = sqlx::query_as(
        "SELECT product_name, quantity, notes FROM kds_ticket_items WHERE ticket_id = $1 AND status <> 'void' ORDER BY created_at",
    )
    .bind(ticket_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let data = escpos::TicketData {
        ticket_number: t.ticket_number,
        order_number: t.order_number,
        station: t.station,
        table_name: t.table_name,
        order_type: t.order_type,
        sent_at: t.sent_at,
        items: items
            .into_iter()
            .map(|i| (i.product_name, i.quantity, i.notes))
            .collect(),
    };
    Ok((
        escpos::build_kitchen_ticket(&data),
        format!("ticket-{}", t.ticket_number),
    ))
}
