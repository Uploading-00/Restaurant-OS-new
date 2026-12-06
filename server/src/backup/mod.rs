//! Backup registry and lifecycle (Phase 6) + scheduling, retention,
//! destinations and verified restore drills (Phase 9).
//!
//! The server runs `pg_dump --format=plain` (restorable with plain `psql`)
//! into `ROS_BACKUP_DIR`, records the file with size/sha256, streams it back
//! for download and copies it to the configured extra destinations.
//!
//! Restore is never an API action: restoring into the live database must stay
//! a deliberate, offline operator step (docs/OPERATIONS.md §5). What the API
//! *can* do is prove that an archive is restorable: `POST
//! /system/backups/{id}/verify-restore` restores the dump into a throw-away
//! database with `psql`, checks the schema version and row counts, drops the
//! scratch database and records the outcome in `restore_drills`.
//!
//! PITR is deliberately NOT claimed. `/system/backups/pitr-status` reports
//! what PostgreSQL itself says (archive_mode, wal_level, archiver health) and
//! how many restore drills actually passed — an operator who has not run a
//! drill will not see a green "recoverable" story.

use crate::audit::AuditActor;
use crate::rbac::middleware::AuthContext;

pub mod api;
pub mod create;
pub mod pitr;
pub mod restore;
pub mod retention;
pub mod wire;

/// Route table lives with its handlers; re-exported so `lib.rs` keeps calling
/// `backup::router()` exactly as before.
pub use api::router;

// Public surface kept path-for-path: `backup::create_dump`, `backup::DumpResult`,
// `backup::prune_backups` and `backup::scheduler_loop` are called from outside
// this module tree exactly as before the split.
pub use create::{create_dump, DumpResult};
pub use retention::{prune_backups, scheduler_loop};

fn actor(auth: &AuthContext) -> AuditActor {
    AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    }
}
