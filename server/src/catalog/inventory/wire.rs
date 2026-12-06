//! Inventory wire types, exported to `packages/types/src/generated/` by ts-rs.
//!
//! These are the shapes the inventory routes actually serialize: the item list
//! ([`InventoryItem`]), the movement log ([`StockMovement`]), recipe links
//! ([`ProductIngredient`]) and the warehouse views ([`Warehouse`],
//! [`WarehouseStockLevel`], [`ItemStock`]).
//!
//! Money and quantities travel as decimal strings (`decimal_string`), exactly
//! what the handlers sent before (`Decimal::to_string`); balances that already
//! came back as SQL text stay `String`.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

/// Base measurement unit. Mirrors the `inventory_items.unit` CHECK constraint,
/// so decoding can never see a value outside this set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum InventoryUnit {
    G,
    Kg,
    Ml,
    L,
    Pcs,
}

impl InventoryUnit {
    /// The stored/wire spelling (`"g"`, `"kg"`, …) for plain-text output
    /// such as CSV exports.
    pub fn as_str(self) -> &'static str {
        match self {
            InventoryUnit::G => "g",
            InventoryUnit::Kg => "kg",
            InventoryUnit::Ml => "ml",
            InventoryUnit::L => "l",
            InventoryUnit::Pcs => "pcs",
        }
    }
}

/// Which way stock moved. Mirrors the `stock_movements.direction` CHECK; the
/// stored `quantity` is already signed (`in` > 0, `out` < 0, `adjust` = delta).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum MovementDirection {
    In,
    Out,
    Adjust,
}

/// What caused a movement. Mirrors the `stock_movements.ref_type` CHECK
/// (widened by migration 0012 with `transfer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum MovementRefType {
    Purchase,
    Order,
    Manual,
    Waste,
    Recount,
    Transfer,
}

/// An inventory item as `GET /inventory` lists it; `current_qty` is the global
/// total across warehouses.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct InventoryItem {
    pub id: Uuid,
    pub sku: String,
    pub name: String,
    pub unit: InventoryUnit,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub current_qty: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub reorder_level: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub cost_per_unit: Decimal,
    pub is_active: bool,
    pub updated_at: DateTime<Utc>,
}

/// One row of the stock-movement ledger.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct StockMovement {
    pub id: Uuid,
    pub warehouse_id: Uuid,
    pub inventory_item_id: Uuid,
    pub direction: MovementDirection,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub quantity: Decimal,
    #[serde(with = "crate::money::decimal_string_opt")]
    #[ts(type = "string | null")]
    pub unit_cost: Option<Decimal>,
    pub ref_type: MovementRefType,
    pub ref_id: Option<Uuid>,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// One recipe link as `GET /products/{id}/ingredients` returns it.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ProductIngredient {
    pub inventory_item_id: Uuid,
    pub item_name: String,
    pub unit: InventoryUnit,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub quantity: Decimal,
}

/// A physical stock location as `GET /warehouses` lists it. Exactly one row is
/// `is_default`; `item_count` counts the non-zero balances it holds.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Warehouse {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub is_default: bool,
    pub is_active: bool,
    #[ts(type = "number")]
    pub item_count: i64,
}

/// One item's balance in one warehouse; `quantity` stays SQL text so the
/// NUMERIC(14, 3) scale survives even for zero balances.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct WarehouseStockLevel {
    pub warehouse_id: Uuid,
    pub code: String,
    pub name: String,
    pub is_default: bool,
    pub quantity: String,
}

/// `GET /inventory/{id}/stock`: the global total plus every warehouse's level.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ItemStock {
    pub total: String,
    pub warehouses: Vec<WarehouseStockLevel>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Postgres, Type, TypeInfo};

    /// Every unit/direction/ref-type enum is decoded from a plain TEXT column,
    /// not a database enum type; a different type info would break decoding.
    #[test]
    fn inventory_enums_read_as_text() {
        assert_eq!(
            <InventoryUnit as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
        assert_eq!(
            <MovementDirection as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
        assert_eq!(
            <MovementRefType as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
    }
}
