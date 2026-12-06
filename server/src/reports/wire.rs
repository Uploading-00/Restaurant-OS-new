//! Report wire types, exported to `packages/types/src/generated/` by ts-rs.
//!
//! These are the shapes the report routes actually serialize: the analytics
//! overview ([`ReportsOverview`]) and the six period reports of the reports
//! center ([`SalesReport`], [`ProductsReport`], [`HoursReport`],
//! [`InventoryReport`], [`PurchasesReport`], [`FinancialReport`]).
//!
//! Money stays a preformatted two-decimal string (`f2`) exactly as the
//! handlers have always sent it; inventory snapshot figures that travelled as
//! plain `Decimal` text keep that scale.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

use crate::catalog::inventory::wire::InventoryUnit;

// ---------------------------------------------------------------------------
// Analytics overview — GET /reports/overview
// ---------------------------------------------------------------------------

/// Month-over-month headline numbers (trends are `null` when the previous
/// month has no base to compare against).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ReportsKpis {
    pub revenue_month: String,
    pub revenue_prev_month: String,
    pub revenue_trend_pct: Option<f64>,
    #[ts(type = "number")]
    pub orders_month: i64,
    #[ts(type = "number")]
    pub orders_prev_month: i64,
    pub orders_trend_pct: Option<f64>,
    #[ts(type = "number")]
    pub products: i64,
    #[ts(type = "number")]
    pub team: i64,
}

/// One point of the six-month revenue series (`YYYY-MM`, current month is
/// partial).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ReportsMonthlyPoint {
    pub month: String,
    pub revenue: String,
    #[ts(type = "number")]
    pub orders: i64,
}

/// Order completion rate for the current month (`percent` is `null` when no
/// order was attempted).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ReportsCompletion {
    #[ts(type = "number")]
    pub completed: i64,
    #[ts(type = "number")]
    pub total: i64,
    pub percent: Option<f64>,
}

/// A top-selling item over the last 30 days.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ReportsTopItem {
    pub name: String,
    #[ts(type = "number")]
    pub quantity: i64,
    pub revenue: String,
}

/// Sales of one category over the last 30 days.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ReportsCategory {
    pub name: String,
    pub revenue: String,
}

/// `GET /reports/overview`: the whole analytics dashboard feed.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ReportsOverview {
    pub currency: String,
    pub kpis: ReportsKpis,
    pub monthly: Vec<ReportsMonthlyPoint>,
    pub completion: ReportsCompletion,
    pub top_items: Vec<ReportsTopItem>,
    pub by_category: Vec<ReportsCategory>,
}

// ---------------------------------------------------------------------------
// Reports center — period reports
// ---------------------------------------------------------------------------

/// How the sales report buckets its rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum ReportGrouping {
    Day,
    Month,
}

/// Totals shared by every period report (same sources/semantics as X, D-13).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ReportPeriodTotals {
    pub gross_sales: String,
    pub discount_total: String,
    pub tax_total: String,
    pub net_sales: String,
    pub refunds_total: String,
    pub cash_expected: String,
    #[ts(type = "number")]
    pub orders_count: i64,
    #[ts(type = "number")]
    pub invoices_count: i64,
    pub payments_by_method: BTreeMap<String, String>,
}

/// One row of the per-channel breakdown (Product Scope v1.1).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct SalesChannelRow {
    pub channel: String,
    pub total: String,
    #[ts(type = "number")]
    pub orders_count: i64,
}

/// One sales-report line, already bucketed by local day or month.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct SalesReportRow {
    pub period: String,
    pub gross_sales: String,
    pub discount_total: String,
    pub tax_total: String,
    pub net_sales: String,
    #[ts(type = "number")]
    pub orders_count: i64,
}

/// `GET /reports/sales`.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct SalesReport {
    /// Fixed literal tag so `ReportPayload` stays a discriminated union.
    #[ts(type = "\"sales\"")]
    pub report: String,
    pub currency: String,
    pub from: String,
    pub to: String,
    pub group_by: ReportGrouping,
    /// Channel filter applied to the report, `null` for all channels.
    pub source: Option<String>,
    pub totals: ReportPeriodTotals,
    pub by_channel: Vec<SalesChannelRow>,
    pub rows: Vec<SalesReportRow>,
}

/// One row of the products report.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ProductReportRow {
    pub name: String,
    #[ts(type = "number")]
    pub quantity: i64,
    pub revenue: String,
    #[ts(type = "number")]
    pub orders_count: i64,
}

/// `GET /reports/products` totals.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ProductsReportTotals {
    #[ts(type = "number")]
    pub products: usize,
    #[ts(type = "number")]
    pub quantity: i64,
    pub revenue: String,
}

