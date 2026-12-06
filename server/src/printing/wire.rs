//! Printing wire types, exported to `packages/types/src/generated/` by ts-rs:
//! the print spool as the console lists it and the leases a print agent claims.

use chrono::{DateTime, Utc};
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

/// What a spool job prints. Mirrors the `print_jobs.kind` CHECK constraint
/// (migration 0004), so decoding can never see an unknown document kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum PrintJobKind {
    Receipt,
    KitchenTicket,
    XReport,
    ZReport,
}

/// Spool state. Mirrors migration 0014's `print_jobs_status_check` exactly:
/// claim/send are transient lease states a row can legitimately carry, and
/// `sent` means the bytes reached the socket — never that paper printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum PrintJobStatus {
    Pending,
    Retrying,
    Claimed,
    Sending,
    Sent,
    Printed,
    Failed,
    Cancelled,
}

/// A print job as `GET /print/jobs` lists it (no payload bytes).
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PrintJob {
    pub id: Uuid,
    pub kind: PrintJobKind,
    pub order_id: Option<Uuid>,
    pub invoice_id: Option<Uuid>,
    pub station_id: Option<Uuid>,
    pub requested_by: Option<Uuid>,
    pub status: PrintJobStatus,
    pub attempts: i32,
    pub error: Option<String>,
    pub printer: Option<String>,
    pub created_at: DateTime<Utc>,
    pub sent_at: Option<DateTime<Utc>>,
    pub printed_at: Option<DateTime<Utc>>,
    pub cancelled_at: Option<DateTime<Utc>>,
    pub claimed_by: Option<String>,
    pub claimed_at: Option<DateTime<Utc>>,
    pub lease_expires_at: Option<DateTime<Utc>>,
}

/// One leased job handed to a print agent; `payload` is the base64 ESC/POS
/// byte stream.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PrintJobLease {
    pub id: Uuid,
    pub kind: PrintJobKind,
    pub payload: String,
    pub lease_expires_at: DateTime<Utc>,
}

/// `POST /print/jobs/claim`: the worker name plus the jobs it now owns.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct PrintJobClaim {
    pub worker: String,
    pub items: Vec<PrintJobLease>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Postgres, Type, TypeInfo};

    /// Both enums decode from plain TEXT columns, not database enum types.
    #[test]
    fn print_job_enums_read_as_text() {
        assert_eq!(<PrintJobKind as Type<Postgres>>::type_info().name(), "TEXT");
        assert_eq!(
            <PrintJobStatus as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
    }
}
