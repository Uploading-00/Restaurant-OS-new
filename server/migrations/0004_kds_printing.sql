-- ===========================================================================
-- Migration 0004 — Phase 4: Kitchen Display System (KDS) & ESC/POS printing
-- ---------------------------------------------------------------------------
-- KDS: stations assign products to preparation areas; submitting an order
-- (or re-firing items added afterwards, D-2) snapshots the affected items
-- into per-station tickets. Ticket items reference order items one-to-one,
-- so a line can only be fired once.
--
-- Printing: a spool of ESC/POS jobs. The server builds the payload, tries a
-- direct LAN printer (TCP 9100) when ROS_PRINTER_HOST is configured, and
-- always records the job so a print agent (or manual reprint) can fetch the
-- raw bytes via /print/jobs/{id}/raw.
-- ===========================================================================

-- ---------------------------------------------------------------- stations --
CREATE TABLE kds_stations (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name          TEXT NOT NULL UNIQUE,
    display_order INTEGER NOT NULL DEFAULT 0,
    is_active     BOOLEAN NOT NULL DEFAULT TRUE,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO kds_stations (name, display_order) VALUES ('Main', 0)
ON CONFLICT (name) DO NOTHING;

ALTER TABLE products
    ADD COLUMN kds_station_id UUID REFERENCES kds_stations (id) ON DELETE SET NULL;

-- ---------------------------------------------------------------- tickets --
CREATE SEQUENCE kds_ticket_number_seq START 1;

CREATE TABLE kds_tickets (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    ticket_number BIGINT NOT NULL DEFAULT nextval('kds_ticket_number_seq'),
    order_id      UUID NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    station_id    UUID NOT NULL REFERENCES kds_stations (id) ON DELETE RESTRICT,
    status        TEXT NOT NULL DEFAULT 'pending'
                  CHECK (status IN ('pending', 'cooking', 'ready', 'void')),
    sent_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    ready_at      TIMESTAMPTZ,
    recalled_at   TIMESTAMPTZ,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX kds_ticket_number_idx ON kds_tickets (ticket_number);
CREATE INDEX kds_tickets_station_idx ON kds_tickets (station_id, status, sent_at);
CREATE INDEX kds_tickets_order_idx ON kds_tickets (order_id);

ALTER SEQUENCE kds_ticket_number_seq OWNED BY kds_tickets.ticket_number;

CREATE TABLE kds_ticket_items (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    ticket_id     UUID NOT NULL REFERENCES kds_tickets (id) ON DELETE CASCADE,
    order_item_id UUID NOT NULL REFERENCES order_items (id) ON DELETE CASCADE,
    product_name  TEXT NOT NULL, -- snapshot at fire time
    quantity      INTEGER NOT NULL CHECK (quantity > 0),
    notes         TEXT,
    status        TEXT NOT NULL DEFAULT 'pending'
                  CHECK (status IN ('pending', 'cooking', 'done', 'void')),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- An order item is fired to the kitchen exactly once.
CREATE UNIQUE INDEX kds_ticket_items_order_item_idx ON kds_ticket_items (order_item_id);
CREATE INDEX kds_ticket_items_ticket_idx ON kds_ticket_items (ticket_id);

-- ---------------------------------------------------------------- printing --
CREATE TABLE print_jobs (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    kind       TEXT NOT NULL CHECK (kind IN ('receipt', 'kitchen_ticket', 'x_report', 'z_report')),
    order_id   UUID REFERENCES orders (id) ON DELETE SET NULL,
    invoice_id UUID REFERENCES invoices (id) ON DELETE SET NULL,
    status     TEXT NOT NULL DEFAULT 'pending'
               CHECK (status IN ('pending', 'sent', 'failed', 'printed')),
    attempts   INTEGER NOT NULL DEFAULT 0,
    error      TEXT,
    printer    TEXT,
    -- ESC/POS bytes, base64-encoded so rows remain transport-safe in JSON.
    payload    TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    sent_at    TIMESTAMPTZ
);

CREATE INDEX print_jobs_status_idx ON print_jobs (status, created_at DESC);
CREATE INDEX print_jobs_invoice_idx ON print_jobs (invoice_id);

-- ------------------------------------------------------------ permissions --
INSERT INTO permissions (code, module, action, description) VALUES
    ('kds.view',      'kds',       'view',   'View kitchen tickets'),
    ('kds.manage',    'kds',       'manage', 'Bump / recall kitchen tickets'),
    ('printing.view', 'printing',  'view',   'View print jobs'),
    ('printing.print','printing',  'print',  'Create print jobs and reprint receipts')
ON CONFLICT (code) DO NOTHING;

-- Kitchen Staff: full KDS access (Phase 4 replaces the orders.view-only grant)
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Kitchen Staff' AND p.code IN ('kds.view', 'kds.manage')
ON CONFLICT DO NOTHING;

-- Owner / Administrator already receive every permission (bound in 0002).
-- Cashier can print receipts; Manager can view KDS and print.
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE (r.name = 'Cashier' AND p.code IN ('printing.print'))
   OR (r.name = 'Manager'  AND p.code IN ('kds.view', 'printing.print'))
ON CONFLICT DO NOTHING;

-- Owner and Administrator always hold every permission (bindings are
-- refreshed here because 0002 ran before these permissions existed).
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name IN ('Owner', 'Administrator')
ON CONFLICT DO NOTHING;
