-- 0017_device_order_channels.sql
-- Product Scope v1.1 (Workstreams 2/3): QR Menu and Self-Service Kiosk
-- submit orders with a DEVICE identity (no user session — customers never
-- log in). The device is registered + authorized by an administrator before
-- its orders are accepted; order_source is derived from its app_type.
--
-- source_device_id: which qr/kiosk device created the order (audit + the
-- device's read-back right). client_ref: caller-supplied idempotency
-- reference — a repeated submit with the same ref is idempotent.

ALTER TABLE orders
    ADD COLUMN IF NOT EXISTS source_device_id UUID REFERENCES devices (id) ON DELETE SET NULL;

ALTER TABLE orders
    ADD COLUMN IF NOT EXISTS client_ref TEXT;

-- Same device may not create two orders with the same client reference
-- (double-tap / flaky network replay protection).
CREATE UNIQUE INDEX IF NOT EXISTS orders_device_client_ref_idx
    ON orders (source_device_id, client_ref)
    WHERE source_device_id IS NOT NULL AND client_ref IS NOT NULL;
