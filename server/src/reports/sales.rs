//! Read-only reporting overview (analytics dashboard feed).
//!
//! One endpoint powers the admin Overview/Analytics views: KPIs with
//! month-over-month trends, a 6-month revenue series, order completion
//! rate, top selling items and sales by category. Aggregation only —
//! every number is computed by PostgreSQL from authoritative tables
//! (financial-integrity skill: no client-side accounting).

use axum::extract::State;
use axum::routing::get;
use axum::Router;
use rust_decimal::Decimal;
use sqlx::Row;

use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

use super::wire::{
    ReportsCategory, ReportsCompletion, ReportsKpis, ReportsMonthlyPoint, ReportsOverview,
    ReportsTopItem,
};

pub fn router() -> Router<AppState> {
    Router::new().route("/reports/overview", get(overview))
}

#[derive(sqlx::FromRow)]
struct MonthlyRow {
    month: String,
    revenue: Decimal,
    orders: i64,
}

#[derive(sqlx::FromRow)]
struct TopItemRow {
    name: String,
    quantity: i64,
    revenue: Decimal,
}

#[derive(sqlx::FromRow)]
struct CategoryRow {
    name: String,
    revenue: Decimal,
}

fn trend_pct(current: Decimal, previous: Decimal) -> Option<f64> {
    if previous.is_zero() {
        return None;
    }
    let pct = ((current - previous) / previous) * Decimal::from(100);
    Some(pct.round_dp(1).to_string().parse().unwrap_or(0.0))
}

async fn overview(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("reports.view")?;

    // Base currency (restaurant-level default; invoices carry their own).
    let currency: String =
        sqlx::query_scalar("SELECT base_currency_code FROM restaurant_settings LIMIT 1")
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::from)?
            .unwrap_or_else(|| "MAD".to_string());

    // Monthly revenue series, last 6 months including the current (partial) one.
    let monthly: Vec<MonthlyRow> = sqlx::query_as(
        r#"
        WITH months AS (
            SELECT generate_series(
                date_trunc('month', now()) - interval '5 months',
                date_trunc('month', now()),
                interval '1 month'
            ) AS m
        )
        SELECT
            to_char(m, 'YYYY-MM')                    AS month,
            COALESCE((SELECT SUM(i.total) FROM invoices i
                      WHERE i.status = 'issued'
                        AND i.issue_date >= m
                        AND i.issue_date < m + interval '1 month'), 0) AS revenue,
            COALESCE((SELECT COUNT(*) FROM orders o
                      WHERE o.created_at >= m
                        AND o.created_at < m + interval '1 month'
                        AND o.status <> 'cancelled'), 0)              AS orders
        FROM months
        ORDER BY m
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let (revenue_month, revenue_prev) = match monthly.len() {
        n if n >= 2 => (monthly[n - 1].revenue, monthly[n - 2].revenue),
        _ => (Decimal::ZERO, Decimal::ZERO),
    };
    let (orders_month, orders_prev) = match monthly.len() {
        n if n >= 2 => (monthly[n - 1].orders, monthly[n - 2].orders),
        _ => (0, 0),
    };

    // Completion rate for the current month.
    let completion = sqlx::query(
        r#"
        SELECT
            COUNT(*) FILTER (WHERE status = 'completed') AS completed,
            COUNT(*) FILTER (WHERE status <> 'cancelled') AS total
        FROM orders
        WHERE created_at >= date_trunc('month', now())
        "#,
    )
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let completed: i64 = completion.get("completed");
    let attempted: i64 = completion.get("total");
    let completion_pct = if attempted > 0 {
        Some(((completed as f64) / (attempted as f64) * 1000.0).round() / 10.0)
    } else {
        None
    };

    // Top selling items (30 days, voided lines excluded).
    let top_items: Vec<TopItemRow> = sqlx::query_as(
        r#"
        SELECT oi.product_name AS name,
               SUM(oi.quantity)::bigint   AS quantity,
               SUM(oi.line_total)         AS revenue
        FROM order_items oi
        JOIN orders o ON o.id = oi.order_id
        WHERE oi.status <> 'void'
          AND o.created_at >= now() - interval '30 days'
          AND o.status <> 'cancelled'
        GROUP BY oi.product_name
        ORDER BY quantity DESC
        LIMIT 5
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    // Sales by category (30 days).
    let by_category: Vec<CategoryRow> = sqlx::query_as(
        r#"
        SELECT COALESCE(c.name, '—') AS name,
               SUM(oi.line_total)    AS revenue
        FROM order_items oi
        JOIN orders o ON o.id = oi.order_id
        LEFT JOIN products p ON p.id = oi.product_id
        LEFT JOIN categories c ON c.id = p.category_id
        WHERE oi.status <> 'void'
          AND o.created_at >= now() - interval '30 days'
          AND o.status <> 'cancelled'
        GROUP BY c.name
        ORDER BY SUM(oi.line_total) DESC
        LIMIT 6
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let products_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM products WHERE deleted_at IS NULL")
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let team_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE deleted_at IS NULL")
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::from)?;

    Ok(ok(
        &request_id.to_string(),
        ReportsOverview {
            currency,
            kpis: ReportsKpis {
                revenue_month: revenue_month.to_string(),
                revenue_prev_month: revenue_prev.to_string(),
                revenue_trend_pct: trend_pct(revenue_month, revenue_prev),
                orders_month,
                orders_prev_month: orders_prev,
                orders_trend_pct: if orders_prev > 0 {
                    Some(
                        ((orders_month - orders_prev) as f64 / orders_prev as f64 * 1000.0).round()
                            / 10.0,
                    )
                } else {
                    None
                },
                products: products_count,
                team: team_count,
            },
            monthly: monthly
                .iter()
                .map(|m| ReportsMonthlyPoint {
                    month: m.month.clone(),
                    revenue: m.revenue.to_string(),
                    orders: m.orders,
                })
                .collect(),
            completion: ReportsCompletion {
                completed,
                total: attempted,
                percent: completion_pct,
            },
            top_items: top_items
                .iter()
                .map(|t| ReportsTopItem {
                    name: t.name.clone(),
                    quantity: t.quantity,
                    revenue: t.revenue.to_string(),
                })
                .collect(),
            by_category: by_category
                .iter()
                .map(|c| ReportsCategory {
                    name: c.name.clone(),
                    revenue: c.revenue.to_string(),
                })
                .collect(),
        },
    ))
}
