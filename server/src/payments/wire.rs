//! Payment wire types, exported to `packages/types/src/generated/` by ts-rs.
//!
//! Money travels as the decimal string the handler sends (`Decimal::to_string`
//! on NUMERIC(12, 2) columns). `order_status` mirrors the `orders.status`
//! CHECK constraint but stays a `String` at runtime for the same reason as
//! the auth device fields: an unexpected stored value must not fail
//! serialization of an already-committed payment.

use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

/// An enabled tender as `GET /payment-methods` lists it.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PaymentMethod {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub is_active: bool,
}

/// `POST /orders/{id}/payments` response: the settlement result.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PaymentResult {
    pub payment_id: Uuid,
    pub amount: String,
    pub paid_total: String,
    pub due_total: String,
    #[ts(type = "\"draft\" | \"held\" | \"submitted\" | \"completed\" | \"cancelled\"")]
    pub order_status: String,
    pub invoice_id: Option<Uuid>,
    pub invoice_number: Option<String>,
    /// True when the idempotency key replayed an existing payment.
    pub replayed: bool,
}
