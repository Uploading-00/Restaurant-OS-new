//! Financial report: the X/Z totals over an arbitrary period (D-13).

use serde_json::{json, Value};
use sqlx::PgPool;

use crate::error::{ApiError, ApiResult};

use super::period::{compute_period_totals, currency, f2, Range};
use super::Table;

pub(super) async fn load_financial(pool: &PgPool, range: &Range) -> ApiResult<(Value, Table)> {
    let currency = currency(pool).await?;
    let mut conn = pool.acquire().await.map_err(ApiError::from)?;
    let totals = compute_period_totals(&mut conn, range, None).await?;

    let mut summary_rows: Vec<Vec<String>> = vec![
        vec!["Gross sales".into(), f2(totals.gross_sales)],
        vec!["Discounts".into(), f2(totals.discount_total)],
        vec!["Tax".into(), f2(totals.tax_total)],
        vec!["Net sales".into(), f2(totals.net_sales)],
        vec!["Refunds".into(), f2(totals.refunds_total)],
        vec!["Cash expected".into(), f2(totals.cash_expected)],
        vec!["Orders".into(), totals.orders_count.to_string()],
        vec!["Invoices".into(), totals.invoices_count.to_string()],
    ];
    for (method, value) in &totals.by_method {
        summary_rows.push(vec![
            format!("{method} payments"),
            value.as_str().unwrap_or("").to_string(),
        ]);
    }

    let payload = json!({
        "report": "financial",
        "currency": currency,
        "from": range.from.to_string(),
        "to": range.to.to_string(),
        "gross_sales": f2(totals.gross_sales),
        "discount_total": f2(totals.discount_total),
        "tax_total": f2(totals.tax_total),
        "net_sales": f2(totals.net_sales),
        "refunds_total": f2(totals.refunds_total),
        "cash_expected": f2(totals.cash_expected),
        "orders_count": totals.orders_count,
        "invoices_count": totals.invoices_count,
        "payments_by_method": totals.by_method,
    });

    let table = Table {
        columns: vec!["Item", "Amount"],
        rows: summary_rows,
    };
    Ok((payload, table))
}

// ---------------------------------------------------------------------------
// Handlers — read endpoints
// ---------------------------------------------------------------------------
