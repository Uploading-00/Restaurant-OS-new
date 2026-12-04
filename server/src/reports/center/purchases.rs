//! Purchases report: received supplier deliveries per period.

use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::error::{ApiError, ApiResult};

use super::period::{currency, f2, Range};
use super::Table;

#[derive(sqlx::FromRow)]
struct SupplierRow {
    supplier: String,
    orders_count: i64,
    total: Decimal,
}

pub(super) async fn load_purchases(pool: &PgPool, range: &Range) -> ApiResult<(Value, Table)> {
    let currency = currency(pool).await?;
    let rows: Vec<SupplierRow> = sqlx::query_as(
        r#"
        SELECT s.name AS supplier,
               COUNT(po.id) AS orders_count,
               SUM(po.total) AS total
        FROM purchase_orders po
        JOIN suppliers s ON s.id = po.supplier_id
        WHERE po.status = 'received'
          AND po.received_at >= $1 AND po.received_at < $2
        GROUP BY s.name
        ORDER BY total DESC
        "#,
    )
    .bind(range.start)
    .bind(range.end)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let grand_total: Decimal = rows.iter().map(|r| r.total).sum();
    let orders_count: i64 = rows.iter().map(|r| r.orders_count).sum();

    let payload = json!({
        "report": "purchases",
        "currency": currency,
        "from": range.from.to_string(),
        "to": range.to.to_string(),
        "totals": {
            "suppliers": rows.len(),
            "orders_count": orders_count,
            "total": f2(grand_total),
        },
        "rows": rows.iter().map(|r| json!({
            "supplier": r.supplier,
            "orders_count": r.orders_count,
            "total": f2(r.total),
        })).collect::<Vec<_>>(),
    });

    let table = Table {
        columns: vec!["Supplier", "Purchase orders", "Total"],
        rows: rows
            .iter()
            .map(|r| vec![r.supplier.clone(), r.orders_count.to_string(), f2(r.total)])
            .collect(),
    };
    Ok((payload, table))
}
