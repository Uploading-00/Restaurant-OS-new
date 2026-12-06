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
