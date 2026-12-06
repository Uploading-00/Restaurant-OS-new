//! Catalog wire types shared by more than one handler, exported to
//! `packages/types/src/generated/` by ts-rs.

use rust_decimal::Decimal;
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

/// A modifier option as the pick list returns it (money stays a JSON string).
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Modifier {
    pub id: Uuid,
    pub name: String,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub price: Decimal,
    pub is_active: bool,
}

/// `GET /products/{id}` payload: the product plus its modifier pick list.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ProductDetail {
    pub product: super::products::Product,
    pub modifiers: Vec<Modifier>,
}

/// Dining-table status. Mirrors the `dining_tables.status` CHECK constraint, so
/// decoding can never see a value outside this set; `occupied` is driven by
/// orders only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum TableStatus {
    Available,
    Occupied,
    Reserved,
    OutOfService,
}

/// A dining table as the floor plan lists it.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct TableRow {
    pub id: Uuid,
    pub section_id: Option<Uuid>,
    pub name: String,
    pub seats: i32,
    pub status: TableStatus,
    pub current_order_id: Option<Uuid>,
}

/// A floor-plan section (bar, terrace, …).
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct TableSection {
    pub id: Uuid,
    pub name: String,
    pub sort_order: i32,
    pub is_active: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Postgres, Type, TypeInfo};

    /// The enum is decoded from the plain TEXT column, not a database enum type.
    #[test]
    fn table_status_reads_as_text() {
        assert_eq!(
            <TableStatus as Type<Postgres>>::type_info().name(),
            "TEXT",
            "dining_tables.status is TEXT; a different type info would break decoding"
        );
    }
}
