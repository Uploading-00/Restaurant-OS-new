-- ===========================================================================
-- Migration 0007 — Phase 7: Employees, customers & shifts
-- ---------------------------------------------------------------------------
-- Scope (spec 21.7):
--   * employees — HR records that MAY be linked to a login account; the login
--     identity itself stays in `users` (auth data is never duplicated here).
--   * shifts — a cash-drawer session. Orders and payments carry `shift_id` so
--     reports can be grouped per shift. Shifts are OPTIONAL and independent
--     from the X/Z window (D-14/D-15): no automatic shift is opened, and a Z
--     close neither opens nor closes a shift.
--   * customers — a basic profile (name/phone/notes) only. Loyalty points are
--     explicitly out of scope (spec 24) and no points column exists.
-- ===========================================================================

-- ------------------------------------------------------------- employees --
CREATE SEQUENCE employee_number_seq START 1001;

CREATE TABLE employees (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    employee_number  BIGINT NOT NULL DEFAULT nextval('employee_number_seq'),
    full_name        TEXT NOT NULL,
    phone            TEXT,
    email            TEXT,
    position         TEXT,             -- job title, free text (spec has no catalog)
    hire_date        DATE,
    user_id          UUID REFERENCES users (id) ON DELETE SET NULL, -- optional login link
    notes            TEXT,
    is_active        BOOLEAN NOT NULL DEFAULT TRUE,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at       TIMESTAMPTZ -- soft delete: history survives
);

CREATE UNIQUE INDEX employees_number_idx ON employees (employee_number);
-- One login account can back at most one employee record.
CREATE UNIQUE INDEX employees_user_unique_idx ON employees (user_id)
    WHERE user_id IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX employees_active_idx ON employees (is_active) WHERE deleted_at IS NULL;

ALTER SEQUENCE employee_number_seq OWNED BY employees.employee_number;

-- ------------------------------------------------------------- customers --
CREATE TABLE customers (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    full_name  TEXT NOT NULL,
    phone      TEXT,
    email      TEXT,
    notes      TEXT,
    is_active  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at TIMESTAMPTZ
);

-- Phone is the practical lookup key; NULL phones are allowed (walk-in profile).
CREATE UNIQUE INDEX customers_phone_unique_idx ON customers (lower(phone))
    WHERE phone IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX customers_name_idx ON customers (lower(full_name)) WHERE deleted_at IS NULL;

-- ---------------------------------------------------------------- shifts --
CREATE SEQUENCE shift_number_seq START 1;

CREATE TABLE shifts (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    shift_number   BIGINT NOT NULL DEFAULT nextval('shift_number_seq'),
    status         TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'closed')),
    opened_by      UUID NOT NULL REFERENCES users (id),
    closed_by      UUID REFERENCES users (id),
    opened_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    closed_at      TIMESTAMPTZ,
    opening_float  NUMERIC(12, 2) NOT NULL DEFAULT 0 CHECK (opening_float >= 0),
    expected_cash  NUMERIC(12, 2) CHECK (expected_cash IS NULL OR expected_cash >= 0),
    counted_cash   NUMERIC(12, 2) CHECK (counted_cash IS NULL OR counted_cash >= 0),
    variance       NUMERIC(12, 2),
    notes          TEXT,
    closing_notes  TEXT,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT shifts_closed_fields_check CHECK (
        (status = 'open' AND closed_at IS NULL AND counted_cash IS NULL)
        OR (status = 'closed' AND closed_at IS NOT NULL AND counted_cash IS NOT NULL)
    )
);

CREATE UNIQUE INDEX shifts_number_idx ON shifts (shift_number);
-- Conservative default (D-14): a single open drawer session at a time.
CREATE UNIQUE INDEX shifts_one_open_idx ON shifts ((status)) WHERE status = 'open';
CREATE INDEX shifts_opened_idx ON shifts (opened_at DESC);

ALTER SEQUENCE shift_number_seq OWNED BY shifts.shift_number;

-- ----------------------------------------------- shift attribution links --
ALTER TABLE orders ADD COLUMN shift_id UUID REFERENCES shifts (id) ON DELETE SET NULL;
ALTER TABLE payments ADD COLUMN shift_id UUID REFERENCES shifts (id) ON DELETE SET NULL;

CREATE INDEX orders_shift_idx ON orders (shift_id) WHERE shift_id IS NOT NULL;
CREATE INDEX payments_shift_idx ON payments (shift_id) WHERE shift_id IS NOT NULL;

-- ------------------------------------------------------------ permissions --
INSERT INTO permissions (code, module, action, description) VALUES
    ('employees.view',   'employees', 'view',   'View employees'),
    ('employees.manage', 'employees', 'manage', 'Create, update and deactivate employees'),
    ('customers.view',   'customers', 'view',   'View customer profiles'),
    ('customers.manage', 'customers', 'manage', 'Create, update and delete customer profiles'),
    ('shifts.view',      'shifts',    'view',   'View shifts and their reconciliation'),
    ('shifts.manage',    'shifts',    'manage', 'Open and close shifts')
ON CONFLICT (code) DO NOTHING;

-- HR Manager: the employee master file + visibility of shifts
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'HR Manager'
  AND p.code IN ('employees.view', 'employees.manage', 'shifts.view')
ON CONFLICT DO NOTHING;

-- Manager: staff visibility, shift control, customer file
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Manager'
  AND p.code IN ('employees.view', 'shifts.view', 'shifts.manage', 'customers.view', 'customers.manage')
ON CONFLICT DO NOTHING;

-- Cashier: runs the drawer and can maintain the customer file at the counter
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Cashier'
  AND p.code IN ('shifts.view', 'shifts.manage', 'customers.view', 'customers.manage')
ON CONFLICT DO NOTHING;

-- Waiter: can look up a customer, not edit the master file
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Waiter' AND p.code IN ('customers.view')
ON CONFLICT DO NOTHING;

-- Owner and Administrator always hold every permission.
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name IN ('Owner', 'Administrator')
ON CONFLICT DO NOTHING;
