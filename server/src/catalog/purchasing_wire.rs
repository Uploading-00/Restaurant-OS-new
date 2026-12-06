//! Purchasing wire types, exported to `packages/types/src/generated/` by
//! ts-rs: suppliers, purchase orders and their lines as the purchasing routes
//! serialize them.
//!
//! Totals are money and travel as decimal strings (`decimal_string`), the same
//! `Decimal::to_string` the handlers sent before.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

use crate::catalog::inventory::wire::InventoryUnit;

/// Purchase-order lifecycle state. Mirrors the `purchase_orders.status` CHECK
/// constraint, so decoding can never see a value outside this set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum PurchaseOrderStatus {
    Draft,
    Sent,
    Received,
    Cancelled,
}

/// A supplier as `GET /suppliers` lists it.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Supplier {
    pub id: Uuid,
    pub name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub notes: Option<String>,
    pub is_active: bool,
}

/// A purchase-order header as the list and the detail view return it.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PurchaseOrder {
    pub id: Uuid,
    #[ts(type = "number")]
    pub po_number: i64,
    pub supplier_id: Uuid,
    pub supplier_name: String,
    pub warehouse_id: Uuid,
    pub warehouse_name: String,
    pub status: PurchaseOrderStatus,
    pub expected_at: Option<NaiveDate>,
    pub received_at: Option<DateTime<Utc>>,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub total: Decimal,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// One orderable line, with how much of it has already been received.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PurchaseOrderLine {
    pub id: Uuid,
    pub inventory_item_id: Uuid,
    pub item_name: String,
    pub unit: InventoryUnit,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub quantity: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub unit_cost: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub received_quantity: Decimal,
}

/// `GET /purchase-orders/{id}`: the header plus the lines to receive.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PurchaseOrderDetail {
    pub order: PurchaseOrder,
    pub lines: Vec<PurchaseOrderLine>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Postgres, Type, TypeInfo};

    /// The status enum decodes from the plain TEXT column.
    #[test]
    fn purchase_order_status_reads_as_text() {
        assert_eq!(
            <PurchaseOrderStatus as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
    }
}
