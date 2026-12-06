//! Order response types, exported to `packages/types/src/generated/` by ts-rs.
//!
//! These are the shapes the order routes actually serialize: the canonical
//! payload ([`Order`]), the register row ([`OrderListItem`]), the status
//! history and its entries. Request bodies stay in `dto.rs`.
//!
//! Money travels as a decimal string (`decimal_string`), which is exactly what
//! the handlers sent before (`Decimal::to_string` on NUMERIC(12, 2) columns).

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

/// Order lifecycle state. Mirrors the `orders.status` CHECK constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum OrderStatus {
    Draft,
    Held,
    Submitted,
    Completed,
    Cancelled,
}

impl OrderStatus {
    /// The CHECK-backed value, or `None` for a status the database should
    /// never hold. One list shared by every decoder that starts from a string.
    pub fn from_code(code: &str) -> Option<Self> {
        Some(match code {
            "draft" => Self::Draft,
            "held" => Self::Held,
            "submitted" => Self::Submitted,
            "completed" => Self::Completed,
            "cancelled" => Self::Cancelled,
            _ => return None,
        })
    }
}

/// Service mode. Mirrors the `orders.order_type` CHECK constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum OrderType {
    DineIn,
    Takeaway,
}

/// Sales channel, derived server-side from the authenticated device identity.
/// Mirrors the `orders.order_source` CHECK constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum OrderSource {
    Pos,
    Qr,
    Kiosk,
    Waiter,
    Delivery,
}

/// Line state. Mirrors the `order_items.status` CHECK constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum OrderItemStatus {
    Pending,
    Sent,
    Void,
}

/// Discount kind. Mirrors the `order_discounts.discount_type` CHECK constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum DiscountType {
    Percentage,
    FixedAmount,
}

/// A modifier chosen for one line (name + price snapshot).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct OrderModifier {
    pub name: String,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub price: Decimal,
}

/// One live line of the order with its chosen modifiers.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct OrderItem {
    pub id: Uuid,
    pub product_id: Uuid,
    pub product_name: String,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub unit_price: Decimal,
    pub quantity: i32,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub line_discount: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub line_total: Decimal,
    pub notes: Option<String>,
    pub status: OrderItemStatus,
    pub modifiers: Vec<OrderModifier>,
}

/// An applied discount (the applied amount is computed server-side).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct OrderDiscount {
    pub id: Uuid,
    #[serde(rename = "type")]
    pub discount_type: DiscountType,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub value: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub amount: Decimal,
    pub name: Option<String>,
}

/// A completed payment recorded against the order.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct OrderPaymentRef {
    pub id: Uuid,
    pub method: String,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub amount: Decimal,
    pub status: String,
}

/// A note left on the order, newest first in the payload.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct OrderNote {
    pub note: String,
    pub created_at: DateTime<Utc>,
}

/// The canonical order payload: header, live lines, discounts, completed
/// payments and notes in one read-only round trip.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Order {
    pub id: Uuid,
    #[ts(type = "number")]
    pub order_number: i64,
    pub order_type: OrderType,
    pub order_source: OrderSource,
    pub status: OrderStatus,
    pub table_id: Option<Uuid>,
    pub guest_count: i32,
    pub opened_by: Option<Uuid>,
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
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub paid_total: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub due_total: Decimal,
    pub currency: String,
    pub version: i32,
    pub submitted_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub items: Vec<OrderItem>,
    pub discounts: Vec<OrderDiscount>,
    pub payments: Vec<OrderPaymentRef>,
    pub notes: Vec<OrderNote>,
}

/// One row of `GET /orders` (no lines, no discounts).
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct OrderListItem {
    pub id: Uuid,
    #[ts(type = "number")]
    pub order_number: i64,
    pub order_type: OrderType,
    pub order_source: OrderSource,
    pub status: OrderStatus,
    pub table_id: Option<Uuid>,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub total: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub paid_total: Decimal,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub due_total: Decimal,
    pub currency: String,
    pub created_at: DateTime<Utc>,
}

/// One recorded status transition (`GET /orders/{id}/history` expects
/// `{"items": [...]}`). Statuses stay strings: the history table has no CHECK
/// and a split/merge records an empty `from_status`.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct OrderHistoryEntry {
    pub id: Uuid,
    pub from_status: Option<String>,
    pub to_status: String,
    pub changed_by: Option<Uuid>,
    pub reason: Option<String>,
    pub at: DateTime<Utc>,
}

/// `GET /orders/{id}/history` response.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct OrderHistory {
    pub items: Vec<OrderHistoryEntry>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Postgres, Type, TypeInfo};

    /// Every status/type enum is decoded from a plain TEXT column, not a
    /// database enum type; a different type info would break decoding.
    #[test]
    fn order_enums_read_as_text() {
        assert_eq!(<OrderStatus as Type<Postgres>>::type_info().name(), "TEXT");
        assert_eq!(<OrderType as Type<Postgres>>::type_info().name(), "TEXT");
        assert_eq!(<OrderSource as Type<Postgres>>::type_info().name(), "TEXT");
        assert_eq!(
            <OrderItemStatus as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
        assert_eq!(<DiscountType as Type<Postgres>>::type_info().name(), "TEXT");
    }
}
