//! Hours report: revenue distribution across the hours of the day.

use rust_decimal::Decimal;
use sqlx::PgPool;

use crate::error::{ApiError, ApiResult};
use crate::reports::wire::{HoursReport, HoursReportRow};

use super::period::{currency, f2, Range};
use super::Table;

#[derive(sqlx::FromRow)]
struct HourRow {
    hour: i32,
    gross: Decimal,
    orders: i64,
}

pub(super) async fn load_hours(pool: &PgPool, range: &Range) -> ApiResult<(HoursReport, Table)> {
    let currency = currency(pool).await?;
    let timezone: String = sqlx::query_scalar("SELECT timezone FROM restaurant_settings LIMIT 1")
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?
        .unwrap_or_else(|| "UTC".to_string());
    let zone = crate::time::parse_or_utc(&timezone).name();

    let rows: Vec<HourRow> = sqlx::query_as(
        r#"
        SELECT EXTRACT(HOUR FROM (p.received_at AT TIME ZONE $3))::int AS hour,
               SUM(o.total)         AS gross,
               COUNT(DISTINCT o.id) AS orders
        FROM payments p
        JOIN orders o ON o.id = p.order_id
        WHERE p.status = 'completed' AND p.received_at >= $1 AND p.received_at < $2
        GROUP BY hour
        ORDER BY hour
        "#,
    )
    .bind(range.start)
    .bind(range.end)
    .bind(zone)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let payload = HoursReport {
        report: "hours".to_string(),
        currency,
        from: range.from.to_string(),
        to: range.to.to_string(),
        rows: rows
            .iter()
            .map(|r| HoursReportRow {
                hour: r.hour,
                label: format!("{:02}:00", r.hour),
                gross_sales: f2(r.gross),
                orders_count: r.orders,
            })
            .collect(),
    };

    let table = Table {
        columns: vec!["Hour", "Orders", "Gross"],
        rows: rows
            .iter()
            .map(|r| {
                vec![
                    format!("{:02}:00", r.hour),
                    r.orders.to_string(),
                    f2(r.gross),
                ]
            })
            .collect(),
    };
    Ok((payload, table))
}
