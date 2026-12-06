//! System wire types, exported to `packages/types/src/generated/` by ts-rs.

use serde::Serialize;
use ts_rs::TS;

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
