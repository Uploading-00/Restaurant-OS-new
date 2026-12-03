-- ===========================================================================
-- Migration 0005 — Phase 5: Inventory & Purchasing
-- ---------------------------------------------------------------------------
-- Inventory: items measured in base units (g/kg/ml/l/pcs). `current_qty` is
-- the live balance; every change writes a `stock_movements` row (audit
-- ledger, spec: inventory skill). Signed convention: `in` > 0, `out` < 0,
-- `adjust` carries the signed delta from the counted reconciliation.
--
-- Consumption: completing an order deducts the linked ingredients
-- (product_ingredients × item quantity) in the same transaction as the
-- completion. Shortfall does NOT block service (decision D-11): the balance
-- may go negative and an `inventory.low_stock` event warns the UI.
--
-- Purchasing: suppliers + purchase orders with partial receiving; receiving
-- posts `in` movements and refreshes the item's last unit cost (D-12).
-- ===========================================================================

-- --------------------------------------------------------------- inventory --
CREATE TABLE inventory_items (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    sku           TEXT NOT NULL UNIQUE,
    name          TEXT NOT NULL,
    unit          TEXT NOT NULL CHECK (unit IN ('g', 'kg', 'ml', 'l', 'pcs')),
    current_qty   NUMERIC(14, 3) NOT NULL DEFAULT 0,
    reorder_level NUMERIC(14, 3) NOT NULL DEFAULT 0,
    cost_per_unit NUMERIC(12, 4) NOT NULL DEFAULT 0,
    is_active     BOOLEAN NOT NULL DEFAULT TRUE,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX inventory_items_name_idx ON inventory_items (name);

CREATE TABLE product_ingredients (
    product_id        UUID NOT NULL REFERENCES products (id) ON DELETE CASCADE,
    inventory_item_id UUID NOT NULL REFERENCES inventory_items (id) ON DELETE CASCADE,
    quantity          NUMERIC(12, 3) NOT NULL CHECK (quantity > 0),
    PRIMARY KEY (product_id, inventory_item_id)
);

CREATE TABLE stock_movements (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    inventory_item_id UUID NOT NULL REFERENCES inventory_items (id) ON DELETE CASCADE,
    direction        TEXT NOT NULL CHECK (direction IN ('in', 'out', 'adjust')),
    -- signed: in > 0, out < 0, adjust = signed delta
    quantity         NUMERIC(14, 3) NOT NULL CHECK (quantity <> 0),
    unit_cost        NUMERIC(12, 4),
    ref_type         TEXT NOT NULL
                     CHECK (ref_type IN ('purchase', 'order', 'manual', 'waste', 'recount')),
    ref_id           UUID,
    note             TEXT,
    user_id          UUID REFERENCES users (id),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX stock_movements_item_idx ON stock_movements (inventory_item_id, created_at DESC);
CREATE INDEX stock_movements_ref_idx ON stock_movements (ref_type, ref_id);

-- --------------------------------------------------------------- suppliers --
CREATE TABLE suppliers (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name       TEXT NOT NULL,
    phone      TEXT,
    email      TEXT,
    notes      TEXT,
    is_active  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- ---------------------------------------------------------- purchase orders --
CREATE SEQUENCE po_number_seq START 1;

CREATE TABLE purchase_orders (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    po_number   BIGINT NOT NULL DEFAULT nextval('po_number_seq'),
    supplier_id UUID NOT NULL REFERENCES suppliers (id) ON DELETE RESTRICT,
    status      TEXT NOT NULL DEFAULT 'draft'
                CHECK (status IN ('draft', 'sent', 'received', 'cancelled')),
    expected_at DATE,
    received_at TIMESTAMPTZ,
    received_by UUID REFERENCES users (id),
    total       NUMERIC(14, 2) NOT NULL DEFAULT 0,
    notes       TEXT,
    created_by  UUID NOT NULL REFERENCES users (id),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX po_number_idx ON purchase_orders (po_number);
CREATE INDEX po_status_idx ON purchase_orders (status, created_at DESC);

ALTER SEQUENCE po_number_seq OWNED BY purchase_orders.po_number;

CREATE TABLE purchase_order_items (
    id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    po_id             UUID NOT NULL REFERENCES purchase_orders (id) ON DELETE CASCADE,
    inventory_item_id UUID NOT NULL REFERENCES inventory_items (id) ON DELETE RESTRICT,
    quantity          NUMERIC(14, 3) NOT NULL CHECK (quantity > 0),
    unit_cost         NUMERIC(12, 4) NOT NULL DEFAULT 0,
    received_quantity NUMERIC(14, 3) NOT NULL DEFAULT 0 CHECK (received_quantity >= 0),
    UNIQUE (po_id, inventory_item_id)
);

-- ------------------------------------------------------------ permissions --
INSERT INTO permissions (code, module, action, description) VALUES
    ('inventory.view',    'inventory',  'view',    'View inventory items and movements'),
    ('inventory.manage',  'inventory',  'manage',  'Create/adjust inventory, link ingredients'),
    ('purchasing.view',   'purchasing', 'view',    'View suppliers and purchase orders'),
    ('purchasing.manage', 'purchasing', 'manage',  'Manage suppliers and purchase orders')
ON CONFLICT (code) DO NOTHING;

-- Inventory Manager: the full module
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Inventory Manager' AND p.code IN (
    'inventory.view', 'inventory.manage', 'purchasing.view', 'purchasing.manage')
ON CONFLICT DO NOTHING;

-- Manager: read-only visibility
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Manager' AND p.code IN ('inventory.view', 'purchasing.view')
ON CONFLICT DO NOTHING;

-- Owner and Administrator always hold every permission (bindings are
-- refreshed here because 0002 ran before these permissions existed).
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name IN ('Owner', 'Administrator')
ON CONFLICT DO NOTHING;
