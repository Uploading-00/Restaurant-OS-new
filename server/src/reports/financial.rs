//! Financial close — X / Z reports (Phase 6).
//!
//! X = live aggregation over the OPEN window (since the last Z close, or
//! the first payment ever when no Z exists). Z = the same aggregation
//! persisted transactionally with a sequential number, closing the window
//! (D-13). Refunds are voided payments: excluded from sales, summed into
//! `refunds_total` by voided_at. Aggregation is always server-computed.

use std::collections::BTreeMap;

use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

use super::wire::{FinWindowReport, ZReport};

/// Aggregated window totals.
#[derive(Debug, Default)]
struct Totals {
    gross_sales: Decimal,
    discount_total: Decimal,
    tax_total: Decimal,
    net_sales: Decimal,
    refunds_total: Decimal,
    cash_expected: Decimal,
    orders_count: i64,
    invoices_count: i64,
    invoice_from: Option<i64>,
    invoice_to: Option<i64>,
    by_method: BTreeMap<String, String>,
}

/// Money display: exactly 2 decimals regardless of the aggregate's scale.
fn f2(d: Decimal) -> String {
    format!("{:.2}", d)
}

async fn compute_window(
    pool: &sqlx::PgPool,
    since: chrono::DateTime<chrono::Utc>,
) -> ApiResult<Totals> {
    // Sales come from non-void payments on non-cancelled invoices; the
    // payment's order carries the authoritative totals (spec: totals are
    // never recomputed from the client).
    #[derive(sqlx::FromRow)]
    struct Agg {
        gross: Option<Decimal>,
        discount: Option<Decimal>,
        tax: Option<Decimal>,
        net: Option<Decimal>,
        orders_count: Option<i64>,
        invoices_count: Option<i64>,
        invoice_from: Option<i64>,
        invoice_to: Option<i64>,
    }
    // Aggregate ORDERS once each: joining payments directly multiplied every
    // total by the number of instalments (F-02). `paid` collapses payments to
    // one row per order first; `net_sales = gross - tax` is the single revenue
    // definition shared with the ledger and the shift report (F-03b).
    let agg: Agg = sqlx::query_as(
        r#"
        WITH paid AS (
            SELECT p.order_id
            FROM payments p
            WHERE p.status = 'completed' AND p.received_at >= $1
            GROUP BY p.order_id
        )
        SELECT
            SUM(o.total)                            AS gross,
            SUM(o.discount_total)                   AS discount,
            SUM(o.tax_total)                        AS tax,
            SUM(o.total - o.tax_total)              AS net,
            COUNT(*)                                AS orders_count,
            COUNT(DISTINCT i.id)                    AS invoices_count,
            MIN((substring(i.invoice_number from '([0-9]+)$'))::bigint) AS invoice_from,
            MAX((substring(i.invoice_number from '([0-9]+)$'))::bigint) AS invoice_to
        FROM paid
        JOIN orders o   ON o.id = paid.order_id
        LEFT JOIN invoices i ON i.order_id = o.id AND i.status = 'issued'
        "#,
    )
    .bind(since)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;

    // Payments by method (non-void only).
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
        WHERE p.status = 'completed' AND p.received_at >= $1
        GROUP BY pm.code ORDER BY pm.code
        "#,
    )
    .bind(since)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    // Refunds: payments voided inside the window (invoice cancellation flow).
    let refunds: Option<Decimal> = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(amount), 0)
        FROM payments
        WHERE status = 'void' AND voided_at >= $1
        "#,
    )
    .bind(since)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;

    // Expected cash drawer: every cash payment RECEIVED in the window
    // (including ones voided later — the money did hit the drawer) minus
    // cash refunds issued in the window.
    let cash_received: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(p.amount), 0)
        FROM payments p
        JOIN payment_methods pm ON pm.id = p.payment_method_id
        WHERE pm.code = 'cash' AND p.received_at >= $1
        "#,
    )
    .bind(since)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;

    let cash_refunded: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(p.amount), 0)
        FROM payments p
        JOIN payment_methods pm ON pm.id = p.payment_method_id
        WHERE pm.code = 'cash' AND p.status = 'void' AND p.voided_at >= $1
        "#,
    )
    .bind(since)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;

    let cash_expected = cash_received - cash_refunded;

    let by_method: BTreeMap<String, String> = methods
        .into_iter()
        .map(|m| (m.method, f2(m.total)))
        .collect();

    Ok(Totals {
        gross_sales: agg.gross.unwrap_or(Decimal::ZERO),
        discount_total: agg.discount.unwrap_or(Decimal::ZERO),
        tax_total: agg.tax.unwrap_or(Decimal::ZERO),
        net_sales: agg.net.unwrap_or(Decimal::ZERO),
        refunds_total: refunds.unwrap_or(Decimal::ZERO),
        cash_expected,
        orders_count: agg.orders_count.unwrap_or(0),
        invoices_count: agg.invoices_count.unwrap_or(0),
        invoice_from: agg.invoice_from,
        invoice_to: agg.invoice_to,
        by_method,
    })
}