/// `GET /reports/products`.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ProductsReport {
    /// Fixed literal tag so `ReportPayload` stays a discriminated union.
    #[ts(type = "\"products\"")]
    pub report: String,
    pub currency: String,
    pub from: String,
    pub to: String,
    pub totals: ProductsReportTotals,
    pub rows: Vec<ProductReportRow>,
}

/// One hour of the revenue-by-hour-of-day report.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct HoursReportRow {
    pub hour: i32,
    pub label: String,
    pub gross_sales: String,
    #[ts(type = "number")]
    pub orders_count: i64,
}

/// `GET /reports/hours`.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct HoursReport {
    /// Fixed literal tag so `ReportPayload` stays a discriminated union.
    #[ts(type = "\"hours\"")]
    pub report: String,
    pub currency: String,
    pub from: String,
    pub to: String,
    pub rows: Vec<HoursReportRow>,
}

/// One item of the current-stock snapshot.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct InventoryReportRow {
    pub sku: String,
    pub name: String,
    pub unit: InventoryUnit,
    pub current_qty: String,
    pub reorder_level: String,
    pub cost_per_unit: String,
    pub stock_value: String,
    pub low: bool,
}

/// `GET /reports/inventory` (a snapshot: the period filter is ignored).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct InventoryReport {
    /// Fixed literal tag so `ReportPayload` stays a discriminated union.
    #[ts(type = "\"inventory\"")]
    pub report: String,
    pub currency: String,
    #[ts(type = "number")]
    pub items_count: usize,
    #[ts(type = "number")]
    pub low_count: usize,
    pub stock_value: String,
    pub rows: Vec<InventoryReportRow>,
}

/// One supplier's received deliveries.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PurchaseReportRow {
    pub supplier: String,
    #[ts(type = "number")]
    pub orders_count: i64,
    pub total: String,
}

/// `GET /reports/purchases` totals.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PurchasesReportTotals {
    #[ts(type = "number")]
    pub suppliers: usize,
    #[ts(type = "number")]
    pub orders_count: i64,
    pub total: String,
}

/// `GET /reports/purchases`.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PurchasesReport {
    /// Fixed literal tag so `ReportPayload` stays a discriminated union.
    #[ts(type = "\"purchases\"")]
    pub report: String,
    pub currency: String,
    pub from: String,
    pub to: String,
    pub totals: PurchasesReportTotals,
    pub rows: Vec<PurchaseReportRow>,
}

// ---------------------------------------------------------------------------
// Financial close — X / Z
// ---------------------------------------------------------------------------

/// `GET /reports/x` and the `POST /reports/z` receipt: totals of the open
/// business-day window (money preformatted by `f2`, D-13).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct FinWindowReport {
    /// Sequential close number; `null` while the window is still open.
    #[ts(type = "number | null")]
    pub z_number: Option<i64>,
    pub currency: String,
    pub window_started_at: String,
    pub gross_sales: String,
    pub discount_total: String,
    pub tax_total: String,
    pub net_sales: String,
    pub refunds_total: String,
    pub cash_expected: String,
    #[ts(type = "number")]
    pub orders_count: i64,
    #[ts(type = "number")]
    pub invoices_count: i64,
    #[ts(type = "number | null")]
    pub invoice_from: Option<i64>,
    #[ts(type = "number | null")]
    pub invoice_to: Option<i64>,
    pub payments_by_method: BTreeMap<String, String>,
}

/// One closed business day as `GET /reports/z` lists it: the persisted window
/// totals plus the close metadata.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ZReport {
    pub id: Uuid,
    #[ts(type = "number")]
    pub z_number: i64,
    pub business_date: String,
    pub window_started_at: String,
    pub window_closed_at: DateTime<Utc>,
    pub currency: String,
    pub gross_sales: String,
    pub discount_total: String,
    pub tax_total: String,
    pub net_sales: String,
    pub refunds_total: String,
    pub cash_expected: String,
    #[ts(type = "number")]
    pub orders_count: i64,
    #[ts(type = "number")]
    pub invoices_count: i64,
    #[ts(type = "number | null")]
    pub invoice_from: Option<i64>,
    #[ts(type = "number | null")]
    pub invoice_to: Option<i64>,
    pub payments_by_method: BTreeMap<String, String>,
    pub generated_by_name: String,
}

/// `GET /reports/financial`: the X/Z totals over an arbitrary period.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct FinancialReport {
    /// Fixed literal tag so `ReportPayload` stays a discriminated union.
    #[ts(type = "\"financial\"")]
    pub report: String,
    pub currency: String,
    pub from: String,
    pub to: String,
    pub gross_sales: String,
    pub discount_total: String,
    pub tax_total: String,
    pub net_sales: String,
    pub refunds_total: String,
    pub cash_expected: String,
    #[ts(type = "number")]
    pub orders_count: i64,
    #[ts(type = "number")]
    pub invoices_count: i64,
    pub payments_by_method: BTreeMap<String, String>,
}
