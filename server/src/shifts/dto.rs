//! Shift wire types shared by the endpoints, exported to
//! `packages/types/src/generated/` by ts-rs.
//!
//! Money stays a preformatted two-decimal string, exactly what the handlers
//! have always sent (`f2`), so the JSON contract is unchanged.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

/// Drawer state of a shift. Mirrors the `shifts.status` CHECK constraint, so
/// decoding can never see a value outside this set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum ShiftStatus {
    Open,
    Closed,
}

/// Sales, refunds and drawer cash of one shift (live for an open shift).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ShiftTotals {
    pub gross_sales: String,
    pub discount_total: String,
    pub tax_total: String,
    pub net_sales: String,
    pub refunds_total: String,
    pub cash_expected: String,
    #[ts(type = "number")]
    pub orders_count: i64,
    #[ts(type = "number")]
    pub invoices_count: i64,
    pub payments_by_method: BTreeMap<String, String>,
}

/// A shift as `current`/`get`/`open`/`close` return it: the header plus its
/// live totals.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Shift {
    pub id: Uuid,
    #[ts(type = "number")]
    pub shift_number: i64,
    pub status: ShiftStatus,
    pub opened_by: Uuid,
    pub opened_by_name: String,
    pub closed_by: Option<Uuid>,
    pub closed_by_name: Option<String>,
    pub opened_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
    pub opening_float: String,
    pub expected_cash: Option<String>,
    pub counted_cash: Option<String>,
    pub variance: Option<String>,
    pub notes: Option<String>,
    pub closing_notes: Option<String>,
    pub totals: Option<ShiftTotals>,
}

/// A shift as the history list returns it: no notes/totals, and the cash
/// collected under it comes straight from the list query.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ShiftSummary {
    pub id: Uuid,
    #[ts(type = "number")]
    pub shift_number: i64,
    pub status: ShiftStatus,
    pub opened_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
    pub opening_float: String,
    pub expected_cash: Option<String>,
    pub counted_cash: Option<String>,
    pub variance: Option<String>,
    pub opened_by_name: String,
    pub closed_by_name: Option<String>,
    pub collected_total: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Postgres, Type, TypeInfo};

    /// The enum is decoded from the plain TEXT column, not a database enum type.
    #[test]
    fn shift_status_reads_as_text() {
        assert_eq!(
            <ShiftStatus as Type<Postgres>>::type_info().name(),
            "TEXT",
            "shifts.status is TEXT; a different type info would break decoding"
        );
    }
}
