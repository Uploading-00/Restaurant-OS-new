//! KDS wire types, exported to `packages/types/src/generated/` by ts-rs.
//!
//! The kitchen board reads stations and open tickets (with their items) over
//! REST; these are exactly the shapes those routes serialize.

use chrono::{DateTime, Utc};
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

use crate::orders::wire::OrderType;

/// Ticket lifecycle. Mirrors the `kds_tickets.status` CHECK constraint, so
/// decoding can never see a value outside this set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum KdsTicketStatus {
    Pending,
    Cooking,
    Ready,
    Void,
}

/// Line state inside a ticket. Mirrors the `kds_ticket_items.status` CHECK.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum KdsItemStatus {
    Pending,
    Cooking,
    Done,
    Void,
}

/// A kitchen station as `GET /kds/stations` lists it.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct KdsStation {
    pub id: Uuid,
    pub name: String,
    pub display_order: i32,
    pub is_active: bool,
}

/// One fired line of a ticket (product name snapshotted at fire time).
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct KdsTicketItem {
    pub id: Uuid,
    pub ticket_id: Uuid,
    pub product_name: String,
    pub quantity: i32,
    pub notes: Option<String>,
    pub status: KdsItemStatus,
}

/// A ticket as `GET /kds/tickets` returns it: the header plus its lines.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct KdsTicket {
    pub id: Uuid,
    #[ts(type = "number")]
    pub ticket_number: i64,
    pub order_id: Uuid,
    #[ts(type = "number")]
    pub order_number: i64,
    pub order_type: OrderType,
    pub table_name: Option<String>,
    pub station_id: Uuid,
    pub station_name: String,
    pub status: KdsTicketStatus,
    pub sent_at: DateTime<Utc>,
    pub ready_at: Option<DateTime<Utc>>,
    pub items: Vec<KdsTicketItem>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Postgres, Type, TypeInfo};

    /// Both enums decode from plain TEXT columns, not database enum types.
    #[test]
    fn kds_enums_read_as_text() {
        assert_eq!(
            <KdsTicketStatus as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
        assert_eq!(
            <KdsItemStatus as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
    }
}
