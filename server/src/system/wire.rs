//! System wire types, exported to `packages/types/src/generated/` by ts-rs.

use chrono::{DateTime, Utc};
use serde::Serialize;
use ts_rs::TS;

use crate::host::HostSnapshot;

/// `POST /setup/recover` (P7) — the pending device was authorized through the
/// one-time recovery code. `recovery_code` is the successor code, shown
/// exactly once; the code that was presented is consumed forever.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct RecoveryResponse {
    pub device_id: uuid::Uuid,
    #[ts(type = "\"authorized\"")]
    pub status: String,
    pub recovery_code: String,
}

/// `GET /system/health` — the public, non-sensitive reachability probe.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Health {
    /// `degraded` when the database probe fails.
    #[ts(type = "\"ok\" | \"degraded\"")]
    pub status: String,
    pub database: bool,
    #[ts(type = "number")]
    pub uptime_secs: u64,
    pub version: String,
    pub public_url: String,
}

/// Device counts the operations screen watches.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct MetricsDevices {
    #[ts(type = "number")]
    pub authorized: i64,
    #[ts(type = "number")]
    pub pending: i64,
    #[ts(type = "number")]
    pub stale: i64,
}

/// Backup pipeline health and schedule.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct MetricsBackups {
    #[ts(type = "number")]
    pub completed: i64,
    pub last_at: Option<DateTime<Utc>>,
    pub last_status: Option<String>,
    #[ts(type = "number")]
    pub total_bytes: i64,
    pub schedule_enabled: bool,
    pub interval_hours: i32,
    pub next_run_at: Option<DateTime<Utc>>,
}

/// Print spool depth.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct MetricsPrintJobs {
    #[ts(type = "number")]
    pub pending: i64,
    #[ts(type = "number")]
    pub failed: i64,
}

/// Ledger size.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct MetricsLedger {
    #[ts(type = "number")]
    pub entries: i64,
    #[ts(type = "number")]
    pub locked_periods: i64,
}

/// `GET /system/metrics`: the operations screen's live numbers.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Metrics {
    #[ts(type = "number")]
    pub database_latency_ms: u64,
    #[ts(type = "number")]
    pub uptime_secs: u64,
    #[ts(type = "number")]
    pub users: i64,
    #[ts(type = "number")]
    pub open_orders: i64,
    #[ts(type = "number")]
    pub authorized_devices: i64,
    pub devices: MetricsDevices,
    #[ts(type = "number")]
    pub active_sessions: i64,
    pub version: String,
    #[ts(type = "number")]
    pub schema_version: i64,
    #[ts(type = "number")]
    pub database_size_bytes: i64,
    #[ts(type = "number")]
    pub database_connections: i64,
    #[ts(type = "number")]
    pub ws_connections: usize,
    pub backups: MetricsBackups,
    pub print_jobs: MetricsPrintJobs,
    pub ledger: MetricsLedger,
    /// `null` when the host snapshot could not be taken.
    pub host: Option<HostSnapshot>,
}
