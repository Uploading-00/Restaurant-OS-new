//! General-ledger wire types, exported to `packages/types/src/generated/` by
//! ts-rs: the chart of accounts, journal entries, the trial balance and the
//! locked periods.
//!
//! Money travels as the two-decimal string the handlers have always sent
//! (`posting::money`).

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

/// Account class. Mirrors the `ledger_accounts.type` CHECK constraint, so
/// decoding can never see a value outside this set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum LedgerAccountType {
    Asset,
    Liability,
    Equity,
    Revenue,
    Expense,
}

/// What produced a journal entry. Mirrors the `ledger_entries.source_type`
/// CHECK constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, TS)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub enum LedgerEntrySourceType {
    Payment,
    Invoice,
    PurchaseReceipt,
    Manual,
    Reversal,
}

/// An account as `GET /ledger/accounts` lists it, with its posted totals and
/// natural-sign balance.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct LedgerAccount {
    pub id: Uuid,
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    #[serde(rename = "type")]
    pub account_type: LedgerAccountType,
    pub is_system: bool,
    pub is_active: bool,
    pub total_debit: String,
    pub total_credit: String,
    pub balance: String,
}

/// One side of a posted entry.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct JournalLine {
    pub account_code: String,
    pub account_name: String,
    pub debit: String,
    pub credit: String,
}

/// A journal entry as `GET /ledger/entries` returns it: the header plus lines.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct JournalEntry {
    pub id: Uuid,
    #[ts(type = "number")]
    pub entry_number: i64,
    pub entry_date: NaiveDate,
    pub memo: String,
    pub source_type: LedgerEntrySourceType,
    pub source_id: Option<Uuid>,
    pub posted_by: Option<Uuid>,
    pub posted_by_name: Option<String>,
    pub lines: Vec<JournalLine>,
}

/// One account line of the trial balance.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct TrialBalanceRow {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    #[serde(rename = "type")]
    pub account_type: LedgerAccountType,
    pub debit: String,
    pub credit: String,
    pub balance: String,
}

/// `GET /ledger/trial-balance` for a local date range.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct TrialBalance {
    pub from: String,
    pub to: String,
    pub currency: String,
    pub items: Vec<TrialBalanceRow>,
    pub debit_total: String,
    pub credit_total: String,
    pub balanced: bool,
}

/// A locked accounting period (`YYYY-MM`).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct LedgerPeriod {
    pub period: String,
    pub locked_at: DateTime<Utc>,
    pub locked_by_name: Option<String>,
    pub notes: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Postgres, Type, TypeInfo};

    /// Both enums decode from plain TEXT columns.
    #[test]
    fn ledger_enums_read_as_text() {
        assert_eq!(
            <LedgerAccountType as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
        assert_eq!(
            <LedgerEntrySourceType as Type<Postgres>>::type_info().name(),
            "TEXT"
        );
    }
}
