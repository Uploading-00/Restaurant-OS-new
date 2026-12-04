//! Reports center (Phase 8): period reports + CSV/XLSX export.
//!
//! Reports are aggregation-only and server-computed from authoritative
//! tables (financial-integrity skill). The period filters (`from`/`to`,
//! inclusive local dates) resolve against `restaurant_settings.timezone`
//! exactly like the X/Z close (D-13), so the financial report matches the
//! X/Z aggregation over the same period.
//!
//! Exports are generated server-side:
//! - CSV: UTF-8 **with BOM** + CRLF (Arabic opens correctly in Excel).
//! - XLSX: real Excel workbook (rust_xlsxwriter), header row bold.
//!
//! Access: `reports.view` to read, `reports.export` to download.

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use rust_xlsxwriter::{Format, Workbook};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sqlx::PgPool;

use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

// ---------------------------------------------------------------------------
// Shared period / money helpers
// ---------------------------------------------------------------------------

fn f2(d: Decimal) -> String {
    format!("{:.2}", d)
}

fn parse_date(value: &str) -> ApiResult<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| ApiError::Validation("dates must use YYYY-MM-DD".into()))
}

struct Range {
    from: NaiveDate,
    to: NaiveDate,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

/// Resolve `from`/`to` (inclusive local dates) into a UTC half-open window.
async fn resolve_range(pool: &PgPool, from: Option<&str>, to: Option<&str>) -> ApiResult<Range> {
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

async fn currency(pool: &PgPool) -> ApiResult<String> {
    Ok(
        sqlx::query_scalar("SELECT base_currency_code FROM restaurant_settings LIMIT 1")
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?
            .unwrap_or_else(|| "MAD".to_string()),
    )
}

#[derive(Debug, Default)]
struct PeriodTotals {
    gross_sales: Decimal,
    discount_total: Decimal,
    tax_total: Decimal,
    net_sales: Decimal,
    refunds_total: Decimal,
    cash_expected: Decimal,
    orders_count: i64,
    invoices_count: i64,
    by_method: Map<String, Value>,
}

impl PeriodTotals {
    fn to_json(&self) -> Value {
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

/// Same sources/semantics as the X report (D-13): completed payments in the
/// window, refunds by `voided_at`, drawer cash net of refunds.
async fn compute_period_totals(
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

    let by_method: Map<String, Value> = methods
        .into_iter()
        .map(|m| (m.method, json!(f2(m.total))))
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

/// A flat table used by both export formats.
struct Table {
    columns: Vec<&'static str>,
    rows: Vec<Vec<String>>,
}

// ---------------------------------------------------------------------------
// Loaders — each returns (JSON payload, export table)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ReportQuery {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    group_by: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    limit: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct SalesRow {
    period: String,
    gross: Decimal,
    discount: Decimal,
    tax: Decimal,
    net: Decimal,
    orders: i64,
}

async fn load_sales(
    pool: &PgPool,
    range: &Range,
    group_by: &str,
    source: Option<&str>,
) -> ApiResult<(Value, Table)> {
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

    let by_month = group_by == "month";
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

    let payload = json!({
        "report": "sales",
        "currency": currency,
        "from": range.from.to_string(),
        "to": range.to.to_string(),
        "group_by": if by_month { "month" } else { "day" },
        "source": source,
        "totals": totals.to_json(),
        "by_channel": by_channel.iter().map(|(src, total, orders)| json!({
            "channel": src,
            "total": f2(*total),
            "orders_count": orders,
        })).collect::<Vec<_>>(),
        "rows": rows.iter().map(|r| json!({
            "period": r.period,
            "gross_sales": f2(r.gross),
            "discount_total": f2(r.discount),
            "tax_total": f2(r.tax),
            "net_sales": f2(r.net),
            "orders_count": r.orders,
        })).collect::<Vec<_>>(),
    });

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

#[derive(sqlx::FromRow)]
struct ProductRow {
    name: String,
    quantity: i64,
    revenue: Decimal,
    orders: i64,
}

async fn load_products(pool: &PgPool, range: &Range, limit: i64) -> ApiResult<(Value, Table)> {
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

#[derive(sqlx::FromRow)]
struct HourRow {
    hour: i32,
    gross: Decimal,
    orders: i64,
}

async fn load_hours(pool: &PgPool, range: &Range) -> ApiResult<(Value, Table)> {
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

    let payload = json!({
        "report": "hours",
        "currency": currency,
        "from": range.from.to_string(),
        "to": range.to.to_string(),
        "rows": rows.iter().map(|r| json!({
            "hour": r.hour,
            "label": format!("{:02}:00", r.hour),
            "gross_sales": f2(r.gross),
            "orders_count": r.orders,
        })).collect::<Vec<_>>(),
    });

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

#[derive(sqlx::FromRow)]
struct InventoryRow {
    sku: String,
    name: String,
    unit: String,
    current_qty: Decimal,
    reorder_level: Decimal,
    cost_per_unit: Decimal,
    stock_value: Decimal,
    low: bool,
}

async fn load_inventory(pool: &PgPool) -> ApiResult<(Value, Table)> {
    let currency = currency(pool).await?;
    let rows: Vec<InventoryRow> = sqlx::query_as(
        r#"
        SELECT sku, name, unit, current_qty, reorder_level, cost_per_unit,
               ROUND(current_qty * cost_per_unit, 2) AS stock_value,
               (current_qty <= reorder_level)        AS low
        FROM inventory_items
        WHERE is_active = TRUE
        ORDER BY name
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let stock_value: Decimal = rows.iter().map(|r| r.stock_value).sum();
    let low_count = rows.iter().filter(|r| r.low).count();

    let payload = json!({
        "report": "inventory",
        "currency": currency,
        "items_count": rows.len(),
        "low_count": low_count,
        "stock_value": f2(stock_value),
        "rows": rows.iter().map(|r| json!({
            "sku": r.sku,
            "name": r.name,
            "unit": r.unit,
            "current_qty": r.current_qty.to_string(),
            "reorder_level": r.reorder_level.to_string(),
            "cost_per_unit": r.cost_per_unit.to_string(),
            "stock_value": f2(r.stock_value),
            "low": r.low,
        })).collect::<Vec<_>>(),
    });

    let table = Table {
        columns: vec![
            "SKU",
            "Item",
            "Unit",
            "On hand",
            "Reorder level",
            "Unit cost",
            "Stock value",
            "Low",
        ],
        rows: rows
            .iter()
            .map(|r| {
                vec![
                    r.sku.clone(),
                    r.name.clone(),
                    r.unit.clone(),
                    r.current_qty.to_string(),
                    r.reorder_level.to_string(),
                    r.cost_per_unit.to_string(),
                    f2(r.stock_value),
                    if r.low { "yes" } else { "no" }.to_string(),
                ]
            })
            .collect(),
    };
    Ok((payload, table))
}

#[derive(sqlx::FromRow)]
struct SupplierRow {
    supplier: String,
    orders_count: i64,
    total: Decimal,
}

async fn load_purchases(pool: &PgPool, range: &Range) -> ApiResult<(Value, Table)> {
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

async fn load_financial(pool: &PgPool, range: &Range) -> ApiResult<(Value, Table)> {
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

async fn sales(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ReportQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("reports.view")?;
    let range = resolve_range(&state.pool, q.from.as_deref(), q.to.as_deref()).await?;
    let group_by = q.group_by.as_deref().unwrap_or("day");
    if group_by != "day" && group_by != "month" {
        return Err(ApiError::Validation("group_by must be day or month".into()));
    }
    let source = crate::orders::service::validated_source(q.source.as_deref())?;
    let (payload, _) = load_sales(&state.pool, &range, group_by, source.as_deref()).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn products(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ReportQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("reports.view")?;
    let range = resolve_range(&state.pool, q.from.as_deref(), q.to.as_deref()).await?;
    let (payload, _) = load_products(&state.pool, &range, q.limit.unwrap_or(100)).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn hours(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ReportQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("reports.view")?;
    let range = resolve_range(&state.pool, q.from.as_deref(), q.to.as_deref()).await?;
    let (payload, _) = load_hours(&state.pool, &range).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn inventory(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("reports.view")?;
    let (payload, _) = load_inventory(&state.pool).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn purchases(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ReportQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("reports.view")?;
    let range = resolve_range(&state.pool, q.from.as_deref(), q.to.as_deref()).await?;
    let (payload, _) = load_purchases(&state.pool, &range).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn financial(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ReportQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("reports.view")?;
    let range = resolve_range(&state.pool, q.from.as_deref(), q.to.as_deref()).await?;
    let (payload, _) = load_financial(&state.pool, &range).await?;
    Ok(ok(&request_id.to_string(), payload))
}

// ---------------------------------------------------------------------------
// Export (CSV / XLSX)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ExportQuery {
    report: String,
    format: String,
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    group_by: Option<String>,
    #[serde(default)]
    limit: Option<i64>,
}

fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// UTF-8 **BOM** + CRLF: Excel opens Arabic CSV correctly.
fn csv_bytes(table: &Table) -> Vec<u8> {
    let mut out = String::from("\u{feff}");
    out.push_str(
        &table
            .columns
            .iter()
            .map(|c| csv_field(c))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push_str("\r\n");
    for row in &table.rows {
        out.push_str(
            &row.iter()
                .map(|c| csv_field(c))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push_str("\r\n");
    }
    out.into_bytes()
}

fn xlsx_bytes(table: &Table, title: &str) -> ApiResult<Vec<u8>> {
    let mut workbook = Workbook::new();
    let bold = Format::new().set_bold();
    let sheet = workbook.add_worksheet();
    sheet
        .set_name(title)
        .map_err(|e| ApiError::internal(e.to_string()))?;

    for (col, name) in table.columns.iter().enumerate() {
        let col = col as u16;
        sheet
            .write_string_with_format(0, col, *name, &bold)
            .map_err(|e| ApiError::internal(e.to_string()))?;
        sheet
            .set_column_width(col, 18)
            .map_err(|e| ApiError::internal(e.to_string()))?;
    }
    for (r, row) in table.rows.iter().enumerate() {
        for (c, value) in row.iter().enumerate() {
            sheet
                .write_string((r + 1) as u32, c as u16, value.as_str())
                .map_err(|e| ApiError::internal(e.to_string()))?;
        }
    }

    workbook
        .save_to_buffer()
        .map_err(|e| ApiError::internal(e.to_string()))
}

async fn export(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ExportQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("reports.export")?;
    let _ = request_id;

    let format = q.format.to_ascii_lowercase();
    if format != "csv" && format != "xlsx" {
        return Err(ApiError::Validation("format must be csv or xlsx".into()));
    }

    // Resolve a range once; inventory ignores it (snapshot report).
    let range = resolve_range(&state.pool, q.from.as_deref(), q.to.as_deref()).await?;

    let (table, title) = match q.report.as_str() {
        "sales" => {
            let group_by = q.group_by.as_deref().unwrap_or("day");
            if group_by != "day" && group_by != "month" {
                return Err(ApiError::Validation("group_by must be day or month".into()));
            }
            (
                load_sales(&state.pool, &range, group_by, None).await?.1,
                "Sales",
            )
        }
        "products" => (
            load_products(&state.pool, &range, q.limit.unwrap_or(100))
                .await?
                .1,
            "Products",
        ),
        "hours" => (load_hours(&state.pool, &range).await?.1, "Hours"),
        "inventory" => (load_inventory(&state.pool).await?.1, "Inventory"),
        "purchases" => (load_purchases(&state.pool, &range).await?.1, "Purchases"),
        "financial" => (load_financial(&state.pool, &range).await?.1, "Financial"),
        other => {
            return Err(ApiError::Validation(format!(
                "unknown report {other:?} (sales|products|hours|inventory|purchases|financial)"
            )))
        }
    };

    let base = format!("ros-{}-{}-{}", q.report, range.from, range.to);
    let (bytes, content_type, filename) = if format == "csv" {
        (
            csv_bytes(&table),
            "text/csv; charset=utf-8",
            format!("{base}.csv"),
        )
    } else {
        (
            xlsx_bytes(&table, title)?,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            format!("{base}.xlsx"),
        )
    };

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        bytes,
    )
        .into_response())
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/reports/sales", get(sales))
        .route("/reports/products", get(products))
        .route("/reports/hours", get(hours))
        .route("/reports/inventory", get(inventory))
        .route("/reports/purchases", get(purchases))
        .route("/reports/financial", get(financial))
        .route("/reports/export", get(export))
}
