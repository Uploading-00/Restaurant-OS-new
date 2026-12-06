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
use axum::routing::get;
use axum::Router;
use serde::Deserialize;

use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::reports::wire::ReportGrouping;
use crate::response::ok;
use crate::state::{AppState, RequestId};

/// `group_by` is `day` unless the caller asks for months.
pub(super) fn parse_grouping(value: Option<&str>) -> ApiResult<ReportGrouping> {
    match value.unwrap_or("day") {
        "day" => Ok(ReportGrouping::Day),
        "month" => Ok(ReportGrouping::Month),
        _ => Err(ApiError::Validation("group_by must be day or month".into())),
    }
}

/// A flat table used by both export formats.
pub(super) struct Table {
    columns: Vec<&'static str>,
    rows: Vec<Vec<String>>,
}

#[derive(Deserialize)]
pub(super) struct ReportQuery {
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

async fn sales(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ReportQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("reports.view")?;
    let range = resolve_range(&state.pool, q.from.as_deref(), q.to.as_deref()).await?;
    let grouping = parse_grouping(q.group_by.as_deref())?;
    let source = crate::orders::service::validated_source(q.source.as_deref())?;
    let (payload, _) = load_sales(&state.pool, &range, grouping, source.as_deref()).await?;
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

mod export;
mod financial;
mod hours;
mod inventory;
mod period;
mod products;
mod purchases;
mod sales;

use financial::load_financial;
use hours::load_hours;
use inventory::load_inventory;
use period::resolve_range;
use products::load_products;
use purchases::load_purchases;
use sales::load_sales;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/reports/sales", get(sales))
        .route("/reports/products", get(products))
        .route("/reports/hours", get(hours))
        .route("/reports/inventory", get(inventory))
        .route("/reports/purchases", get(purchases))
        .route("/reports/financial", get(financial))
        .route("/reports/export", get(export::export))
}
