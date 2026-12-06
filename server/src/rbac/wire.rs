//! Device and audit-log wire types, exported to
//! `packages/types/src/generated/` by ts-rs.
//!
//! Both columns are plain TEXT in the schema (`devices.app_type`,
//! `devices.status` have CHECK constraints), so the runtime type stays
//! `String` and the generated union is pinned with `#[ts(type = ...)]`: an
//! unexpected stored value is a data problem, never a serialization failure.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;
use uuid::Uuid;

/// A paired terminal as `GET /devices` lists it.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Device {
    pub id: Uuid,
    pub name: String,
    /// Every kind the pairing endpoint accepts, including the customer-facing
    /// `qr` / `kiosk` channels.
    #[ts(
        type = "\"pos\" | \"kds\" | \"waiter\" | \"admin\" | \"reports\" | \"customer_display\" | \"qr\" | \"kiosk\""
    )]
    pub app_type: String,
    #[ts(type = "\"pending\" | \"authorized\" | \"revoked\"")]
    pub status: String,
    pub authorized_at: Option<DateTime<Utc>>,
    pub last_seen_at: Option<DateTime<Utc>>,
}

/// One row of `GET /audit-logs`.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct AuditLogEntry {
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub user_id: Option<Uuid>,
    /// Snapshot of the actor's username; it survives user deletion.
    pub username: Option<String>,
    pub action: String,
    pub entity_type: Option<String>,
    pub entity_id: Option<Uuid>,
    #[ts(type = "Record<string, unknown> | null")]
    pub details: Option<Value>,
}
