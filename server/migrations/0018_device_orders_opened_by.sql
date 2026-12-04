-- 0018_device_orders_opened_by.sql
-- Product Scope v1.1 (Workstreams 2/3): QR Menu and Kiosk orders are created
-- by an authorized DEVICE, not by a user — opened_by becomes nullable.
-- source_device_id (0017) records who created the order instead. Existing
-- POS rows keep their values.

ALTER TABLE orders ALTER COLUMN opened_by DROP NOT NULL;
