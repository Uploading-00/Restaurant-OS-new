//! Device and audit-log wire types, exported to
//! `packages/types/src/generated/` by ts-rs.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;
use uuid::Uuid;

/// Device kind. Mirrors the `devices.app_type` CHECK constraint (0016 added
/// the customer-facing order channels), so decoding can never see a value
/// outside this set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum DeviceAppType {
    Pos,
    Kds,
    Waiter,
    Admin,
    Reports,
    CustomerDisplay,
    Qr,
    Kiosk,
}

impl DeviceAppType {
    /// The CHECK-backed value, or `None` for a kind the pairing endpoint must
    /// reject. Keeps registration validation in sync with the constraint.
    pub fn from_code(code: &str) -> Option<Self> {
        Some(match code {
            "pos" => Self::Pos,
            "kds" => Self::Kds,
            "waiter" => Self::Waiter,
            "admin" => Self::Admin,
            "reports" => Self::Reports,
            "customer_display" => Self::CustomerDisplay,
            "qr" => Self::Qr,
            "kiosk" => Self::Kiosk,
            _ => return None,
        })
    }
}

/// Pairing state. Mirrors the `devices.status` CHECK constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum DeviceStatus {
    Pending,
    Authorized,
    Revoked,
}

/// A paired terminal as `GET /devices` lists it.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Device {
    pub id: Uuid,
    pub name: String,
    pub app_type: DeviceAppType,
    pub status: DeviceStatus,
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

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Postgres, Type, TypeInfo};

    /// Both columns are plain TEXT, not database enum types.
    #[test]
    fn device_enums_read_as_text() {
        assert_eq!(
            <DeviceAppType as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
        assert_eq!(<DeviceStatus as Type<Postgres>>::type_info().name(), "TEXT");
    }
}
