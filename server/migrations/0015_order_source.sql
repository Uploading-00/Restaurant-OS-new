-- 0015_order_source.sql
-- Workstream 1 (Product Scope Update v1.1): unified order model — every
-- order channel (POS, QR Menu, Self-Service Kiosk, …) creates orders through
-- the SAME orders service; the channel is recorded server-side from the
-- authenticated device identity, never trusted from the client payload.
--
-- Order lifecycle, inventory, tax and accounting are unchanged per channel.

ALTER TABLE orders
    ADD COLUMN IF NOT EXISTS order_source TEXT NOT NULL DEFAULT 'pos';

ALTER TABLE orders DROP CONSTRAINT IF EXISTS orders_source_check;
ALTER TABLE orders
    ADD CONSTRAINT orders_source_check
    CHECK (order_source IN ('pos', 'qr', 'kiosk', 'waiter', 'delivery'));

-- Channel filtering in reports (source, then most recent first).
CREATE INDEX IF NOT EXISTS orders_source_idx
    ON orders (order_source, created_at DESC);
