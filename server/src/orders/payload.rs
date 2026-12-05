//! The canonical order payload: header, live items with their modifiers,
//! discounts, completed payments and notes, in one read-only round trip. Every
//! order route answers with this shape, so it lives on its own.

use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

#[derive(sqlx::FromRow)]
struct OrderHeaderRow {
    id: Uuid,
    order_number: i64,
    order_type: String,
    order_source: String,
    status: String,
    table_id: Option<Uuid>,
    guest_count: i32,
    opened_by: Option<Uuid>,
    subtotal: Decimal,
    discount_total: Decimal,
    tax_total: Decimal,
    total: Decimal,
    paid_total: Decimal,
    currency: String,
    version: i32,
    submitted_at: Option<chrono::DateTime<chrono::Utc>>,
    completed_at: Option<chrono::DateTime<chrono::Utc>>,
    created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(sqlx::FromRow)]
struct OrderItemRow {
    id: Uuid,
    product_id: Uuid,
    product_name: String,
    unit_price: Decimal,
    quantity: i32,
    line_discount: Decimal,
    line_total: Decimal,
    notes: Option<String>,
    status: String,
}

#[derive(sqlx::FromRow)]
struct OrderDiscountRow {
    id: Uuid,
    discount_type: String,
    value: Decimal,
    amount: Decimal,
    name: Option<String>,
}

pub(crate) async fn load_order_payload(
    pool: &sqlx::PgPool,
    order_id: Uuid,
) -> ApiResult<serde_json::Value> {
    let Some(h) = sqlx::query_as::<_, OrderHeaderRow>(
        r#"
        SELECT id, order_number, order_type, order_source, status, table_id, guest_count, opened_by,
               subtotal, discount_total, tax_total, total, paid_total, currency, version,
               submitted_at, completed_at, created_at
        FROM orders WHERE id = $1
        "#,
    )
    .bind(order_id)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?
    else {
        return Err(ApiError::NotFound("order not found".into()));
    };

    let items: Vec<OrderItemRow> = sqlx::query_as(
        r#"
        SELECT id, product_id, product_name, unit_price, quantity, line_discount, line_total, notes, status
        FROM order_items WHERE order_id = $1 AND status <> 'void'
        ORDER BY created_at
        "#,
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    // Chosen modifiers per item, so the cart can show "+ extra cheese (+2.00)"
    // without a second round-trip per line.
    let item_modifiers: Vec<(Uuid, String, Decimal)> = sqlx::query_as(
        r#"
        SELECT oim.order_item_id, oim.modifier_name, oim.modifier_price
        FROM order_item_modifiers oim
        JOIN order_items oi ON oi.id = oim.order_item_id
        WHERE oi.order_id = $1
        ORDER BY oim.modifier_name
        "#,
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;
    let mut modifiers_by_item: std::collections::HashMap<Uuid, Vec<serde_json::Value>> =
        std::collections::HashMap::new();
    for (item_id, name, price) in &item_modifiers {
        modifiers_by_item.entry(*item_id).or_default().push(json!({
            "name": name, "price": price.to_string()
        }));
    }

    let discounts: Vec<OrderDiscountRow> = sqlx::query_as(
        "SELECT id, discount_type, value, amount, name FROM order_discounts WHERE order_id = $1",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let payments: Vec<(Uuid, String, Decimal, String)> = sqlx::query_as(
        r#"
        SELECT p.id, m.name, p.amount, p.status FROM payments p
        JOIN payment_methods m ON m.id = p.payment_method_id
        WHERE p.order_id = $1 AND p.status = 'completed'
        ORDER BY p.received_at
        "#,
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let notes: Vec<(String, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        "SELECT note, created_at FROM order_notes WHERE order_id = $1 ORDER BY created_at DESC",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    Ok(json!({
        "id": h.id,
        "order_number": h.order_number,
        "order_type": h.order_type,
        "order_source": h.order_source,
        "status": h.status,
        "table_id": h.table_id,
        "guest_count": h.guest_count,
        "opened_by": h.opened_by,
        "subtotal": h.subtotal.to_string(),
        "discount_total": h.discount_total.to_string(),
        "tax_total": h.tax_total.to_string(),
        "total": h.total.to_string(),
        "paid_total": h.paid_total.to_string(),
        "due_total": (h.total - h.paid_total).to_string(),
        "currency": h.currency,
        "version": h.version,
        "submitted_at": h.submitted_at,
        "completed_at": h.completed_at,
        "created_at": h.created_at,
        "items": items.into_iter().map(|it| {
            let modifiers = modifiers_by_item.remove(&it.id).unwrap_or_default();
            json!({
                "id": it.id, "product_id": it.product_id, "product_name": it.product_name,
                "unit_price": it.unit_price.to_string(), "quantity": it.quantity,
                "line_discount": it.line_discount.to_string(), "line_total": it.line_total.to_string(),
                "notes": it.notes, "status": it.status,
                "modifiers": modifiers,
            })
        }).collect::<Vec<_>>(),
        "discounts": discounts.into_iter().map(|d| {
            json!({ "id": d.id, "type": d.discount_type, "value": d.value.to_string(), "amount": d.amount.to_string(), "name": d.name })
        }).collect::<Vec<_>>(),
        "payments": payments.into_iter().map(|(p_id, m_name, p_amount, p_status)| {
            json!({ "id": p_id, "method": m_name, "amount": p_amount.to_string(), "status": p_status })
        }).collect::<Vec<_>>(),
        "notes": notes.into_iter().map(|(note, at)| json!({ "note": note, "created_at": at })).collect::<Vec<_>>(),
    }))
}
