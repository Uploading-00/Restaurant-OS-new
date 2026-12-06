//! Invoice wire types shared by the endpoints, exported to
//! `packages/types/src/generated/` by ts-rs.
//!
//! Money travels as a decimal string (`decimal_string`), which is exactly what
//! the handlers sent before (`Decimal::to_string` on a NUMERIC(12,2) column).

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

/// Invoice state. Mirrors the `invoices.status` CHECK constraint, so decoding
/// can never see a value outside this set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum InvoiceStatus {
    Issued,
    Cancelled,
}

/// One line of the issued document (a snapshot of the order item).
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct InvoiceItem {
    pub name: String,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub unit_price: Decimal,
    pub quantity: i32,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub line_total: Decimal,
}

/// Register row: `GET /invoices`.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct InvoiceSummary {
    pub id: Uuid,
    pub invoice_number: String,
    pub order_id: Uuid,
    pub issue_date: DateTime<Utc>,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub subtotal: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub discount_total: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub tax_total: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub total: Decimal,
    pub currency: String,
    pub status: InvoiceStatus,
}

/// Full document: `GET /invoices/{id}` — the register row plus its line
/// snapshot and cancellation details.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Invoice {
    pub id: Uuid,
    pub invoice_number: String,
    pub order_id: Uuid,
    pub issue_date: DateTime<Utc>,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub subtotal: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub discount_total: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub tax_total: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub total: Decimal,
    pub currency: String,
    pub status: InvoiceStatus,
    pub cancelled_by: Option<Uuid>,
    pub cancel_reason: Option<String>,
    pub items: Vec<InvoiceItem>,
}

/// `POST /invoices/{id}/cancel` acknowledgement.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct InvoiceCancellation {
    pub cancelled: bool,
    pub invoice_number: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Postgres, Type, TypeInfo};

    /// The enum is decoded from the plain TEXT column, not a database enum type.
    #[test]
    fn invoice_status_reads_as_text() {
        assert_eq!(
            <InvoiceStatus as Type<Postgres>>::type_info().name(),
            "TEXT",
            "invoices.status is TEXT; a different type info would break decoding"
        );
    }
}
