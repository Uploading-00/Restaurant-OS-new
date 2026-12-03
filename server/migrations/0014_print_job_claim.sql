-- 0014_print_job_claim.sql
-- ROS-PRINT-001: one atomic claim for the direct sender, the LAN print agent
-- and the admin console, so the same job is never sent twice.
--
-- State machine:
--   pending ─┐
--   retrying ┴→ claimed → sending → sent | failed | retrying
-- A worker owns a job only while its lease is valid; a worker that dies
-- leaves the job reclaimable after `lease_expires_at`, and `sent` states
-- delivery to the socket, never physical printing.

ALTER TABLE print_jobs DROP CONSTRAINT IF EXISTS print_jobs_status_check;
ALTER TABLE print_jobs
    ADD CONSTRAINT print_jobs_status_check
    CHECK (status IN ('pending', 'retrying', 'claimed', 'sending',
                      'sent', 'printed', 'failed', 'cancelled'));

ALTER TABLE print_jobs
    ADD COLUMN IF NOT EXISTS claimed_by      TEXT,
    ADD COLUMN IF NOT EXISTS claimed_at      TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS lease_expires_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS dedupe_key      TEXT;

-- The spool is what agents claim: fresh, retryable, or abandoned claims.
CREATE INDEX IF NOT EXISTS print_jobs_claimable_idx
    ON print_jobs (created_at)
    WHERE status IN ('pending', 'retrying');

CREATE INDEX IF NOT EXISTS print_jobs_expired_lease_idx
    ON print_jobs (lease_expires_at)
    WHERE status = 'claimed';

-- One logical job per source document. A manual reprint is a new, explicit
-- request with no dedupe key, so it is never suppressed by this index.
CREATE UNIQUE INDEX IF NOT EXISTS print_jobs_dedupe_key_idx
    ON print_jobs (dedupe_key)
    WHERE dedupe_key IS NOT NULL;

COMMENT ON COLUMN print_jobs.claimed_by IS
    'Worker that holds the lease: direct-sender, lan-agent or a named agent.';
COMMENT ON COLUMN print_jobs.lease_expires_at IS
    'After this instant an unfinished claim is reclaimable by another worker.';
COMMENT ON COLUMN print_jobs.status IS
    'pending → claimed → sending → sent/failed/retrying; sent means the bytes reached the socket, not that paper physically printed.';
COMMENT ON COLUMN print_jobs.dedupe_key IS
    'Source-document idempotency key; a manual reprint has none.';
