//! Sales report: revenue grouped by day or month, plus its export table.

use rust_decimal::Decimal;
use sqlx::PgPool;

use crate::error::{ApiError, ApiResult};
use crate::reports::wire::{ReportGrouping, SalesChannelRow, SalesReport, SalesReportRow};

use super::period::{compute_period_totals, currency, f2, Range};
use super::Table;

#[derive(sqlx::FromRow)]
struct SalesRow {
    period: String,
    gross: Decimal,
    discount: Decimal,
    tax: Decimal,
    net: Decimal,
    orders: i64,
}

pub(super) async fn load_sales(
    pool: &PgPool,
    range: &Range,
    grouping: ReportGrouping,
    source: Option<&str>,
) -> ApiResult<(SalesReport, Table)> {
    let currency = currency(pool).await?;
    let mut conn = pool.acquire().await.map_err(ApiError::from)?;
    let totals = compute_period_totals(&mut conn, range, source).await?;

    // Channel view (Product Scope v1.1): per-source breakdown + filter.
    let by_channel: Vec<(String, rust_decimal::Decimal, i64)> = sqlx::query_as(
        r#"
        SELECT o.order_source, SUM(o.total), COUNT(DISTINCT o.id)
        FROM orders o
        JOIN payments p ON p.order_id = o.id
        WHERE p.status = 'completed' AND p.received_at >= $1 AND p.received_at < $2
        GROUP BY o.order_source
        ORDER BY o.order_source
        "#,
    )
    .bind(range.start)
    .bind(range.end)
    .fetch_all(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    let by_month = grouping == ReportGrouping::Month;
    let format = if by_month { "YYYY-MM" } else { "YYYY-MM-DD" };
    let timezone: String = sqlx::query_scalar("SELECT timezone FROM restaurant_settings LIMIT 1")
        .fetch_optional(&mut *conn)
        .await
        .map_err(ApiError::from)?
        .unwrap_or_else(|| "UTC".to_string());
    // Group by the restaurant's local calendar day through the TZDB: a fixed
    // offset would misfile transactions on the far side of a DST change.
    let zone = crate::time::parse_or_utc(&timezone).name();

    let rows: Vec<SalesRow> = sqlx::query_as(
        r#"
        SELECT to_char(
                   (p.received_at AT TIME ZONE $3),
                   $4
               )                      AS period,
               SUM(o.total)           AS gross,
               SUM(o.discount_total)  AS discount,
               SUM(o.tax_total)       AS tax,
               SUM(o.total - o.discount_total) AS net,
               COUNT(DISTINCT o.id)   AS orders
        FROM payments p
        JOIN orders o ON o.id = p.order_id
        WHERE p.status = 'completed' AND p.received_at >= $1 AND p.received_at < $2
          AND ($5::TEXT IS NULL OR o.order_source = $5)
        GROUP BY period
        ORDER BY period
        "#,
    )
    .bind(range.start)
    .bind(range.end)
    .bind(zone)
    .bind(format)
    .bind(source)
    .fetch_all(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    let payload = SalesReport {
        report: "sales".to_string(),
        currency,
        from: range.from.to_string(),
        to: range.to.to_string(),
        group_by: grouping,
        source: source.map(str::to_string),
        totals: totals.into_wire(),
        by_channel: by_channel
            .iter()
            .map(|(src, total, orders)| SalesChannelRow {
                channel: src.clone(),
                total: f2(*total),
                orders_count: *orders,
            })
            .collect(),
        rows: rows
            .iter()
            .map(|r| SalesReportRow {
                period: r.period.clone(),
                gross_sales: f2(r.gross),
                discount_total: f2(r.discount),
                tax_total: f2(r.tax),
                net_sales: f2(r.net),
                orders_count: r.orders,
            })
            .collect(),
    };

    let table = Table {
        columns: vec!["Period", "Orders", "Gross", "Discounts", "Tax", "Net"],
        rows: rows
            .iter()
            .map(|r| {
                vec![
                    r.period.clone(),
                    r.orders.to_string(),
                    f2(r.gross),
                    f2(r.discount),
                    f2(r.tax),
                    f2(r.net),
                ]
            })
            .collect(),
    };
    Ok((payload, table))
}
