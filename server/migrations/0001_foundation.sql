-- 0001_foundation.sql — Phase 1: Foundation
-- Restaurant configuration, currencies, taxes, departments/stations, system logs.
-- Standards: UUID PKs, TIMESTAMPTZ, NUMERIC for money, FKs, checks, indexes.

CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- ---------------------------------------------------------------------------
-- Currencies (catalog; the base currency is referenced by restaurant_settings)
-- ---------------------------------------------------------------------------
CREATE TABLE currencies (
    code       CHAR(3) PRIMARY KEY,
    name       TEXT NOT NULL,
    symbol     TEXT,
    decimals   SMALLINT NOT NULL DEFAULT 2 CHECK (decimals BETWEEN 0 AND 4),
    is_active  BOOLEAN NOT NULL DEFAULT TRUE
);

INSERT INTO currencies (code, name, symbol, decimals) VALUES
    ('SAR', 'Saudi Riyal',    'ر.س', 2),
    ('AED', 'UAE Dirham',     'د.إ', 2),
    ('EGP', 'Egyptian Pound', 'ج.م', 2),
    ('MAD', 'Moroccan Dirham','د.م', 2),
    ('DZD', 'Algerian Dinar', 'د.ج', 2),
    ('TND', 'Tunisian Dinar', 'د.ت', 3),
    ('KWD', 'Kuwaiti Dinar',  'د.ك', 3),
    ('QAR', 'Qatari Riyal',   'ر.ق', 2),
    ('EUR', 'Euro',           '€',   2),
    ('USD', 'US Dollar',      '$',   2)
ON CONFLICT (code) DO NOTHING;

-- ---------------------------------------------------------------------------
-- Tax settings (rates referenced by products; applied at POS in Phase 3)
-- ---------------------------------------------------------------------------
CREATE TABLE tax_settings (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name         TEXT NOT NULL,
    rate         NUMERIC(5, 4) NOT NULL CHECK (rate >= 0 AND rate <= 1),
    is_inclusive BOOLEAN NOT NULL DEFAULT FALSE,
    is_default   BOOLEAN NOT NULL DEFAULT FALSE,
    is_active    BOOLEAN NOT NULL DEFAULT TRUE,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX tax_settings_single_default_idx
    ON tax_settings ((is_default)) WHERE is_default;

-- ---------------------------------------------------------------------------
-- Departments and preparation stations (config for Phase 4 kitchen routing)
-- ---------------------------------------------------------------------------
CREATE TABLE departments (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name       TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    is_active  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE stations (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    department_id UUID NOT NULL REFERENCES departments (id) ON DELETE RESTRICT,
    name          TEXT NOT NULL,
    sort_order    INTEGER NOT NULL DEFAULT 0,
    is_active     BOOLEAN NOT NULL DEFAULT TRUE,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX stations_department_idx ON stations (department_id);

-- ---------------------------------------------------------------------------
-- Restaurant settings (singleton row — enforced via unique partial predicate)
-- ---------------------------------------------------------------------------
CREATE TABLE restaurant_settings (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    restaurant_name     TEXT NOT NULL,
    legal_name          TEXT,
    address             TEXT,
    phone               TEXT,
    email               TEXT,
    timezone            TEXT NOT NULL DEFAULT 'UTC',
    base_currency_code  CHAR(3) NOT NULL REFERENCES currencies (code),
    tax_rate            NUMERIC(5, 4) NOT NULL DEFAULT 0 CHECK (tax_rate >= 0 AND tax_rate <= 1),
    tax_inclusive       BOOLEAN NOT NULL DEFAULT FALSE,
    locale              TEXT NOT NULL DEFAULT 'ar' CHECK (locale IN ('ar', 'en', 'fr')),
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by          UUID
);

-- Singleton: at most one row allowed (expression index on constant TRUE)
CREATE UNIQUE INDEX restaurant_settings_singleton_idx ON restaurant_settings ((TRUE));

-- Default settings row (currency configurable through Administration later)
INSERT INTO restaurant_settings (restaurant_name, base_currency_code, timezone)
VALUES ('مطعمي', 'SAR', 'UTC');

-- ---------------------------------------------------------------------------
-- System logs (system + application events; audit and security live in 0002)
-- ---------------------------------------------------------------------------
CREATE TABLE system_logs (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    level       TEXT NOT NULL CHECK (level IN ('error', 'warn', 'info', 'debug')),
    category    TEXT NOT NULL DEFAULT 'system' CHECK (category IN ('system', 'application')),
    source      TEXT NOT NULL,
    message     TEXT NOT NULL,
    details     JSONB,
    request_id  UUID
);

CREATE INDEX system_logs_occurred_idx ON system_logs (occurred_at DESC);
CREATE INDEX system_logs_level_idx ON system_logs (level, occurred_at DESC);
CREATE INDEX system_logs_source_idx ON system_logs (source, occurred_at DESC);
