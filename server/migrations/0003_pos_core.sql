-- 0003_pos_core.sql — Phase 3: POS Core
-- Categories, products, modifiers, tables, orders, payments, invoices, discounts.

-- ---------------------------------------------------------------------------
-- Catalog: categories & products
-- ---------------------------------------------------------------------------
CREATE TABLE categories (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name       TEXT NOT NULL,
    color      TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    is_active  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE products (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    category_id UUID REFERENCES categories (id) ON DELETE SET NULL,
    sku         TEXT NOT NULL,
    name        TEXT NOT NULL,
    description TEXT,
    price       NUMERIC(12, 2) NOT NULL CHECK (price >= 0),
    tax_rate    NUMERIC(5, 4), -- NULL → restaurant default rate
    is_active   BOOLEAN NOT NULL DEFAULT TRUE,
    image_path  TEXT,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at  TIMESTAMPTZ
);

CREATE UNIQUE INDEX products_sku_unique_idx ON products (lower(sku)) WHERE deleted_at IS NULL;
CREATE INDEX products_category_idx ON products (category_id) WHERE deleted_at IS NULL;
CREATE INDEX products_active_idx ON products (is_active, sort_order) WHERE deleted_at IS NULL;

-- ---------------------------------------------------------------------------
-- Modifiers (product options / add-ons)
-- ---------------------------------------------------------------------------
CREATE TABLE modifiers (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name       TEXT NOT NULL,
    price      NUMERIC(12, 2) NOT NULL DEFAULT 0 CHECK (price >= 0),
    is_active  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE product_modifiers (
    product_id  UUID NOT NULL REFERENCES products (id) ON DELETE CASCADE,
    modifier_id UUID NOT NULL REFERENCES modifiers (id) ON DELETE CASCADE,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (product_id, modifier_id)
);

-- ---------------------------------------------------------------------------
-- Tables
-- ---------------------------------------------------------------------------
CREATE TABLE table_sections (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name       TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    is_active  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE dining_tables (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    section_id UUID REFERENCES table_sections (id) ON DELETE SET NULL,
    name       TEXT NOT NULL,
    seats      INTEGER NOT NULL DEFAULT 4 CHECK (seats > 0),
    status     TEXT NOT NULL DEFAULT 'available' CHECK (status IN ('available', 'occupied', 'reserved', 'out_of_service')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX dining_tables_name_unique_idx ON dining_tables (lower(name));
CREATE INDEX dining_tables_section_idx ON dining_tables (section_id);

CREATE TABLE table_status_history (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    table_id    UUID NOT NULL REFERENCES dining_tables (id) ON DELETE CASCADE,
    from_status TEXT,
    to_status   TEXT NOT NULL,
    order_id    UUID,
    changed_by  UUID,
    reason      TEXT,
    changed_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX table_status_history_table_idx ON table_status_history (table_id, changed_at DESC);

-- ---------------------------------------------------------------------------
-- Orders (headers reference dining_tables; current_order_id added via ALTER)
-- ---------------------------------------------------------------------------
CREATE SEQUENCE order_number_seq START 1;

CREATE TABLE orders (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    order_number   BIGINT NOT NULL DEFAULT nextval('order_number_seq'),
    order_type     TEXT NOT NULL DEFAULT 'dine_in' CHECK (order_type IN ('dine_in', 'takeaway')),
    status         TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'held', 'submitted', 'completed', 'cancelled')),
    table_id       UUID REFERENCES dining_tables (id) ON DELETE SET NULL,
    guest_count    INTEGER NOT NULL DEFAULT 1 CHECK (guest_count > 0),
    opened_by      UUID NOT NULL REFERENCES users (id),
    closed_by      UUID REFERENCES users (id),
    subtotal       NUMERIC(12, 2) NOT NULL DEFAULT 0 CHECK (subtotal >= 0),
    discount_total NUMERIC(12, 2) NOT NULL DEFAULT 0 CHECK (discount_total >= 0),
    tax_total      NUMERIC(12, 2) NOT NULL DEFAULT 0 CHECK (tax_total >= 0),
    total          NUMERIC(12, 2) NOT NULL DEFAULT 0 CHECK (total >= 0),
    paid_total     NUMERIC(12, 2) NOT NULL DEFAULT 0 CHECK (paid_total >= 0),
    currency       CHAR(3) NOT NULL DEFAULT 'SAR',
    notes          TEXT,
    version        INTEGER NOT NULL DEFAULT 1,
    submitted_at   TIMESTAMPTZ,
    completed_at   TIMESTAMPTZ,
    cancelled_at   TIMESTAMPTZ,
    cancel_reason  TEXT,
    cancelled_by   UUID REFERENCES users (id),
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT orders_totals_check CHECK (total = subtotal - discount_total + tax_total)
);

CREATE UNIQUE INDEX orders_order_number_idx ON orders (order_number);
CREATE INDEX orders_status_idx ON orders (status, created_at DESC);
CREATE INDEX orders_table_idx ON orders (table_id) WHERE status IN ('draft', 'held', 'submitted');
CREATE INDEX orders_created_idx ON orders (created_at DESC);

-- A table tracks the active order occupying it
ALTER TABLE dining_tables
    ADD COLUMN current_order_id UUID REFERENCES orders (id) ON DELETE SET NULL;

ALTER SEQUENCE order_number_seq OWNED BY orders.order_number;

CREATE TABLE order_items (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    order_id    UUID NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    product_id  UUID NOT NULL REFERENCES products (id) ON DELETE RESTRICT,
    -- snapshots survive product edits/archival (financial integrity)
    product_name TEXT   NOT NULL,
    unit_price  NUMERIC(12, 2) NOT NULL CHECK (unit_price >= 0),
    quantity    INTEGER NOT NULL CHECK (quantity > 0),
    line_discount NUMERIC(12, 2) NOT NULL DEFAULT 0 CHECK (line_discount >= 0),
    line_total  NUMERIC(12, 2) NOT NULL CHECK (line_total >= 0),
    notes       TEXT, -- kitchen notes
    status      TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'sent', 'void')),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX order_items_order_idx ON order_items (order_id);
CREATE INDEX order_items_product_idx ON order_items (product_id);

CREATE TABLE order_item_modifiers (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    order_item_id  UUID NOT NULL REFERENCES order_items (id) ON DELETE CASCADE,
    modifier_id    UUID REFERENCES modifiers (id) ON DELETE SET NULL,
    modifier_name  TEXT NOT NULL,
    modifier_price NUMERIC(12, 2) NOT NULL DEFAULT 0 CHECK (modifier_price >= 0),
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX order_item_modifiers_item_idx ON order_item_modifiers (order_item_id);

CREATE TABLE order_notes (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    order_id   UUID NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    note       TEXT NOT NULL,
    created_by UUID REFERENCES users (id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX order_notes_order_idx ON order_notes (order_id, created_at DESC);

CREATE TABLE order_status_history (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    order_id    UUID NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    from_status TEXT,
    to_status   TEXT NOT NULL,
    changed_by  UUID REFERENCES users (id),
    reason      TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX order_status_history_order_idx ON order_status_history (order_id, created_at DESC);

CREATE TABLE order_discounts (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    order_id      UUID NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    discount_type TEXT NOT NULL CHECK (discount_type IN ('percentage', 'fixed_amount')),
    value         NUMERIC(12, 2) NOT NULL CHECK (value >= 0),
    amount        NUMERIC(12, 2) NOT NULL CHECK (amount >= 0), -- applied amount, computed server-side
    name          TEXT,
    created_by    UUID NOT NULL REFERENCES users (id),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX order_discounts_order_idx ON order_discounts (order_id);

-- ---------------------------------------------------------------------------
-- Payments
-- ---------------------------------------------------------------------------
CREATE TABLE payment_methods (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code       TEXT NOT NULL UNIQUE,
    name       TEXT NOT NULL,
    is_active  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO payment_methods (code, name) VALUES
    ('cash',  'نقداً'),
    ('card',  'بطاقة'),
    ('mobile','دفع إلكتروني'),
    ('other', 'أخرى')
ON CONFLICT (code) DO NOTHING;

CREATE TABLE payments (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    order_id         UUID NOT NULL REFERENCES orders (id) ON DELETE RESTRICT,
    payment_method_id UUID NOT NULL REFERENCES payment_methods (id) ON DELETE RESTRICT,
    amount           NUMERIC(12, 2) NOT NULL CHECK (amount > 0),
    currency         CHAR(3) NOT NULL,
    status           TEXT NOT NULL DEFAULT 'completed' CHECK (status IN ('completed', 'void')),
    reference        TEXT,
    idempotency_key  TEXT NOT NULL, -- client-generated; replays return the same payment
    received_by      UUID NOT NULL REFERENCES users (id),
    received_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    voided_by        UUID REFERENCES users (id),
    voided_at        TIMESTAMPTZ,
    void_reason      TEXT,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Duplicate protection at the storage layer: one settlement per idempotency key
CREATE UNIQUE INDEX payments_idempotency_idx ON payments (order_id, idempotency_key);
CREATE INDEX payments_order_idx ON payments (order_id, received_at DESC);
CREATE INDEX payments_received_idx ON payments (received_at DESC);

-- ---------------------------------------------------------------------------
-- Invoices (sequential, one per order)
-- ---------------------------------------------------------------------------
CREATE TABLE invoice_sequences (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    prefix      TEXT NOT NULL DEFAULT 'INV',
    year        INTEGER NOT NULL,
    last_number BIGINT NOT NULL DEFAULT 0,
    UNIQUE (prefix, year)
);

CREATE TABLE invoices (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    invoice_number TEXT NOT NULL UNIQUE,
    order_id       UUID NOT NULL UNIQUE REFERENCES orders (id) ON DELETE RESTRICT,
    issue_date     TIMESTAMPTZ NOT NULL DEFAULT now(),
    subtotal       NUMERIC(12, 2) NOT NULL CHECK (subtotal >= 0),
    discount_total NUMERIC(12, 2) NOT NULL CHECK (discount_total >= 0),
    tax_total      NUMERIC(12, 2) NOT NULL CHECK (tax_total >= 0),
    total          NUMERIC(12, 2) NOT NULL CHECK (total >= 0),
    currency       CHAR(3) NOT NULL,
    status         TEXT NOT NULL DEFAULT 'issued' CHECK (status IN ('issued', 'cancelled')),
    issued_by      UUID NOT NULL REFERENCES users (id),
    cancelled_by   UUID REFERENCES users (id),
    cancelled_at   TIMESTAMPTZ,
    cancel_reason  TEXT,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX invoices_issue_idx ON invoices (issue_date DESC);
CREATE INDEX invoices_status_idx ON invoices (status, issue_date DESC);
