-- ===========================================================================
-- Migration 0010 — Financial integrity, device/session hardening & report indexes
-- ---------------------------------------------------------------------------
-- Resolves the audit findings F-01, F-07, F-08, F-10, F-12, F-15, F-16,
-- F-24, F-29, F-30, F-31 and F-32 (see reports/02-db-finance-rbac.md).
--
-- Tax model: `net_total` is the taxable base (total - tax). This definition
-- is correct for BOTH models:
--   exclusive: total = (subtotal - discount) + tax  => net_total = subtotal - discount
--   inclusive: total = subtotal - discount          => net_total = total - tax
-- The single invariant `total = net_total + tax_total` replaces the old
-- exclusive-only `total = subtotal - discount_total + tax_total`.
-- ===========================================================================

-- ------------------------------------------------------- orders.net_total --
ALTER TABLE orders
    ADD COLUMN IF NOT EXISTS net_total NUMERIC(12, 2) NOT NULL DEFAULT 0
        CHECK (net_total >= 0);

UPDATE orders SET net_total = GREATEST(total - tax_total, 0)
WHERE net_total = 0 AND total <> 0;

ALTER TABLE orders DROP CONSTRAINT IF EXISTS orders_totals_check;
ALTER TABLE orders
    ADD CONSTRAINT orders_totals_check CHECK (total = net_total + tax_total);

-- A settled order can never owe less than it has been paid. NOT VALID keeps
-- historical rows (pre-fix data) intact while enforcing every new write.
ALTER TABLE orders
    DROP CONSTRAINT IF EXISTS orders_paid_within_total_check;
ALTER TABLE orders
    ADD CONSTRAINT orders_paid_within_total_check CHECK (paid_total <= total) NOT VALID;

-- Money is stored at scale 2; reject sub-cent precision at the storage layer.
ALTER TABLE payments
    DROP CONSTRAINT IF EXISTS payments_amount_scale_check;
ALTER TABLE payments
    ADD CONSTRAINT payments_amount_scale_check CHECK (amount = round(amount, 2)) NOT VALID;

-- Currencies must exist in the catalog (F-07). NOT VALID for legacy rows.
ALTER TABLE orders
    DROP CONSTRAINT IF EXISTS orders_currency_fk;
ALTER TABLE orders
    ADD CONSTRAINT orders_currency_fk FOREIGN KEY (currency) REFERENCES currencies (code) NOT VALID;
ALTER TABLE payments
    DROP CONSTRAINT IF EXISTS payments_currency_fk;
ALTER TABLE payments
    ADD CONSTRAINT payments_currency_fk FOREIGN KEY (currency) REFERENCES currencies (code) NOT VALID;
ALTER TABLE invoices
    DROP CONSTRAINT IF EXISTS invoices_currency_fk;
ALTER TABLE invoices
    ADD CONSTRAINT invoices_currency_fk FOREIGN KEY (currency) REFERENCES currencies (code) NOT VALID;

-- ---------------------------------------------------------- report indexes --
-- Monthly/Z aggregation scans payments by status over a time window and
-- order_items by (order, status). Neither was indexed (F-12).
CREATE INDEX IF NOT EXISTS payments_status_received_idx ON payments (status, received_at);
CREATE INDEX IF NOT EXISTS order_items_order_status_idx ON order_items (order_id, status);
CREATE INDEX IF NOT EXISTS order_items_live_idx ON order_items (order_id) WHERE status <> 'void';

-- ------------------------------------------------------ users: email & PIN --
-- Empty strings are not identities; normalize before adding the unique index.
UPDATE users SET email = NULL WHERE email IS NOT NULL AND btrim(email) = '';
CREATE UNIQUE INDEX IF NOT EXISTS users_email_unique_idx
    ON users (lower(email)) WHERE email IS NOT NULL AND deleted_at IS NULL;

