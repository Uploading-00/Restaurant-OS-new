//! Inventory report: current stock snapshot (ignores the period filter).

use rust_decimal::Decimal;
use sqlx::PgPool;

use crate::catalog::inventory::wire::InventoryUnit;
use crate::error::{ApiError, ApiResult};
use crate::reports::wire::{InventoryReport, InventoryReportRow};

use super::period::{currency, f2};

use super::Table;

#[derive(sqlx::FromRow)]
struct InventoryRow {
    sku: String,
    name: String,
    unit: InventoryUnit,
    current_qty: Decimal,
    reorder_level: Decimal,
    cost_per_unit: Decimal,
    stock_value: Decimal,
    low: bool,
}

pub(super) async fn load_inventory(pool: &PgPool) -> ApiResult<(InventoryReport, Table)> {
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

    let payload = InventoryReport {
        report: "inventory".to_string(),
        currency,
        items_count: rows.len(),
        low_count,
        stock_value: f2(stock_value),
        rows: rows
            .iter()
            .map(|r| InventoryReportRow {
                sku: r.sku.clone(),
                name: r.name.clone(),
                unit: r.unit,
                current_qty: r.current_qty.to_string(),
                reorder_level: r.reorder_level.to_string(),
                cost_per_unit: r.cost_per_unit.to_string(),
                stock_value: f2(r.stock_value),
                low: r.low,
            })
            .collect(),
    };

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
                    r.unit.as_str().to_string(),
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
