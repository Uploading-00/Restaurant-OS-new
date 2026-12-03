-- 0011_print_job_lifecycle.sql
-- Full print-job lifecycle (D-20/6): a job can now be retried after a
-- transient failure ('retrying') and cancelled before it reaches the printer,
-- and every job records who requested it, which station it belongs to and
-- when it was actually printed.

ALTER TABLE print_jobs DROP CONSTRAINT IF EXISTS print_jobs_status_check;
ALTER TABLE print_jobs
    ADD CONSTRAINT print_jobs_status_check
    CHECK (status IN ('pending', 'retrying', 'sent', 'printed', 'failed', 'cancelled'));

ALTER TABLE print_jobs
    ADD COLUMN IF NOT EXISTS station_id UUID REFERENCES kds_stations (id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS requested_by UUID REFERENCES users (id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS printed_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS cancelled_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS cancelled_by UUID REFERENCES users (id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS updated_at TIMESTAMPTZ NOT NULL DEFAULT now();

-- The spool (pending + retrying) is what a print agent polls continuously.
CREATE INDEX IF NOT EXISTS print_jobs_spool_idx
    ON print_jobs (created_at)
    WHERE status IN ('pending', 'retrying');

CREATE INDEX IF NOT EXISTS print_jobs_station_idx ON print_jobs (station_id, created_at DESC);

-- Printers may retry a transient failure automatically; a job that succeeded
-- on an earlier attempt keeps a non-null sent_at.
COMMENT ON COLUMN print_jobs.attempts IS
    'Direct-send / agent attempts; three consecutive failures mark the job failed.';
