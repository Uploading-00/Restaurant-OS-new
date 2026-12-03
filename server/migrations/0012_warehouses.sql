-- ===========================================================================
-- Migration 0012 — Warehouse-level inventory (baseline H-6 / SPEC §10)
-- ---------------------------------------------------------------------------
-- Stock becomes warehouse-scoped:
--   * `warehouses` holds the physical stores (one default "MAIN").
--   * `stock_levels` is the per-warehouse balance (one row per item/warehouse).
--   * `stock_movements.warehouse_id` records where each movement happened.
--   * `purchase_orders.warehouse_id` records where a receipt lands.
--
-- `inventory_items.current_qty` is kept as the GLOBAL total (sum of all
-- warehouse levels) so existing reports, low-stock alerts and the D-11
-- "shortfall does not block service" rule keep working unchanged. Every
-- movement updates both the item total and the warehouse level in the same
-- transaction, so the invariant `current_qty = SUM(stock_levels.quantity)`
-- holds at all times.
-- ===========================================================================

CREATE TABLE warehouses (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code       TEXT NOT NULL UNIQUE,
    name       TEXT NOT NULL,
    is_default BOOLEAN NOT NULL DEFAULT FALSE,
    is_active  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Exactly one default warehouse.
CREATE UNIQUE INDEX warehouses_single_default_idx
    ON warehouses (is_default) WHERE is_default;

INSERT INTO warehouses (code, name, is_default) VALUES ('MAIN', 'Main Warehouse', TRUE);

CREATE TABLE stock_levels (
    warehouse_id      UUID NOT NULL REFERENCES warehouses (id) ON DELETE RESTRICT,
    inventory_item_id UUID NOT NULL REFERENCES inventory_items (id) ON DELETE CASCADE,
    quantity          NUMERIC(14, 3) NOT NULL DEFAULT 0,
    updated_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (warehouse_id, inventory_item_id)
);

CREATE INDEX stock_levels_item_idx ON stock_levels (inventory_item_id);

-- Existing balances all belong to the default warehouse.
INSERT INTO stock_levels (warehouse_id, inventory_item_id, quantity)
SELECT w.id, i.id, i.current_qty
FROM inventory_items i
CROSS JOIN warehouses w
WHERE w.is_default;

ALTER TABLE stock_movements
    ADD COLUMN warehouse_id UUID REFERENCES warehouses (id) ON DELETE RESTRICT;

UPDATE stock_movements SET warehouse_id = (SELECT id FROM warehouses WHERE is_default);

ALTER TABLE stock_movements ALTER COLUMN warehouse_id SET NOT NULL;

CREATE INDEX stock_movements_warehouse_idx
    ON stock_movements (warehouse_id, created_at DESC);

-- Inter-warehouse transfers are their own movement kind.
ALTER TABLE stock_movements DROP CONSTRAINT stock_movements_ref_type_check;
ALTER TABLE stock_movements ADD CONSTRAINT stock_movements_ref_type_check
    CHECK (ref_type IN ('purchase', 'order', 'manual', 'waste', 'recount', 'transfer'));

ALTER TABLE purchase_orders
    ADD COLUMN warehouse_id UUID REFERENCES warehouses (id) ON DELETE RESTRICT;

UPDATE purchase_orders SET warehouse_id = (SELECT id FROM warehouses WHERE is_default);

ALTER TABLE purchase_orders ALTER COLUMN warehouse_id SET NOT NULL;

CREATE INDEX po_warehouse_idx ON purchase_orders (warehouse_id, created_at DESC);
