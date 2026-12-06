//! General ledger — double-entry journal (spec §9 finance).
//!
//! Design (decision D-16, documented in docs/DECISIONS.md):
//! - The chart of accounts is seeded with the conservative baseline that the
//!   implemented flows need; adding accounts is allowed, editing system
//!   accounts is not.
//! - Every posting is balanced. Unbalanced manual entries are refused with
//!   HTTP 422 and the exact difference, and the stored sum is re-verified
//!   inside the same transaction before commit.
//! - Generated entries are linked to their source document (`payment`,
//!   `invoice`, `purchase_receipt`) and carry the acting user; a unique index
//!   makes duplicate posting of the same source impossible.
//! - Locked accounting periods accept no postings at all — manual, generated
//!   or reversal.
//! - Corrections are reversals only; a posted entry is never edited.
//!
//! Cost of goods sold is intentionally not posted: the system has no inventory
//! valuation policy (D-12 is "last receipt" for reference only), so inventing
//! COGS would be a new accounting policy rather than an implementation detail.
//!
//! The domain is split by responsibility: `coa` (chart of accounts),
//! `posting` (balanced-entry primitives + automatic postings), `journal`
//! (manual entries and reversals), `trial_balance` (the report) and `periods`
//! (locking). Every public item is re-exported here, so the surface stays
//! `crate::ledger::post_payment`, `crate::ledger::Line`, … exactly as before.

pub mod coa;
pub mod journal;
pub mod periods;
pub mod posting;
pub mod trial_balance;
pub mod wire;

pub use coa::*;
pub use posting::*;

use axum::routing::{delete, get, post};
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/ledger/accounts",
            get(coa::list_accounts).post(coa::create_account),
        )
        .route(
            "/ledger/entries",
            get(journal::list_entries).post(journal::create_entry),
        )
        .route("/ledger/entries/{id}/reverse", post(journal::reverse))
        .route("/ledger/trial-balance", get(trial_balance::trial_balance))
        .route("/ledger/periods", get(periods::list_periods))
        .route("/ledger/periods/{period}/lock", post(periods::lock_period))
        .route("/ledger/periods/{period}", delete(periods::unlock_period))
}
