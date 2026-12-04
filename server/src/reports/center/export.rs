//! Server-side export of a report table: real CSV (UTF-8 BOM + CRLF) and a
//! real XLSX workbook. Split out of `center/mod.rs` without touching the
//! encoding rules — Excel still opens Arabic CSV correctly.

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use rust_xlsxwriter::{Format, Workbook};
use serde::Deserialize;

use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::state::{AppState, RequestId};

use super::financial::load_financial;
use super::hours::load_hours;
use super::inventory::load_inventory;
use super::period::resolve_range;
use super::products::load_products;
use super::purchases::load_purchases;
use super::sales::load_sales;
use super::Table;

// ---------------------------------------------------------------------------
// Export (CSV / XLSX)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub(super) struct ExportQuery {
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

pub(super) async fn export(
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
