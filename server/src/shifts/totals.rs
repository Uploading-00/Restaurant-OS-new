//! Shift aggregation: sales, refunds and the drawer's expected cash. Split out
//! of `shifts`.

use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

pub(super) fn f2(d: Decimal) -> String {
    format!("{:.2}", d)
}

pub(super) fn opt_f2(d: Option<Decimal>) -> Value {
    match d {
        Some(v) => json!(f2(v)),
        None => Value::Null,
    }
}

#[derive(Debug, Default)]
pub(super) struct ShiftTotals {
    gross_sales: Decimal,
    discount_total: Decimal,
    tax_total: Decimal,
    net_sales: Decimal,
    refunds_total: Decimal,
    pub(super) cash_expected: Decimal,
    orders_count: i64,
    invoices_count: i64,
    by_method: Map<String, Value>,
}

impl ShiftTotals {
    pub(super) fn to_json(&self) -> Value {
        json!({
            "gross_sales": f2(self.gross_sales),
            "discount_total": f2(self.discount_total),
            "tax_total": f2(self.tax_total),
            "net_sales": f2(self.net_sales),
            "refunds_total": f2(self.refunds_total),
            "cash_expected": f2(self.cash_expected),
            "orders_count": self.orders_count,
            "invoices_count": self.invoices_count,
            "payments_by_method": self.by_method,
        })
    }
}

/// Aggregate the shift's sales/refunds. Sales are attributed by `shift_id`
/// (the drawer session that received the money); refunds are counted by
/// `voided_at` inside the shift's open window, because a refund is a cash
/// event of the shift in which it was issued.
pub(super) async fn compute_totals(
    conn: &mut sqlx::PgConnection,
    shift_id: Uuid,
    opening_float: Decimal,
    opened_at: chrono::DateTime<chrono::Utc>,
    closed_at: Option<chrono::DateTime<chrono::Utc>>,
) -> ApiResult<ShiftTotals> {
    #[derive(sqlx::FromRow)]
    struct Agg {
        gross: Option<Decimal>,
        discount: Option<Decimal>,
        tax: Option<Decimal>,
        net: Option<Decimal>,
        orders_count: Option<i64>,
        invoices_count: Option<i64>,
    }

    // One row per order regardless of how many payments settled it; net sales
    // is revenue excluding tax, matching finreports/Z (F-02, F-03b).
    let agg: Agg = sqlx::query_as(
        r#"
        WITH paid AS (
            SELECT p.order_id
            FROM payments p
            WHERE p.status = 'completed' AND p.shift_id = $1
            GROUP BY p.order_id
        )
        SELECT
            SUM(o.total)                    AS gross,
            SUM(o.discount_total)           AS discount,
            SUM(o.tax_total)                AS tax,
            SUM(o.total - o.tax_total)      AS net,
            COUNT(*)                        AS orders_count,
            COUNT(DISTINCT i.id)            AS invoices_count
        FROM paid
        JOIN orders o ON o.id = paid.order_id
        LEFT JOIN invoices i ON i.order_id = o.id AND i.status = 'issued'
        "#,
    )
    .bind(shift_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    #[derive(sqlx::FromRow)]
    struct ByMethod {
        method: String,
        total: Decimal,
    }
    let methods: Vec<ByMethod> = sqlx::query_as(
        r#"
        SELECT pm.code AS method, SUM(p.amount) AS total
        FROM payments p
        JOIN payment_methods pm ON pm.id = p.payment_method_id
        WHERE p.status = 'completed' AND p.shift_id = $1
        GROUP BY pm.code ORDER BY pm.code
        "#,
    )
    .bind(shift_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    // Refunds issued inside the shift's open window (all methods).
    let refunds: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(amount), 0)
        FROM payments
        WHERE status = 'void'
          AND voided_at >= $1
          AND voided_at <= COALESCE($2, now())
        "#,
    )
    .bind(opened_at)
    .bind(closed_at)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    // Cash received under the shift (including payments later voided — the
    // money did hit the drawer) minus cash refunds issued while it was open.
    let cash_received: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(p.amount), 0)
        FROM payments p
        JOIN payment_methods pm ON pm.id = p.payment_method_id
        WHERE pm.code = 'cash' AND p.shift_id = $1
        "#,
    )
    .bind(shift_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    let cash_refunded: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(p.amount), 0)
        FROM payments p
        JOIN payment_methods pm ON pm.id = p.payment_method_id
        WHERE pm.code = 'cash'
          AND p.status = 'void'
          AND p.voided_at >= $1
          AND p.voided_at <= COALESCE($2, now())
        "#,
    )
    .bind(opened_at)
    .bind(closed_at)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    let by_method: Map<String, Value> = methods
        .into_iter()
        .map(|m| (m.method, json!(f2(m.total))))
        .collect();

    Ok(ShiftTotals {
        gross_sales: agg.gross.unwrap_or(Decimal::ZERO),
        discount_total: agg.discount.unwrap_or(Decimal::ZERO),
        tax_total: agg.tax.unwrap_or(Decimal::ZERO),
        net_sales: agg.net.unwrap_or(Decimal::ZERO),
        refunds_total: refunds,
        cash_expected: opening_float + cash_received - cash_refunded,
        orders_count: agg.orders_count.unwrap_or(0),
        invoices_count: agg.invoices_count.unwrap_or(0),
        by_method,
    })
}
