-- 0013_localization_defaults.sql
-- ROS-LOC-001: a new installation for Morocco defaults to MAD and
-- Africa/Casablanca. Existing installations that already traded are never
-- rewritten; only the untouched seed row of a database that has no users and
-- no payments yet is re-seeded.

ALTER TABLE restaurant_settings
    ALTER COLUMN base_currency_code SET DEFAULT 'MAD',
    ALTER COLUMN timezone SET DEFAULT 'Africa/Casablanca';

ALTER TABLE orders    ALTER COLUMN currency SET DEFAULT 'MAD';
ALTER TABLE z_reports ALTER COLUMN currency SET DEFAULT 'MAD';
ALTER TABLE invoices  ALTER COLUMN currency SET DEFAULT 'MAD';

-- Migration 0001 seeded a fresh database with SAR/UTC before the setup wizard
-- existed. Re-seed only that untouched row, and only while nothing has been
-- configured or traded: any owner user or any payment disables this.
UPDATE restaurant_settings
SET base_currency_code = 'MAD', timezone = 'Africa/Casablanca', updated_at = now()
WHERE restaurant_name = 'مطعمي'
  AND base_currency_code = 'SAR'
  AND timezone = 'UTC'
  AND NOT EXISTS (SELECT 1 FROM users)
  AND NOT EXISTS (SELECT 1 FROM payments);
