-- 0016_order_channel_devices.sql
-- Workstream 1 (Product Scope v1.1): QR Menu and Self-Service Kiosk join the
-- device registry as first-class customer-facing order channels.
--
-- Governance: this is a NEW migration — applied migrations are never edited.
-- These device types may create orders only (source derived server-side);
-- payment stays at the POS/cashier lane, enforced by rbac::app_type.

ALTER TABLE devices DROP CONSTRAINT IF EXISTS devices_app_type_check;
ALTER TABLE devices
    ADD CONSTRAINT devices_app_type_check
    CHECK (app_type IN (
        'pos', 'kds', 'waiter', 'admin', 'reports', 'customer_display',
        'qr', 'kiosk'
    ));
