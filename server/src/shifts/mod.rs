//! Shifts — cash-drawer sessions (Phase 7, spec 21.7).
//!
//! Shifts are OPTIONAL and independent from the financial X/Z window:
//! - An order/payment records the shift that was open when it happened
//!   (`shift_id`); when no shift is open the link stays NULL and nothing else
//!   changes (D-14). A single shift can be open at a time.
//! - Closing a shift reconciles the cash drawer for THAT shift only. It never
//!   resets payments, never generates a Z, and the Z window is untouched
//!   (D-15). X/Z remain window-based per D-13.
//!
//! Cash reconciliation mirrors the drawer:
//!   cash expected = opening float + cash payments received under this shift
//!                 − cash refunds issued while this shift was open.
//! The float belongs in the comparison: a count is of the whole drawer, not
//! just of the day's takings.
//! Sales aggregates cover completed payments attributed to the shift.
//!
//! Split by responsibility: `dto` (the wire types, exported to
//! `packages/types`), `totals` (the aggregation), `record` (loading and the
//! payload) and `api` (the endpoints). Routes are unchanged.

pub mod api;
pub mod dto;
pub mod record;
pub mod totals;

use axum::routing::{get, post};
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/shifts", get(api::list_shifts))
        .route("/shifts/current", get(api::current_shift))
        .route("/shifts/open", post(api::open_shift))
        .route("/shifts/{id}", get(api::get_shift))
        .route("/shifts/{id}/close", post(api::close_shift))
}
