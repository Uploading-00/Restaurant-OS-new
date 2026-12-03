# Database ERD — v1.3 (Phases 1–9, migrations 0001–0010)

PostgreSQL 17 · UUID primary keys · TIMESTAMPTZ · NUMERIC money · FKs,
unique & check constraints, indexes on hot paths. Schema changes only via
migrations (`server/migrations/`).

```mermaid
erDiagram
    %% ---- Foundation (0001) & Security (0002) ----
    currencies ||--o{ restaurant_settings : "base currency"
    users ||--o{ user_roles : ""
    roles ||--o{ user_roles : ""
    roles ||--o{ role_permissions : ""
    permissions ||--o{ role_permissions : ""
    users ||--o{ user_permissions : "override"
    permissions ||--o{ user_permissions : ""
    users ||--o{ sessions : ""
    devices ||--o{ sessions : "device binding"
    devices ||--o{ audit_logs : "device_id"
    sessions ||--o{ audit_logs : "session_id"
    users ||--o{ audit_logs : "actor"
    users ||--o{ devices : "authorized_by / revoked_by"

    %% ---- POS core (0003) ----
    categories ||--o{ products : ""
    products ||--o{ product_modifiers : ""
    modifiers ||--o{ product_modifiers : ""
    table_sections ||--o{ dining_tables : ""
    dining_tables ||--o{ orders : "table_id"
    dining_tables ||--o{ table_status_history : ""
    orders ||--o{ order_items : ""
    products ||--o{ order_items : "snapshot"
    order_items ||--o{ order_item_modifiers : ""
    modifiers ||--o{ order_item_modifiers : ""
    orders ||--o{ order_notes : ""
    orders ||--o{ order_status_history : ""
    orders ||--o{ order_discounts : ""
    orders ||--o{ payments : ""
    payment_methods ||--o{ payments : ""
    orders ||--|| invoices : "one per order"
    invoice_sequences ||..o{ invoices : "prefix+year lock"
    users ||--o{ orders : "opened_by / closed_by"

    %% ---- Kitchen & printing (0004) ----
    kds_stations ||--o{ kds_tickets : ""
    kds_stations ||--o{ kds_ticket_items : ""
    orders ||--o{ kds_tickets : ""
    kds_tickets ||--o{ kds_ticket_items : ""
    order_items ||--o{ kds_ticket_items : ""
    orders ||--o{ print_jobs : ""
    invoices ||--o{ print_jobs : ""

    %% ---- Inventory & purchasing (0005) ----
    inventory_items ||--o{ product_ingredients : ""
    products ||--o{ product_ingredients : ""
    inventory_items ||--o{ stock_movements : ""
    suppliers ||--o{ purchase_orders : ""
    purchase_orders ||--o{ purchase_order_items : ""
    inventory_items ||--o{ purchase_order_items : ""

    %% ---- Financial close & ledger (0006, 0008) ----
    users ||--o{ z_reports : "generated_by"
    ledger_accounts ||--o{ ledger_lines : ""
    ledger_entries ||--o{ ledger_lines : ""
    ledger_periods ||..o{ ledger_entries : "close guard"
    users ||--o{ ledger_entries : "posted_by / reversed_by"

    %% ---- HR, customers & shifts (0007) ----
    users ||--o| employees : "optional login link"
    shifts ||--o{ orders : "shift_id"
    shifts ||--o{ payments : "shift_id"

    %% ---- Maintenance (0009) ----
    backups ||--o{ backup_copies : ""
    backup_destinations ||--o{ backup_copies : ""
    backups ||--o{ restore_drills : ""
```

## Table groups

**Foundation (0001)** — `currencies`, `tax_settings`, `departments`,
`stations`, `restaurant_settings` (singleton via expression unique index;
`install_initialized_at` marks a completed first run), `system_logs`.

