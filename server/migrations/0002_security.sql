-- 0002_security.sql — Phase 2: Security & Administration
-- Users, roles, permissions, sessions, devices, audit logs + seed catalog.

-- ---------------------------------------------------------------------------
-- Roles & permissions (central RBAC)
-- ---------------------------------------------------------------------------
CREATE TABLE roles (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name        TEXT NOT NULL UNIQUE,
    description TEXT,
    is_system   BOOLEAN NOT NULL DEFAULT FALSE, -- seeded roles cannot be deleted
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE permissions (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code        TEXT NOT NULL UNIQUE, -- e.g. orders.create
    module      TEXT NOT NULL,
    action      TEXT NOT NULL,
    description TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE role_permissions (
    role_id       UUID NOT NULL REFERENCES roles (id) ON DELETE CASCADE,
    permission_id UUID NOT NULL REFERENCES permissions (id) ON DELETE CASCADE,
    PRIMARY KEY (role_id, permission_id)
);

-- ---------------------------------------------------------------------------
-- Users
-- ---------------------------------------------------------------------------
CREATE TABLE users (
    id                     UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    username               TEXT NOT NULL,
    email                  TEXT,
    full_name              TEXT,
    password_hash          TEXT,           -- argon2id; NULL when PIN-only account
    pin_hash               TEXT,           -- argon2id hash of 4-6 digit PIN
    is_active              BOOLEAN NOT NULL DEFAULT TRUE,
    locale                 TEXT NOT NULL DEFAULT 'ar' CHECK (locale IN ('ar', 'en', 'fr')),
    must_change_password   BOOLEAN NOT NULL DEFAULT FALSE,
    failed_login_attempts  INTEGER NOT NULL DEFAULT 0,
    locked_until           TIMESTAMPTZ,
    last_login_at          TIMESTAMPTZ,
    created_at             TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at             TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at             TIMESTAMPTZ,    -- soft delete: order/invoice references survive
    CONSTRAINT users_username_format_check CHECK (username ~ '^[a-zA-Z0-9._-]{3,50}$')
);

CREATE UNIQUE INDEX users_username_unique_idx ON users (lower(username)) WHERE deleted_at IS NULL;

CREATE TABLE user_roles (
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role_id UUID NOT NULL REFERENCES roles (id) ON DELETE CASCADE,
    granted_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    granted_by UUID,
    PRIMARY KEY (user_id, role_id)
);

-- Per-user permission overrides: granted = TRUE adds, FALSE denies
CREATE TABLE user_permissions (
    user_id       UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    permission_id UUID NOT NULL REFERENCES permissions (id) ON DELETE CASCADE,
    granted       BOOLEAN NOT NULL,
    granted_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    granted_by    UUID,
    PRIMARY KEY (user_id, permission_id)
);

-- ---------------------------------------------------------------------------
-- Devices (desktop clients must be authorized before use on the LAN)
-- ---------------------------------------------------------------------------
CREATE TABLE devices (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name          TEXT NOT NULL,
    app_type      TEXT NOT NULL CHECK (app_type IN ('pos', 'kds', 'waiter', 'admin', 'reports', 'customer_display')),
    status        TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'authorized', 'revoked')),
    device_token_hash TEXT,               -- argon2id (bearer secret issued at registration)
    hardware_info JSONB,
    authorized_at TIMESTAMPTZ,
    authorized_by UUID REFERENCES users (id) ON DELETE SET NULL,
    last_seen_at  TIMESTAMPTZ,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX devices_status_idx ON devices (status);

-- ---------------------------------------------------------------------------
-- Sessions (refresh-token rotation; access tokens are stateless JWTs bound to sid)
-- ---------------------------------------------------------------------------
CREATE TABLE sessions (
    id                 UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id            UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    device_id          UUID REFERENCES devices (id) ON DELETE SET NULL,
    refresh_token_hash TEXT NOT NULL UNIQUE, -- sha256 hex of the opaque refresh token
    ip_address         TEXT,
    user_agent         TEXT,
    created_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at         TIMESTAMPTZ NOT NULL,
    last_seen_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    revoked_at         TIMESTAMPTZ,
    revoked_by         UUID,
    revoked_reason     TEXT
);

CREATE INDEX sessions_user_idx ON sessions (user_id, revoked_at);
CREATE INDEX sessions_active_idx ON sessions (expires_at) WHERE revoked_at IS NULL;

-- ---------------------------------------------------------------------------
-- Audit logs (accountability trail; security events recorded here with action prefix)
-- ---------------------------------------------------------------------------
CREATE TABLE audit_logs (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    user_id     UUID REFERENCES users (id) ON DELETE SET NULL,
    username    TEXT, -- snapshot: survives user deletion
    action      TEXT NOT NULL, -- e.g. auth.login.success, user.created, order.cancelled
    entity_type TEXT,
    entity_id   UUID,
    details     JSONB,
    ip_address  TEXT,
    request_id  UUID
);

CREATE INDEX audit_logs_occurred_idx ON audit_logs (occurred_at DESC);
CREATE INDEX audit_logs_user_idx ON audit_logs (user_id, occurred_at DESC);
CREATE INDEX audit_logs_action_idx ON audit_logs (action, occurred_at DESC);
CREATE INDEX audit_logs_entity_idx ON audit_logs (entity_type, entity_id);

-- ---------------------------------------------------------------------------
-- Seed: permission catalog (module.action)
-- ---------------------------------------------------------------------------
INSERT INTO permissions (code, module, action, description) VALUES
    ('users.view',              'users',      'view',     'View users'),
    ('users.manage',            'users',      'manage',   'Create, update, deactivate users'),
    ('roles.manage',            'roles',      'manage',   'Manage roles and permission assignment'),
    ('roles.view',              'roles',      'view',     'View roles and permissions'),
    ('devices.view',            'devices',    'view',     'View registered devices'),
    ('devices.manage',          'devices',    'manage',   'Authorize or revoke devices'),
    ('system.configuration',    'system',     'configuration', 'Change restaurant settings'),
    ('system.logs',             'system',     'logs',     'View system and audit logs'),
    ('products.view',           'products',   'view',     'View products and categories'),
    ('products.create',         'products',   'create',   'Create products'),
    ('products.edit',           'products',   'edit',     'Edit products'),
    ('products.delete',         'products',   'delete',   'Archive/delete products'),
    ('orders.view',             'orders',     'view',     'View orders and tables'),
    ('orders.create',           'orders',     'create',   'Open new orders'),
    ('orders.edit',             'orders',     'edit',     'Edit orders, transfer, split, merge'),
    ('orders.cancel',           'orders',     'cancel',   'Cancel orders'),
    ('orders.discount',         'orders',     'discount', 'Apply discounts'),
    ('orders.refund',           'orders',     'refund',   'Cancel invoices / refund payments'),
    ('payments.view',           'payments',   'view',     'View payments'),
    ('payments.create',         'payments',   'create',   'Record payments'),
    ('reports.view',            'reports',    'view',     'View reports (Phase 8)'),
    ('reports.export',          'reports',    'export',   'Export reports (Phase 8)')
ON CONFLICT (code) DO NOTHING;

-- ---------------------------------------------------------------------------
-- Seed: initial roles (examples per spec 8.2 — configurable, not immutable)
-- ---------------------------------------------------------------------------
INSERT INTO roles (name, description, is_system) VALUES
    ('Owner',             'Full access',                                   TRUE),
    ('Administrator',     'System administration',                         TRUE),
    ('Manager',           'Operations management',                         TRUE),
    ('Cashier',           'POS checkout and orders',                       TRUE),
    ('Waiter',            'Tables and order entry',                        TRUE),
    ('Kitchen Staff',     'Kitchen display (Phase 4)',                     TRUE),
    ('Accountant',        'Accounting and finance (Phase 6)',              TRUE),
    ('Inventory Manager', 'Inventory and purchasing (Phase 5)',            TRUE),
    ('HR Manager',        'Employees and payroll (Phase 7)',               TRUE)
ON CONFLICT (name) DO NOTHING;

-- Owner and Administrator: all permissions
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name IN ('Owner', 'Administrator')
ON CONFLICT DO NOTHING;

-- Manager: operations + visibility
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Manager' AND p.code IN (
    'users.view','roles.view','products.view','products.create','products.edit','orders.view','orders.create',
    'orders.edit','orders.cancel','orders.discount','orders.refund','payments.view','payments.create','reports.view')
ON CONFLICT DO NOTHING;

-- Cashier: POS day-to-day
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Cashier' AND p.code IN (
    'products.view','orders.view','orders.create','orders.edit','orders.cancel','payments.view','payments.create')
ON CONFLICT DO NOTHING;

-- Waiter: tables and order entry (no payments)
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Waiter' AND p.code IN (
    'products.view','orders.view','orders.create')
ON CONFLICT DO NOTHING;

-- Kitchen Staff: order visibility (KDS lands in Phase 4)
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Kitchen Staff' AND p.code IN ('orders.view')
ON CONFLICT DO NOTHING;

-- Accountant: financial visibility (accounting endpoints land in Phase 6)
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Accountant' AND p.code IN (
    'orders.view','payments.view','reports.view','reports.export')
ON CONFLICT DO NOTHING;

-- Inventory Manager: inventory endpoints land in Phase 5
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Inventory Manager' AND p.code IN ('products.view')
ON CONFLICT DO NOTHING;

-- HR Manager: HR endpoints land in Phase 7
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'HR Manager' AND p.code IN ('users.view')
ON CONFLICT DO NOTHING;
