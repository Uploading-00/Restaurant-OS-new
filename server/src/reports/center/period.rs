//! Shared period and money helpers: inclusive local dates resolved against
//! `restaurant_settings.timezone` (D-13) and the totals every report reuses.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::PgPool;

use crate::error::{ApiError, ApiResult};
use crate::reports::wire::ReportPeriodTotals;

pub(super) fn f2(d: Decimal) -> String {
    format!("{:.2}", d)
}

fn parse_date(value: &str) -> ApiResult<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| ApiError::Validation("dates must use YYYY-MM-DD".into()))
}

pub(super) struct Range {
    pub(super) from: NaiveDate,
    pub(super) to: NaiveDate,
    pub(super) start: DateTime<Utc>,
    pub(super) end: DateTime<Utc>,
}

/// Resolve `from`/`to` (inclusive local dates) into a UTC half-open window.
pub(super) async fn resolve_range(
    pool: &PgPool,
    from: Option<&str>,
    to: Option<&str>,
) -> ApiResult<Range> {
    let timezone: String = sqlx::query_scalar("SELECT timezone FROM restaurant_settings LIMIT 1")
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?
        .unwrap_or_else(|| "UTC".to_string());
    let tz = crate::time::parse_or_utc(&timezone);

    let today = crate::time::local_date(Utc::now(), tz);
    let from_date = match from {
        Some(v) => parse_date(v)?,
        None => today.with_day(1).unwrap_or(today),
    };
    let to_date = match to {
        Some(v) => parse_date(v)?,
        None => today,
    };
    if from_date > to_date {
        return Err(ApiError::Validation("from must be on or before to".into()));
    }
    if to_date > from_date + Duration::days(366) {
        return Err(ApiError::Validation(
            "report range cannot exceed 366 days".into(),
        ));
    }

    Ok(Range {
        from: from_date,
        to: to_date,
        start: crate::time::day_start_utc(from_date, tz),
        end: crate::time::day_bounds_utc(to_date, tz).1,
    })
}

pub(super) async fn currency(pool: &PgPool) -> ApiResult<String> {
    Ok(
        sqlx::query_scalar("SELECT base_currency_code FROM restaurant_settings LIMIT 1")
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?
            .unwrap_or_else(|| "MAD".to_string()),
    )
}

#[derive(Debug, Default)]
pub(super) struct PeriodTotals {
    pub(super) gross_sales: Decimal,
    pub(super) discount_total: Decimal,
    pub(super) tax_total: Decimal,
    pub(super) net_sales: Decimal,
    pub(super) refunds_total: Decimal,
    pub(super) cash_expected: Decimal,
    pub(super) orders_count: i64,
    pub(super) invoices_count: i64,
    /// Sorted by payment-method code, exactly the `ORDER BY pm.code` of the
    /// aggregate query.
    pub(super) by_method: BTreeMap<String, String>,
}

impl PeriodTotals {
    pub(super) fn into_wire(self) -> ReportPeriodTotals {
        ReportPeriodTotals {
            gross_sales: f2(self.gross_sales),
            discount_total: f2(self.discount_total),
            tax_total: f2(self.tax_total),
            net_sales: f2(self.net_sales),
            refunds_total: f2(self.refunds_total),
            cash_expected: f2(self.cash_expected),
            orders_count: self.orders_count,
            invoices_count: self.invoices_count,
            payments_by_method: self.by_method,
        }
    }
}

/// Same sources/semantics as the X report (D-13): completed payments in the
/// window, refunds by `voided_at`, drawer cash net of refunds.
pub(super) async fn compute_period_totals(
    conn: &mut sqlx::PgConnection,
    range: &Range,
    source: Option<&str>,
) -> ApiResult<PeriodTotals> {
    #[derive(sqlx::FromRow)]
    struct Agg {
        gross: Option<Decimal>,
        discount: Option<Decimal>,
        tax: Option<Decimal>,
        net: Option<Decimal>,
        orders_count: Option<i64>,
        invoices_count: Option<i64>,
    }
    let agg: Agg = sqlx::query_as(
        r#"
        SELECT
            SUM(o.total)                    AS gross,
            SUM(o.discount_total)           AS discount,
            SUM(o.tax_total)                AS tax,
            SUM(o.total - o.discount_total) AS net,
            COUNT(DISTINCT o.id)            AS orders_count,
            COUNT(DISTINCT i.id)            AS invoices_count
        FROM payments p
        JOIN orders o ON o.id = p.order_id
        LEFT JOIN invoices i ON i.order_id = o.id AND i.status = 'issued'
        WHERE p.status = 'completed' AND p.received_at >= $1 AND p.received_at < $2
          AND ($3::TEXT IS NULL OR o.order_source = $3)
        "#,
    )
    .bind(range.start)
    .bind(range.end)
    .bind(source)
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
        WHERE p.status = 'completed' AND p.received_at >= $1 AND p.received_at < $2
        GROUP BY pm.code ORDER BY pm.code
        "#,
    )
    .bind(range.start)
    .bind(range.end)
    .fetch_all(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    let refunds: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(amount), 0) FROM payments
        WHERE status = 'void' AND voided_at >= $1 AND voided_at < $2
        "#,
    )
    .bind(range.start)
    .bind(range.end)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    let cash_received: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(p.amount), 0)
        FROM payments p
        JOIN payment_methods pm ON pm.id = p.payment_method_id
        WHERE pm.code = 'cash' AND p.received_at >= $1 AND p.received_at < $2
        "#,
    )
    .bind(range.start)
    .bind(range.end)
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
          AND p.voided_at < $2
        "#,
    )
    .bind(range.start)
    .bind(range.end)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    let by_method: BTreeMap<String, String> = methods
        .into_iter()
        .map(|m| (m.method, f2(m.total)))
        .collect();

    Ok(PeriodTotals {
        gross_sales: agg.gross.unwrap_or(Decimal::ZERO),
        discount_total: agg.discount.unwrap_or(Decimal::ZERO),
        tax_total: agg.tax.unwrap_or(Decimal::ZERO),
        net_sales: agg.net.unwrap_or(Decimal::ZERO),
        refunds_total: refunds,
        cash_expected: cash_received - cash_refunded,
        orders_count: agg.orders_count.unwrap_or(0),
        invoices_count: agg.invoices_count.unwrap_or(0),
        by_method,
    })
}