-- PIN lockout is independent from password lockout (F-28): knowing a
-- username must not let an attacker lock the password login via wrong PINs.
ALTER TABLE users ADD COLUMN IF NOT EXISTS failed_pin_attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE users ADD COLUMN IF NOT EXISTS pin_locked_until TIMESTAMPTZ;

-- ------------------------------------------------------------- devices -----
ALTER TABLE devices ADD COLUMN IF NOT EXISTS revoked_at TIMESTAMPTZ;
ALTER TABLE devices ADD COLUMN IF NOT EXISTS revoked_by UUID REFERENCES users (id) ON DELETE SET NULL;
CREATE UNIQUE INDEX IF NOT EXISTS devices_token_unique_idx
    ON devices (device_token_hash) WHERE device_token_hash IS NOT NULL;

-- ------------------------------------------------------------ sessions -----
-- Absolute session lifetime (rotation must not extend a session forever) and
-- a token family id so refresh-token reuse can revoke the whole family.
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS absolute_expires_at TIMESTAMPTZ;
UPDATE sessions SET absolute_expires_at = expires_at WHERE absolute_expires_at IS NULL;
ALTER TABLE sessions ALTER COLUMN absolute_expires_at SET NOT NULL;
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS token_family_id UUID;
ALTER TABLE sessions ALTER COLUMN token_family_id SET DEFAULT gen_random_uuid();
UPDATE sessions SET token_family_id = id WHERE token_family_id IS NULL;
ALTER TABLE sessions ALTER COLUMN token_family_id SET NOT NULL;

-- ---------------------------------------------------------- audit trail ----
-- Every financial action must prove which device/session performed it.
ALTER TABLE audit_logs ADD COLUMN IF NOT EXISTS device_id UUID REFERENCES devices (id) ON DELETE SET NULL;
ALTER TABLE audit_logs ADD COLUMN IF NOT EXISTS session_id UUID REFERENCES sessions (id) ON DELETE SET NULL;
CREATE INDEX IF NOT EXISTS audit_logs_session_idx ON audit_logs (session_id, occurred_at DESC);

-- ----------------------------------------------- installation lifecycle ----
-- Once this is set, the device gate NEVER auto-authorized a new device again
-- (F-24). A missing authorized device becomes an explicit admin re-authorize.
ALTER TABLE restaurant_settings ADD COLUMN IF NOT EXISTS install_initialized_at TIMESTAMPTZ;
UPDATE restaurant_settings
SET install_initialized_at = now()
WHERE install_initialized_at IS NULL
  AND EXISTS (SELECT 1 FROM devices WHERE status = 'authorized');

ALTER TABLE invoice_sequences
    DROP CONSTRAINT IF EXISTS invoice_sequences_last_number_check;
ALTER TABLE invoice_sequences
    ADD CONSTRAINT invoice_sequences_last_number_check CHECK (last_number >= 0) NOT VALID;

-- ------------------------------------------------------- permissions -------
INSERT INTO permissions (code, module, action, description) VALUES
    ('orders.void', 'orders', 'void', 'Void an item that was already sent to the kitchen')
ON CONFLICT (code) DO NOTHING;

INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name IN ('Owner', 'Administrator', 'Manager') AND p.code = 'orders.void'
ON CONFLICT DO NOTHING;

-- Manager can read operational/audit logs (F-37.2).
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Manager' AND p.code = 'system.logs'
ON CONFLICT DO NOTHING;

-- Accountant owns refunds/corrections (F-37.3).
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Accountant' AND p.code = 'orders.refund'
ON CONFLICT DO NOTHING;

COMMENT ON COLUMN orders.net_total IS 'Taxable base: total - tax_total (works for inclusive and exclusive tax models)';
COMMENT ON COLUMN z_reports.net_sales IS 'Net sales = gross_sales - tax_total (revenue excluding VAT)';
COMMENT ON COLUMN z_reports.invoice_from IS 'Lowest invoice sequence number in the window (not order_number)';
COMMENT ON COLUMN z_reports.invoice_to IS 'Highest invoice sequence number in the window (not order_number)';
