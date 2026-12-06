//! Print job spool (Phase 4).
//!
//! The server builds the ESC/POS payload, records the job, and — when
//! `ROS_PRINTER_HOST` is configured — attempts a direct LAN send (port 9100,
//! the de-facto ESC/POS standard). Without a configured printer the job
//! stays `pending` so a print agent on the LAN can claim it.
//!
//! One queue, one claim (ROS-PRINT-001): `pending | retrying → claimed →
//! sending → sent | failed | retrying`. Both the direct sender and every LAN
//! agent lease jobs with `FOR UPDATE SKIP LOCKED`, so the same job cannot be
//! executed twice. A dead worker's lease expires and the job is reclaimable.
//! `sent` means the bytes were delivered to the socket — never that paper
//! physically printed.
//!
//! - [`escpos`] — ESC/POS byte builders (receipt, kitchen ticket, report).
//! - `payloads` — server-computed receipt and ticket payloads (SQL → bytes).
//! - `spool` — leasing (`claim`/`claim_one`), release and the direct sender.
//! - `enqueue` — spool a job and attempt the direct send.
//! - `handlers` — the HTTP surface: list/raw/mark/reprint/cancel/retry/claim.

pub mod escpos;
pub mod wire;

mod enqueue;
mod handlers;
mod payloads;
mod spool;

pub use enqueue::{enqueue, enqueue_kitchen, enqueue_receipt};
pub use spool::{claim, ClaimedJob};

use axum::routing::{get, post};
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/print/jobs",
            post(handlers::create_job).get(handlers::list_jobs),
        )
        .route("/print/jobs/claim", post(handlers::claim_jobs))
        .route("/print/jobs/{id}/raw", get(handlers::raw_job))
        .route("/print/jobs/{id}/mark", post(handlers::mark_job))
        .route("/print/jobs/{id}/reprint", post(handlers::reprint))
        .route("/print/jobs/{id}/cancel", post(handlers::cancel_job))
        .route("/print/jobs/{id}/retry", post(handlers::retry_job))
}
