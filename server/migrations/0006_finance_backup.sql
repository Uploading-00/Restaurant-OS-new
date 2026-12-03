-- ===========================================================================
-- Migration 0006 — Phase 6: Financial close (X/Z reports) & backups
-- ---------------------------------------------------------------------------
-- Z semantics (decision D-13): a Z report snapshots every non-void payment
-- received AFTER the previous Z's close (or the first payment ever, when no
-- Z exists yet), stores the snapshot with a sequential Z number, and closes
-- the window. X = the same aggregation computed live against the OPEN
-- window — it never resets or persists anything.
--
-- Refunds (invoice cancellation → voided payments) are excluded from sales
-- totals and summed into `refunds_total` by voided_at inside the window.
--
-- Backups: server-produced pg_dump archives registered in `backups` with
-- size/sha256 so the admin can download or delete them; restore is a plain
-- `psql`/`pg_restore` of the file (documented in README).
-- ===========================================================================

-- ------------------------------------------------------------- Z reports --
CREATE SEQUENCE z_number_seq START 1;

CREATE TABLE z_reports (
    id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    z_number          BIGINT NOT NULL DEFAULT nextval('z_number_seq'),
    business_date     DATE NOT NULL, -- settings.timezone local date at close time
    window_started_at TIMESTAMPTZ NOT NULL,
    window_closed_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    currency          CHAR(3) NOT NULL DEFAULT 'SAR',
    gross_sales       NUMERIC(14, 2) NOT NULL DEFAULT 0 CHECK (gross_sales >= 0),
    discount_total    NUMERIC(14, 2) NOT NULL DEFAULT 0 CHECK (discount_total >= 0),
    tax_total         NUMERIC(14, 2) NOT NULL DEFAULT 0 CHECK (tax_total >= 0),
    net_sales         NUMERIC(14, 2) NOT NULL DEFAULT 0 CHECK (net_sales >= 0),
    refunds_total     NUMERIC(14, 2) NOT NULL DEFAULT 0 CHECK (refunds_total >= 0),
    cash_expected     NUMERIC(14, 2) NOT NULL DEFAULT 0,
    orders_count      INTEGER NOT NULL DEFAULT 0,
    invoices_count    INTEGER NOT NULL DEFAULT 0,
    invoice_from      BIGINT,
    invoice_to        BIGINT,
    payments_by_method JSONB NOT NULL DEFAULT '{}'::jsonb,
    generated_by      UUID NOT NULL REFERENCES users (id),
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX z_number_idx ON z_reports (z_number);
CREATE INDEX z_reports_date_idx ON z_reports (business_date DESC);

ALTER SEQUENCE z_number_seq OWNED BY z_reports.z_number;

-- ---------------------------------------------------------------- backups --
CREATE TABLE backups (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    filename    TEXT NOT NULL UNIQUE,
    size_bytes  BIGINT NOT NULL,
    sha256      TEXT NOT NULL,
    kind        TEXT NOT NULL DEFAULT 'manual' CHECK (kind IN ('manual', 'scheduled')),
    status      TEXT NOT NULL DEFAULT 'completed' CHECK (status IN ('completed', 'failed')),
    error       TEXT,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    created_by  UUID REFERENCES users (id),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX backups_created_idx ON backups (created_at DESC);

-- ------------------------------------------------------------ permissions --
INSERT INTO permissions (code, module, action, description) VALUES
    ('reports.manage', 'reports', 'manage', 'Close the day (generate Z report)'),
    ('system.backup',  'system',  'backup', 'Create, download and delete backups')
ON CONFLICT (code) DO NOTHING;

-- Accountant: X/Z close duties
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Accountant' AND p.code IN ('reports.manage')
ON CONFLICT DO NOTHING;

-- Manager can close the day too
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Manager' AND p.code IN ('reports.manage')
ON CONFLICT DO NOTHING;

-- Owner and Administrator always hold every permission (bindings are
-- refreshed here because 0002 ran before these permissions existed).
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name IN ('Owner', 'Administrator')
ON CONFLICT DO NOTHING;