**Security (0002, 0010)** — `users` (soft delete, separate password/PIN
lockout counters, argon2id hashes, unique lower(email)), `roles` (is_system),
`permissions` (module.action codes), `role_permissions`, `user_roles`,
`user_permissions` (grant/deny overrides), `sessions` (sha256 refresh-token
hash, rotation, revocation, `absolute_expires_at`, `token_family_id`),
`devices` (token hash unique, status pending/authorized/revoked,
`revoked_at`/`revoked_by`), `audit_logs` (actor + `device_id`/`session_id`).

**POS core (0003, 0010)** — `categories`, `products` (soft delete, SKU unique),
`modifiers`, `product_modifiers`, `table_sections`, `dining_tables`
(`current_order_id`), `table_status_history`, `orders` (`net_total` taxable
base, `version` optimistic lock, sequence `order_number`, `shift_id`),
`order_items` (name/price snapshots; void keeps the row),
`order_item_modifiers`, `order_notes`, `order_status_history`,
`order_discounts`, `payment_methods`, `payments` (unique
`(order_id, idempotency_key)`, void support, `shift_id`), `invoices` (unique
per order, sequential number), `invoice_sequences`.

**Kitchen & printing (0004)** — `kds_stations`, `kds_tickets` (unique live
ticket per order+station), `kds_ticket_items`, `print_jobs`
(`kind CHECK (receipt|kitchen_ticket|z_report)`, status
`pending/sent/failed/printed`, attempts, error, printer).

**Inventory & purchasing (0005)** — `inventory_items` (global balance,
`current_qty` may go negative by decision D-11), `product_ingredients`
(recipe quantities), `stock_movements` (signed ledger: in/out/adjust,
ref_type/ref_id), `suppliers`, `purchase_orders`, `purchase_order_items`.

**Financial close (0006)** — `z_reports` (sequential `z_number`, business
date in the restaurant timezone, window start/close, invoice-number range,
payments by method), `backups`.

**HR, customers & shifts (0007)** — `employees` (optional unique link to a
user), `customers`, `shifts` (one open shift via partial unique index;
`counted_cash` required on close).

**Ledger (0008)** — `ledger_accounts`, `ledger_entries` (unique
`(source_type, source_id)` for idempotent posting), `ledger_lines`,
`ledger_periods` (closed periods refuse new postings).

**Maintenance (0009)** — `backup_settings` (singleton), `backup_destinations`,
`backup_copies`, `restore_drills`.

**Warehouses (0012)** — `warehouses` (`code` UNIQUE, one default via a partial
unique index), `stock_levels` (PK `(warehouse_id, inventory_item_id)`, balance
per warehouse), and `warehouse_id` on `stock_movements` / `purchase_orders`.
`stock_movements.ref_type` accepts `transfer` for inter-warehouse moves.

## Key invariants

1. `orders.total = net_total + tax_total`, `net_total = total − tax_total` —
   the taxable base (CHECK `orders_totals_check`, function of the tax model).
   `recompute_totals` is the only writer. The exclusive model additionally has
   `net_total = subtotal − discount_total`; the inclusive model has
   `total = subtotal − discount_total` and `net_total = total − tax_total`.
2. `orders.paid_total <= orders.total` (CHECK, enforced for new writes) and
   every settled order owns exactly one invoice.
3. `payments` duplicate settlement impossible: unique `(order_id,
   idempotency_key)`; amount stored at scale 2; currency must exist.
4. `invoices.order_id` UNIQUE — one invoice per order; `invoice_number`
   UNIQUE — gap-tolerant sequence (`INV-YYYY-NNNNNN`) using the restaurant
   business year, not UTC.
5. `dining_tables.current_order_id` → the only occupied-table marker; status
   transitions always write `table_status_history`.
6. Z/shift/shift-report totals aggregate **orders once**, never `SUM(o.total)`
   over a payment join; `z_reports.net_sales = gross_sales − tax_total`
   (revenue excluding VAT) and is the single revenue definition.
7. `audit_logs` is append-only by policy; actors carry user, device, session,
   IP and request id.
8. Users/products/categories delete softly so financial history keeps its
   references.
9. `inventory_items.current_qty = SUM(stock_levels.quantity)` — the global
   balance is the sum of the warehouse levels; every movement writes both in the
   same transaction.
