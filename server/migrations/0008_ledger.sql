-- ===========================================================================
-- Migration 0008 — General ledger (double-entry journal)
-- ---------------------------------------------------------------------------
-- Scope (spec §9 finance, REMAINING-WORK "دفتر الأستاذ العام"):
--   * ledger_accounts — the chart of accounts. The system accounts below are
--     a conservative baseline (D-16): no account is invented beyond the flows
--     the system already produces (sales, discounts, VAT, tenders, inventory
--     purchases, supplier payables and customer deposits).
--   * ledger_entries + ledger_lines — every entry is balanced by construction:
--     the service refuses unbalanced postings (422 with the difference) and
--     verifies the stored sum inside the same transaction.
--   * ledger_periods — locked accounting periods. Nothing posts (manual or
--     generated) into a locked month.
--
-- Posting rules (D-16), all generated inside the source transaction:
--   payment received  Dr tender account / Cr 2200 customer deposits
--   invoice issued    Dr 2200 deposits, Dr 4100 discounts
--                     Cr 4000 sales revenue, Cr 2100 VAT payable
--   purchase received Dr 1200 inventory / Cr 2000 supplier payables
--   invoice cancel    reversal entries for the payment(s) and the invoice
--
-- Deliberately NOT posted: cost of goods sold at sale time. Cost is "last
-- receipt" only (D-12); inventing a valuation (moving average/FIFO) would be a
-- new accounting policy, not an implementation detail.
-- ===========================================================================

-- ------------------------------------------------------------- chart of accounts
CREATE TABLE ledger_accounts (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code       TEXT NOT NULL UNIQUE,
    name_ar    TEXT NOT NULL,
    name_en    TEXT NOT NULL,
    type       TEXT NOT NULL CHECK (type IN ('asset', 'liability', 'equity', 'revenue', 'expense')),
    is_system  BOOLEAN NOT NULL DEFAULT FALSE,
    is_active  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ledger_accounts_type_idx ON ledger_accounts (type, code);

INSERT INTO ledger_accounts (code, name_ar, name_en, type, is_system) VALUES
    ('1000', 'النقد بالصندوق',            'Cash on hand',                 'asset',     TRUE),
    ('1010', 'النقد بالبنك/الشبكة',        'Bank & card settlements',      'asset',     TRUE),
    ('1050', 'طرق دفع أخرى',               'Other tender',                 'asset',     TRUE),
    ('1200', 'المخزون',                    'Inventory',                    'asset',     TRUE),
    ('2000', 'ذمم الموردين',               'Supplier payables',            'liability', TRUE),
    ('2100', 'ضريبة القيمة المضافة المستحقة','VAT payable',                 'liability', TRUE),
    ('2200', 'عربون العملاء',              'Customer deposits',            'liability', TRUE),
    ('3000', 'حقوق الملكية الافتتاحية',     'Opening equity',               'equity',    TRUE),
    ('4000', 'إيرادات المبيعات',           'Sales revenue',                'revenue',   TRUE),
    ('4100', 'خصومات المبيعات',            'Sales discounts',              'expense',   TRUE),
    ('5000', 'فروق جرد وهالك',             'Inventory loss & variances',   'expense',   TRUE)
ON CONFLICT (code) DO NOTHING;

-- ---------------------------------------------------------------- journal entries
CREATE SEQUENCE ledger_entry_number_seq START 1;

CREATE TABLE ledger_entries (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    entry_number     BIGINT NOT NULL DEFAULT nextval('ledger_entry_number_seq'),
    entry_date       DATE NOT NULL,
    memo             TEXT NOT NULL,
    -- Source linkage: generated entries always name their source and actor
    -- (spec §9). `purchase_receipt` is intentionally NOT unique — a purchase
    -- order may be received in several partial deliveries.
    source_type      TEXT NOT NULL CHECK (source_type IN (
                         'payment', 'invoice', 'purchase_receipt', 'manual', 'reversal')),
    source_id        UUID,
    reverses_entry_id UUID REFERENCES ledger_entries (id) ON DELETE RESTRICT,
    posted_by        UUID REFERENCES users (id),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ledger_reversal_check CHECK (
        (source_type = 'reversal') = (reverses_entry_id IS NOT NULL)
    )
);

CREATE UNIQUE INDEX ledger_entries_number_idx ON ledger_entries (entry_number);
-- Duplicate-posting protection: one generated entry per source document, and
-- one reversal per original entry.
CREATE UNIQUE INDEX ledger_entries_source_unique_idx
    ON ledger_entries (source_type, source_id)
    WHERE source_id IS NOT NULL AND source_type IN ('payment', 'invoice', 'reversal');
CREATE INDEX ledger_entries_date_idx ON ledger_entries (entry_date DESC, entry_number DESC);
CREATE INDEX ledger_entries_source_idx ON ledger_entries (source_type, source_id);

ALTER SEQUENCE ledger_entry_number_seq OWNED BY ledger_entries.entry_number;

CREATE TABLE ledger_lines (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    entry_id   UUID NOT NULL REFERENCES ledger_entries (id) ON DELETE CASCADE,
    account_id UUID NOT NULL REFERENCES ledger_accounts (id) ON DELETE RESTRICT,
    debit      NUMERIC(14, 2) NOT NULL DEFAULT 0 CHECK (debit >= 0),
    credit     NUMERIC(14, 2) NOT NULL DEFAULT 0 CHECK (credit >= 0),
    description TEXT,
    -- Exactly one side per line: no zero/zero placeholder rows.
    CONSTRAINT ledger_lines_single_side CHECK (
        (debit > 0 AND credit = 0) OR (credit > 0 AND debit = 0)
    )
);

CREATE INDEX ledger_lines_entry_idx ON ledger_lines (entry_id);
CREATE INDEX ledger_lines_account_idx ON ledger_lines (account_id);

-- ------------------------------------------------------------- period locking
CREATE TABLE ledger_periods (
    id        UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    period    TEXT NOT NULL UNIQUE CHECK (period ~ '^[0-9]{4}-(0[1-9]|1[0-2])$'),
    locked_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    locked_by UUID NOT NULL REFERENCES users (id),
    notes     TEXT
);

-- ---------------------------------------------------------------- permissions
INSERT INTO permissions (code, module, action, description) VALUES
    ('ledger.view',  'ledger', 'view',  'View accounts, journal entries and trial balance'),
    ('ledger.post',  'ledger', 'post',  'Post manual journal entries'),
    ('ledger.close', 'ledger', 'close', 'Lock and unlock accounting periods')
ON CONFLICT (code) DO NOTHING;

-- Accountant: the ledger is their working tool
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Accountant' AND p.code IN ('ledger.view', 'ledger.post', 'ledger.close')
ON CONFLICT DO NOTHING;

-- Manager: read-only visibility
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name = 'Manager' AND p.code IN ('ledger.view')
ON CONFLICT DO NOTHING;

-- Owner and Administrator always hold every permission.
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.name IN ('Owner', 'Administrator')
ON CONFLICT DO NOTHING;
