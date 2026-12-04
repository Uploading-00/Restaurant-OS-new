//! Products report: units and revenue per product, plus its export table.

use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::error::{ApiError, ApiResult};

use super::period::{currency, f2, Range};
use super::Table;

#[derive(sqlx::FromRow)]
struct ProductRow {
    name: String,
    quantity: i64,
    revenue: Decimal,
    orders: i64,
}

pub(super) async fn load_products(
    pool: &PgPool,
    range: &Range,
    limit: i64,
) -> ApiResult<(Value, Table)> {
    let currency = currency(pool).await?;
    let limit = limit.clamp(1, 500);
    let rows: Vec<ProductRow> = sqlx::query_as(
        r#"
        SELECT oi.product_name AS name,
               SUM(oi.quantity)::bigint AS quantity,
               SUM(oi.line_total)       AS revenue,
               COUNT(DISTINCT o.id)     AS orders
        FROM order_items oi
        JOIN orders o ON o.id = oi.order_id
        WHERE oi.status <> 'void'
          AND o.status = 'completed'
          AND EXISTS (
              SELECT 1 FROM payments p
              WHERE p.order_id = o.id AND p.status = 'completed'
                AND p.received_at >= $1 AND p.received_at < $2
          )
        GROUP BY oi.product_name
        ORDER BY revenue DESC
        LIMIT $3
        "#,
    )
    .bind(range.start)
    .bind(range.end)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let quantity: i64 = rows.iter().map(|r| r.quantity).sum();
    let revenue: Decimal = rows.iter().map(|r| r.revenue).sum();

    let payload = json!({
        "report": "products",
        "currency": currency,
        "from": range.from.to_string(),
        "to": range.to.to_string(),
        "totals": {
            "products": rows.len(),
            "quantity": quantity,
            "revenue": f2(revenue),
        },
        "rows": rows.iter().map(|r| json!({
            "name": r.name,
            "quantity": r.quantity,
            "revenue": f2(r.revenue),
            "orders_count": r.orders,
        })).collect::<Vec<_>>(),
    });

    let table = Table {
        columns: vec!["Product", "Quantity", "Revenue", "Orders"],
        rows: rows
            .iter()
            .map(|r| {
                vec![
                    r.name.clone(),
                    r.quantity.to_string(),
                    f2(r.revenue),
                    r.orders.to_string(),
                ]
            })
            .collect(),
    };
    Ok((payload, table))
}
