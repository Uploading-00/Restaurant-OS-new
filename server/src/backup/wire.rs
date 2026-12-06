//! Backup wire types, exported to `packages/types/src/generated/` by ts-rs:
//! the archive registry, schedule, extra destinations, restore drills and the
//! PITR readiness report.
//!
//! Sizes are plain integers; nothing here is money.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

/// Why a backup ran. Mirrors the `backups.kind` CHECK constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum BackupKind {
    Manual,
    Scheduled,
}

/// Outcome of a backup run. Mirrors the `backups.status` CHECK constraint
/// (also used for `backup_settings.last_run_status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum BackupStatus {
    Completed,
    Failed,
}

/// One copy of a backup to an extra destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum BackupCopyStatus {
    Copied,
    Failed,
}

/// Outcome of a restore drill. Mirrors the `restore_drills.status` CHECK.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum RestoreDrillStatus {
    Passed,
    Failed,
}

/// A copy result stored on the archive row (`backups` list).
#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct BackupCopy {
    pub destination_id: Uuid,
    pub label: String,
    pub status: BackupCopyStatus,
    pub error: Option<String>,
}

/// A backup archive as `GET /system/backups` lists it.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct BackupRecord {
    pub id: Uuid,
    pub filename: String,
    #[ts(type = "number")]
    pub size_bytes: i64,
    pub sha256: String,
    pub kind: BackupKind,
    pub status: BackupStatus,
    pub error: Option<String>,
    pub duration_ms: i32,
    pub created_by_name: Option<String>,
    pub created_at: DateTime<Utc>,
    /// Aggregated per-destination copy results; `null` when none were made.
    #[sqlx(json)]
    pub copies: Option<Vec<BackupCopy>>,
}

/// `POST /system/backups` acknowledges the dump it just wrote.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct BackupCreated {
    pub id: Uuid,
    pub filename: String,
    #[ts(type = "number")]
    pub size_bytes: i64,
    pub sha256: String,
    pub duration_ms: i32,
}

/// `GET /system/backups/schedule`: the schedule and retention rules, with the
/// next run derived from the last one.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct BackupSchedule {
    pub schedule_enabled: bool,
    pub interval_hours: i32,
    pub retention_count: i32,
    pub retention_days: i32,
    pub last_run_at: Option<DateTime<Utc>>,
    pub last_run_status: Option<BackupStatus>,
    pub next_run_at: Option<DateTime<Utc>>,
    /// P9: destination copies are age-encrypted (a passphrase is configured).
    /// The passphrase itself is never returned.
    pub copy_encrypted: bool,
}

/// An extra copy destination (USB / NAS mount).
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct BackupDestination {
    pub id: Uuid,
    pub label: String,
    pub path: String,
    pub enabled: bool,
    pub last_copy_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

/// What a drill recorded about the restored database. Older rows are read
/// leniently: a missing key becomes an empty list / `null`.
#[derive(Debug, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct RestoreDrillDetails {
    #[serde(default)]
    pub problems: Vec<String>,
    #[serde(default)]
    pub verified_schema_version: Option<i64>,
}

/// A recorded restore drill as `GET /system/backups/drills` lists it.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct RestoreDrill {
    pub id: Uuid,
    pub backup_id: Option<Uuid>,
    pub status: RestoreDrillStatus,
    pub target_database: String,
    #[ts(type = "number | null")]
    pub schema_version: Option<i64>,
    pub tables_checked: i32,
    #[ts(type = "number")]
    pub rows_checked: i64,
    pub duration_ms: i32,
    #[sqlx(json)]
    pub details: RestoreDrillDetails,
    pub error: Option<String>,
    pub notes: Option<String>,
    pub performed_by_name: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// `POST /system/backups/{id}/verify-restore`: what this drill just checked.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct RestoreDrillVerification {
    pub id: Uuid,
    pub backup_id: Uuid,
    pub status: RestoreDrillStatus,
    #[ts(type = "number")]
    pub schema_version: i64,
    #[ts(type = "number")]
    pub tables_checked: i64,
    #[ts(type = "number")]
    pub rows_checked: i64,
    pub duration_ms: i32,
    pub problems: Vec<String>,
    pub restored_into: String,
    pub note: String,
    /// True for the guided live restore: the operator must restart the
    /// server so every pool reconnects to the swapped database. Always
    /// false for a drill.
    pub restart_required: bool,
}

/// What PostgreSQL's archiver reports (absent when the view is unavailable).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PitrArchiver {
    #[ts(type = "number")]
    pub archived_count: i64,
    #[ts(type = "number")]
    pub failed_count: i64,
    pub last_archived_time: Option<DateTime<Utc>>,
    pub last_failed_time: Option<DateTime<Utc>>,
}

/// How many restore drills passed — the only proof of recoverability.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PitrDrills {
    #[ts(type = "number")]
    pub passed: i64,
    #[ts(type = "number")]
    pub total: i64,
    pub last_passed_at: Option<DateTime<Utc>>,
}

/// `GET /system/backups/pitr`: reported, never claimed.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PitrStatus {
    pub pitr_ready: bool,
    pub wal_archiving: bool,
    pub archive_mode: String,
    pub wal_level: String,
    pub archive_command: String,
    pub archiver: Option<PitrArchiver>,
    pub restore_drills: PitrDrills,
    pub note: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Postgres, Type, TypeInfo};

    /// The backup enums decode from plain TEXT columns.
    #[test]
    fn backup_enums_read_as_text() {
        assert_eq!(<BackupKind as Type<Postgres>>::type_info().name(), "TEXT");
        assert_eq!(<BackupStatus as Type<Postgres>>::type_info().name(), "TEXT");
        assert_eq!(
            <BackupCopyStatus as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
        assert_eq!(
            <RestoreDrillStatus as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
    }
}