/// The open window start: last Z's closed_at, or the epoch when none.
async fn window_start(pool: &sqlx::PgPool) -> ApiResult<chrono::DateTime<chrono::Utc>> {
    let last_closed: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT window_closed_at FROM z_reports ORDER BY z_number DESC LIMIT 1")
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
    Ok(last_closed.unwrap_or(chrono::DateTime::<chrono::Utc>::UNIX_EPOCH))
}

fn window_report(
    t: &Totals,
    currency: &str,
    started_at: chrono::DateTime<chrono::Utc>,
    z_number: Option<i64>,
) -> FinWindowReport {
    FinWindowReport {
        z_number,
        currency: currency.to_string(),
        window_started_at: started_at.to_rfc3339(),
        gross_sales: f2(t.gross_sales),
        discount_total: f2(t.discount_total),
        tax_total: f2(t.tax_total),
        net_sales: f2(t.net_sales),
        refunds_total: f2(t.refunds_total),
        cash_expected: f2(t.cash_expected),
        orders_count: t.orders_count,
        invoices_count: t.invoices_count,
        invoice_from: t.invoice_from,
        invoice_to: t.invoice_to,
        payments_by_method: t.by_method.clone(),
    }
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// X report: live totals of the open window (never resets anything).
async fn x_report(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("reports.view")?;
    let since = window_start(&state.pool).await?;
    let currency: String =
        sqlx::query_scalar("SELECT base_currency_code FROM restaurant_settings LIMIT 1")
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let totals = compute_window(&state.pool, since).await?;
    Ok(ok(
        &request_id.to_string(),
        window_report(&totals, &currency, since, None),
    ))
}

#[derive(Deserialize)]
struct ZBody {
    #[serde(default)]
    print: Option<bool>,
}

/// Z report: persist the snapshot with the next sequential number and close
/// the window. Subsequent payments belong to the NEXT business day window.
async fn generate_z(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<ZBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("reports.manage")?;

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let since: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT COALESCE(MAX(window_closed_at), TIMESTAMPTZ 'epoch') FROM z_reports",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    let currency: String =
        sqlx::query_scalar("SELECT base_currency_code FROM restaurant_settings LIMIT 1")
            .fetch_one(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    let timezone: String = sqlx::query_scalar("SELECT timezone FROM restaurant_settings LIMIT 1")
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    let totals = compute_window(&state.pool, since).await?;
    let now = chrono::Utc::now();
    let closed_at = now;

    // Business date = settings.timezone local date at close time, resolved
    // through the TZDB so a DST shift is honoured (ROS-LOC-002).
    let business_date: chrono::NaiveDate =
        crate::time::local_date(now, crate::time::parse_or_utc(&timezone));

    let z_number: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO z_reports (
            business_date, window_started_at, window_closed_at, currency,
            gross_sales, discount_total, tax_total, net_sales, refunds_total,
            cash_expected, orders_count, invoices_count, invoice_from, invoice_to,
            payments_by_method, generated_by
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
        RETURNING z_number
        "#,
    )
    .bind(business_date)
    .bind(since)
    .bind(closed_at)
    .bind(&currency)
    .bind(totals.gross_sales)
    .bind(totals.discount_total)
    .bind(totals.tax_total)
    .bind(totals.net_sales)
    .bind(totals.refunds_total)
    .bind(totals.cash_expected)
    .bind(totals.orders_count)
    .bind(totals.invoices_count)
    .bind(totals.invoice_from)
    .bind(totals.invoice_to)
    .bind(serde_json::to_value(&totals.by_method).unwrap_or(json!({})))
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &AuditActor {
            user_id: Some(auth.user_id),
            username: Some(auth.username.clone()),
            ip: None,
        },
        "reports.z_generated",
        "z_report",
        None,
        json!({ "z_number": z_number, "net_sales": totals.net_sales.to_string() }),
    )
    .await?;

    state.hub.publish(crate::events::Event::new(
        "reports.z_generated",
        request_id,
        json!({ "z_number": z_number }),
    ));

    // Optional ESC/POS sheet via the Phase 4 print spool.
    if body.print.unwrap_or(false) {
        let sheet =
            crate::printing::escpos::build_report_sheet(&crate::printing::escpos::ReportData {
                title: format!("Z REPORT #{z_number}"),
                restaurant_name: "Restaurant OS".into(),
                generated_at: now,
                rows: vec![
                    ("Gross".into(), totals.gross_sales.to_string()),
                    ("Discounts".into(), totals.discount_total.to_string()),
                    ("Tax".into(), totals.tax_total.to_string()),
                    ("NET SALES".into(), totals.net_sales.to_string()),
                    ("Refunds".into(), totals.refunds_total.to_string()),
                    ("Cash expected".into(), totals.cash_expected.to_string()),
                ],
                footer: "END OF Z".into(),
            });
        let _ = crate::printing::enqueue(
            &state,
            "z_report",
            None,
            None,
            None,
            sheet,
            "spool",
            Some(&format!("z_report:{z_number}")),
        )
        .await;
    }

    Ok(crate::response::created(
        &request_id.to_string(),
        window_report(&totals, &currency, since, Some(z_number)),
    ))
}

#[derive(Deserialize)]
struct ZListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
}

