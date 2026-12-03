-- ===========================================================================
-- Migration 0009 — Phase 9: scheduled backups, retention, destinations and
-- verified restore drills
-- ---------------------------------------------------------------------------
-- Scope (REMAINING-WORK §2 "المرحلة 9"):
--   * backup_settings  — one row: is the schedule on, how often, and the
--     retention policy (count and/or age). Read by the in-process scheduler.
--   * backup_destinations — extra root directories a completed dump is copied
--     to (USB / NAS mounts). The primary directory stays ROS_BACKUP_DIR.
--   * backup_copies    — per-backup, per-destination copy result with the
--     digest actually written, so a copy is auditable.
--   * restore_drills   — a restore that was ACTUALLY performed and verified
--     against a scratch database. No row => no restore has ever been proven,
--     and the API reports exactly that.
--
-- Deliberately absent: a PITR claim. Point-in-time recovery needs WAL
-- archiving configured on PostgreSQL itself; this migration only records
-- drills so an operator can prove a recovery instead of asserting one.
-- ===========================================================================

CREATE TABLE backup_settings (
    id               BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (id),
    schedule_enabled BOOLEAN NOT NULL DEFAULT FALSE,
    interval_hours   INTEGER NOT NULL DEFAULT 24 CHECK (interval_hours BETWEEN 1 AND 168),
    -- 0 disables the corresponding retention rule; at least one rule must be
    -- active when the schedule is enabled (enforced by the service).
    retention_count  INTEGER NOT NULL DEFAULT 14 CHECK (retention_count BETWEEN 0 AND 365),
    retention_days   INTEGER NOT NULL DEFAULT 0 CHECK (retention_days BETWEEN 0 AND 3650),
    last_run_at      TIMESTAMPTZ,
    last_run_status  TEXT CHECK (last_run_status IN ('completed', 'failed')),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO backup_settings (id) VALUES (TRUE) ON CONFLICT (id) DO NOTHING;

CREATE TABLE backup_destinations (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    label         TEXT NOT NULL,
    path          TEXT NOT NULL UNIQUE,
    enabled       BOOLEAN NOT NULL DEFAULT TRUE,
    last_copy_at  TIMESTAMPTZ,
    last_error    TEXT,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE backup_copies (
    backup_id      UUID NOT NULL REFERENCES backups (id) ON DELETE CASCADE,
    destination_id UUID NOT NULL REFERENCES backup_destinations (id) ON DELETE CASCADE,
    status         TEXT NOT NULL CHECK (status IN ('copied', 'failed')),
    sha256         TEXT,
    error          TEXT,
    copied_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (backup_id, destination_id)
);

CREATE TABLE restore_drills (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    backup_id        UUID REFERENCES backups (id) ON DELETE SET NULL,
    status           TEXT NOT NULL CHECK (status IN ('passed', 'failed')),
    target_database  TEXT NOT NULL,
    schema_version   BIGINT,
    tables_checked   INTEGER NOT NULL DEFAULT 0,
    rows_checked     BIGINT NOT NULL DEFAULT 0,
    duration_ms      INTEGER NOT NULL DEFAULT 0,
    details          JSONB NOT NULL DEFAULT '{}'::jsonb,
    error            TEXT,
    performed_by     UUID REFERENCES users (id),
    notes            TEXT,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX restore_drills_created_idx ON restore_drills (created_at DESC);

-- Restore drills are an operational capability of the backup permission.
-- No new permission is invented: system.backup already covers the archive
-- lifecycle, and a drill reads a backup the caller can already download.
