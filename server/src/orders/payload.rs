//! The canonical order payload: header, live items with their modifiers,
//! discounts, completed payments and notes, in one read-only round trip. Every
//! order route answers with this shape, so it lives on its own.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

use super::wire::{
    DiscountType, Order, OrderDiscount, OrderItem, OrderItemStatus, OrderModifier, OrderNote,
    OrderPaymentRef, OrderSource, OrderStatus, OrderType,
};

#[derive(sqlx::FromRow)]
struct OrderHeaderRow {
    id: Uuid,
    order_number: i64,
    order_type: OrderType,
    order_source: OrderSource,
    status: OrderStatus,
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
    submitted_at: Option<DateTime<Utc>>,
    completed_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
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
    status: OrderItemStatus,
}

#[derive(sqlx::FromRow)]
struct OrderDiscountRow {
    id: Uuid,
    discount_type: DiscountType,
    value: Decimal,
    amount: Decimal,
    name: Option<String>,
}

pub(crate) async fn load_order_payload(pool: &sqlx::PgPool, order_id: Uuid) -> ApiResult<Order> {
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
    let mut modifiers_by_item: HashMap<Uuid, Vec<OrderModifier>> = HashMap::new();
    for (item_id, name, price) in item_modifiers {
        modifiers_by_item
            .entry(item_id)
            .or_default()
            .push(OrderModifier { name, price });
    }

    let discounts: Vec<OrderDiscountRow> = sqlx::query_as(
        "SELECT id, discount_type, value, amount, name FROM order_discounts WHERE order_id = $1",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let payments: Vec<OrderPaymentRef> = sqlx::query_as(
        r#"
        SELECT p.id, m.name AS method, p.amount, p.status FROM payments p
        JOIN payment_methods m ON m.id = p.payment_method_id
        WHERE p.order_id = $1 AND p.status = 'completed'
        ORDER BY p.received_at
        "#,
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let notes: Vec<OrderNote> = sqlx::query_as(
        "SELECT note, created_at FROM order_notes WHERE order_id = $1 ORDER BY created_at DESC",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    Ok(Order {
        id: h.id,
        order_number: h.order_number,
        order_type: h.order_type,
        order_source: h.order_source,
        status: h.status,
        table_id: h.table_id,
        guest_count: h.guest_count,
        opened_by: h.opened_by,
        subtotal: h.subtotal,
        discount_total: h.discount_total,
        tax_total: h.tax_total,
        total: h.total,
        paid_total: h.paid_total,
        due_total: h.total - h.paid_total,
        currency: h.currency,
        version: h.version,
        submitted_at: h.submitted_at,
        completed_at: h.completed_at,
        created_at: h.created_at,
        items: items
            .into_iter()
            .map(|it| OrderItem {
                id: it.id,
                product_id: it.product_id,
                product_name: it.product_name,
                unit_price: it.unit_price,
                quantity: it.quantity,
                line_discount: it.line_discount,
                line_total: it.line_total,
                notes: it.notes,
                status: it.status,
                modifiers: modifiers_by_item.remove(&it.id).unwrap_or_default(),
            })
            .collect(),
        discounts: discounts
            .into_iter()
            .map(|d| OrderDiscount {
                id: d.id,
                discount_type: d.discount_type,
                value: d.value,
                amount: d.amount,
                name: d.name,
            })
            .collect(),
        payments,
        notes,
    })
}
