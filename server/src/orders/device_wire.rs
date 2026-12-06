//! Device-channel wire types (QR Menu / Self-Service Kiosk), exported to
//! `packages/types/src/generated/` by ts-rs.
//!
//! Customers never log in on these channels: the paired device is the
//! identity, so these are exactly the shapes `/device/menu`,
//! `/device/orders/{id}/status` and the order receipt serialize. Prices stay
//! the decimal text of the NUMERIC column (`price::text`).

use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

use super::wire::{OrderSource, OrderStatus};

/// A menu section in the channel bundle (all categories, inactive included:
/// the client greys them out rather than guessing).
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct DeviceMenuCategory {
    pub id: Uuid,
    pub name: String,
    pub color: Option<String>,
    pub sort_order: i32,
    pub is_active: bool,
}

/// A product in the channel bundle.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct DeviceMenuItem {
    pub id: Uuid,
    pub category_id: Option<Uuid>,
    pub sku: String,
    pub name: String,
    pub description: Option<String>,
    pub price: String,
    pub image_path: Option<String>,
    pub is_active: bool,
    pub sort_order: i32,
}

/// A modifier option in the channel bundle.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct DeviceMenuModifier {
    pub id: Uuid,
    pub name: String,
    pub price: String,
    pub is_active: bool,
}

/// Which modifiers a product offers.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct DeviceMenuLink {
    pub product_id: Uuid,
    pub modifier_id: Uuid,
}

/// `GET /device/menu`: the whole menu in one round trip.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct DeviceMenu {
    pub categories: Vec<DeviceMenuCategory>,
    pub products: Vec<DeviceMenuItem>,
    pub modifiers: Vec<DeviceMenuModifier>,
    pub product_modifiers: Vec<DeviceMenuLink>,
    /// The restaurant's base currency — channels must format prices with the
    /// server's currency, never a client-side default.
    pub currency: String,
}

/// `GET /device/orders/{id}/status` (scoped to the device's own order).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct DeviceOrderStatus {
    pub id: Uuid,
    pub status: OrderStatus,
    pub order_source: OrderSource,
}
