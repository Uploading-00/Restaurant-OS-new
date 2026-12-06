//! Backup registry and lifecycle (Phase 6) + scheduling, retention,
//! destinations and verified restore drills (Phase 9).
//!
//! The server runs `pg_dump --format=plain` (restorable with plain `psql`)
//! into `ROS_BACKUP_DIR`, records the file with size/sha256, streams it back
//! for download and copies it to the configured extra destinations.
//!
//! Restoring happens in two shapes: `POST /system/backups/{id}/verify-restore`
//! proves an archive is restorable by staging it into a throw-away database
//! and dropping it again, and `POST /system/backups/{id}/restore` (C1) is the
//! guided live restore — checksum gate, mandatory safety dump, staged
//! validation, then an atomic rename swap with a guard copy kept, requiring
//! a server restart afterwards. Both are permission-gated and audited.
//!
//! PITR is deliberately NOT claimed. `/system/backups/pitr` reports what
//! PostgreSQL itself says (archive_mode, wal_level, archiver health) and
//! how many restore drills actually passed — an operator who has not run a
//! drill will not see a green "recoverable" story.

use sqlx::PgPool;
use uuid::Uuid;

use crate::audit::AuditActor;
use crate::config::Config;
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

/// Delete a backup's archive files everywhere they live: the primary copy in
/// the backup directory and every successful destination copy (each stored as
/// `<destination path>/<filename>`). File removal is best-effort — a missing
/// file must not block the registry row from going away; the copies and
/// drills rows cascade on the backup delete. Used by the API delete and by
/// retention pruning alike, so extra destinations cannot grow without bound.
pub(crate) async fn remove_backup_files(
    pool: &PgPool,
    config: &Config,
    backup_id: Uuid,
    filename: &str,
) {
    let _ = std::fs::remove_file(std::path::Path::new(&config.backup_dir).join(filename));
    let copies: Vec<(String,)> = sqlx::query_as(
        r#"
        SELECT d.path FROM backup_copies c
        JOIN backup_destinations d ON d.id = c.destination_id
        WHERE c.backup_id = $1 AND c.status = 'copied'
        "#,
    )
    .bind(backup_id)
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    for (dest_path,) in copies {
        let _ = std::fs::remove_file(std::path::Path::new(&dest_path).join(filename));
    }
}