async fn list_z(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ZListQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("reports.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(25).clamp(1, 100);

    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM z_reports")
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::from)?;

    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        z_number: i64,
        business_date: chrono::NaiveDate,
        window_started_at: chrono::DateTime<chrono::Utc>,
        window_closed_at: chrono::DateTime<chrono::Utc>,
        currency: String,
        gross_sales: Decimal,
        discount_total: Decimal,
        tax_total: Decimal,
        net_sales: Decimal,
        refunds_total: Decimal,
        cash_expected: Decimal,
        orders_count: i32,
        invoices_count: i32,
        invoice_from: Option<i64>,
        invoice_to: Option<i64>,
        payments_by_method: Value,
        generated_by_name: String,
    }
    let rows: Vec<Row> = sqlx::query_as(
        r#"
        SELECT z.id, z.z_number, z.business_date, z.window_started_at, z.window_closed_at,
               z.currency, z.gross_sales, z.discount_total, z.tax_total, z.net_sales,
               z.refunds_total, z.cash_expected, z.orders_count, z.invoices_count,
               z.invoice_from, z.invoice_to,
               z.payments_by_method, u.username AS generated_by_name
        FROM z_reports z JOIN users u ON u.id = z.generated_by
        ORDER BY z.z_number DESC LIMIT $1 OFFSET $2
        "#,
    )
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let items: Vec<ZReport> = rows
        .into_iter()
        .map(|r| ZReport {
            id: r.id,
            z_number: r.z_number,
            business_date: r.business_date.to_string(),
            window_started_at: r.window_started_at.to_rfc3339(),
            window_closed_at: r.window_closed_at,
            currency: r.currency,
            gross_sales: r.gross_sales.to_string(),
            discount_total: r.discount_total.to_string(),
            tax_total: r.tax_total.to_string(),
            net_sales: r.net_sales.to_string(),
            refunds_total: r.refunds_total.to_string(),
            cash_expected: r.cash_expected.to_string(),
            orders_count: i64::from(r.orders_count),
            invoices_count: i64::from(r.invoices_count),
            invoice_from: r.invoice_from,
            invoice_to: r.invoice_to,
            payments_by_method: serde_json::from_value(r.payments_by_method).unwrap_or_default(),
            generated_by_name: r.generated_by_name,
        })
        .collect();

    Ok(ok(
        &request_id.to_string(),
        crate::response::Paged {
            items,
            page,
            page_size,
            total,
        },
    ))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/reports/x", get(x_report))
        .route("/reports/z", post(generate_z).get(list_z))
}
