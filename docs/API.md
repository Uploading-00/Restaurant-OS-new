# REST API — `/api/v1` (v1.3 — Phases 1–9)

All responses use the standard envelope (spec 6.3). Monetary values are
strings preserving NUMERIC precision. Every response carries
`meta.request_id` and the `X-Request-Id` header.

```json
{ "success": true, "data": { }, "meta": { "request_id": "uuid" } }
```

```json
{
  "success": false,
  "error": { "code": "VALIDATION_ERROR", "message": "…", "details": [] },
  "meta": { "request_id": "uuid" }
}
```

Error codes: `VALIDATION_ERROR` (400) · `UNAUTHORIZED` (401) · `FORBIDDEN`
(403) · `NOT_FOUND` (404) · `CONFLICT` (409) · `STALE_VERSION` (409) ·
`RATE_LIMITED` (429) · `INTERNAL_ERROR` (500). Clients never see stack traces
or SQL details.

## Authentication

| Method | Path | Auth | Permission |
|---|---|---|---|
| POST | `/auth/login` | device creds (see ADR-004) | — |
| POST | `/auth/pin-login` | device creds | — |
| POST | `/auth/refresh` | refresh token (rotation) | — |
| POST | `/auth/logout` | bearer | — |
| GET | `/auth/session` | bearer | — |
| GET | `/auth/sessions` | bearer | — (own sessions) |
| POST | `/auth/sessions/{id}/revoke` | bearer | — (own sessions) |

Login body: `{ username, password|pin, device_id?, device_token?, app_type? }`.
`app_type` is only used for first-run bootstrap and is rejected with 422 when
it is not one of `pos|kds|waiter|admin|reports|customer_display`.
Both web apps self-register their device on first use (open, rate-limited
`/devices/register`, ADR-004) and store the issued credentials in
`localStorage`; a pending device must then be authorized by an admin from
the Devices screen before its logins pass the gate (except on first-run,
when no authorized device exists yet — the bootstrap mode auto-authorizes).
Response: `access_token` (JWT, 15 min), `refresh_token` (opaque, rotating),
`user`, `session_id`, `device_id`, `device_app_type`, and `device_token` when
bootstrap mode issued one. Failed logins, lockouts and device denials are
audited with the `security.*` prefix.

**Device-kind boundary.** Every protected request resolves the session's
device `app_type`. `admin`, `pos`, `waiter` and `reports` keep permission-based
access; `kds` may only call `/kds/*`, `/auth/*`, `/system/health` and `/ws`;
`customer_display` may only `GET` `/orders/*`, `/tables/*`, `/auth/*`,
`/system/health` and `/ws`. A mismatch is 403 `FORBIDDEN` even when the signed-in
user holds broader permissions.

## Kitchen display (kds.view / kds.manage)

| Method | Path | Notes |
|---|---|---|
| GET | `/kds/stations` | stations with display order |
| GET | `/kds/tickets?station_id=` | active tickets + items (oldest first) |
| POST | `/kds/tickets/{id}/status` | `cooking \| ready \| void` (whole ticket) |
| POST | `/kds/tickets/{id}/items/{item_id}/status` | `cooking \| done \| void` (all-done ⇒ ticket ready) |
| POST | `/kds/tickets/{id}/recall` | ready → cooking (audited) |

Submitting an order fires one ticket per (order, station); items added to an
already-submitted order re-fire as new tickets (D-2). WS: `kds.ticket.created`,
`kds.ticket.updated`.

## Printing (printing.view / printing.print — ADR-005)

| Method | Path | Notes |
|---|---|---|
| POST | `/print/jobs` | `{kind: receipt\|kitchen_ticket, invoice_id?\|ticket_id?}` → spool + best-effort TCP 9100 |
| GET | `/print/jobs?status=&page=` | spool listing |
| GET | `/print/jobs/{id}/raw` | raw ESC/POS bytes (application/octet-stream) |
| POST | `/print/jobs/claim` | `{max?, worker?}` → jobs leased atomically (`FOR UPDATE SKIP LOCKED`) with base64 payload and lease expiry — the only way an agent takes work |
| POST | `/print/jobs/{id}/mark` | `sent \| failed \| printed \| retrying` (+error) — only the worker holding the claim; clears the lease |
| POST | `/print/jobs/{id}/reprint` | duplicate payload as a fresh, audited job |
| POST | `/print/jobs/{id}/cancel` | allowed from `pending\|retrying\|failed`; the job becomes terminal |
| POST | `/print/jobs/{id}/retry` | `failed\|retrying\|cancelled` → back to `pending` and a fresh direct-send attempt |

A receipt job is enqueued automatically when an invoice is issued and a
kitchen ticket job when tickets fire; payloads are always server-built.
Statuses: `pending → retrying (2 attempts) → failed` for direct sends,
`sent → printed` from the printer/agent, plus `cancelled` (terminal). Each row
records `station_id`, `requested_by`, `attempts`, `sent_at` and `printed_at`.
The print agent polls both `pending` and `retrying`.

## Inventory (inventory.view / inventory.manage)

| Method | Path | Notes |
|---|---|---|
| GET/POST | `/inventory` | list (`?q=&low_only=&page=`) / create (opening qty posts an `in` movement into `warehouse_id`, default `MAIN`) |
| PATCH | `/inventory/{id}` | name / reorder_level / cost_per_unit / is_active |
| POST | `/inventory/{id}/adjust` | recount in a warehouse (`warehouse_id`, default `MAIN`) → signed delta movement (`recount`) |
| POST | `/inventory/{id}/waste` | write-off (`out` movement, audited, optional `warehouse_id`) |
| GET | `/inventory/{id}/stock` | per-warehouse balances (`warehouses[]`) and the global `total` |
| GET | `/inventory/movements?item_id=&warehouse_id=&page=` | the full ledger, filterable by warehouse |
| POST | `/inventory/transfers` | move stock between warehouses → `out` + `in` sharing one `transfer` ref; refused if the source lacks the quantity |
| GET/POST | `/warehouses` | warehouses; `code` is unique (normalised uppercase) and `MAIN` is the single default |
| GET/PUT | `/products/{id}/ingredients` | consumption links (qty per product unit) |

Order completion deducts ingredients in the same transaction; shortfall does
not block the sale (D-11) — `inventory.low_stock` is published instead.

## Purchasing (purchasing.view / purchasing.manage)

| Method | Path | Notes |
|---|---|---|
| GET/POST | `/suppliers` | supplier directory |
| GET/POST | `/purchase-orders` | list (`?status=&page=`) / create with lines (`warehouse_id`, default `MAIN`) |
| GET | `/purchase-orders/{id}` | header + lines (ordered vs received) |
| POST | `/purchase-orders/{id}/send` | draft → sent |
| POST | `/purchase-orders/{id}/receive` | partial receiving; posts `in` movements, refreshes last cost (D-12), auto-closes when fully received |
| POST | `/purchase-orders/{id}/cancel` | draft/sent → cancelled |

## Financial close (reports.view / reports.manage — D-13)

| Method | Path | Notes |
|---|---|---|
| GET | `/reports/x` | live totals of the open window (never resets anything) |
| POST | `/reports/z` | transactional close: snapshot + sequential `z_number` (`{print}` also spools a sheet) |
| GET | `/reports/z?page=` | Z history |

Refunds (voided payments) are excluded from sales and summed into
`refunds_total`; cash expected = cash received in window − cash refunds in
window.

## Backups (system.backup)

| Method | Path | Notes |
|---|---|---|
| POST | `/system/backups` | runs pg_dump (plain SQL) → registry row (size, sha256, duration) |
| GET | `/system/backups?page=` | registry listing |
| GET | `/system/backups/{id}/download` | `application/sql` attachment |
| DELETE | `/system/backups/{id}` | removes row + file (audited) |

Restore into the live database is a manual operator step (`psql -f <file>`
with the server stopped) — deliberately not exposed over the API. What the
API does expose is *proof that an archive is restorable*.

### Backup schedule, retention, destinations and restore drills

| Method | Path | Notes |
|---|---|---|
| GET/PUT | `/system/backups/schedule` | `{schedule_enabled, interval_hours, retention_count, retention_days}` (PUT requires `system.backup`) |
| POST | `/system/backups/prune` | applies retention now → `{removed: [filename]}` |
| GET/POST | `/system/backups/destinations` | extra absolute directories (USB/NAS); copies are digest-verified |
| DELETE | `/system/backups/destinations/{id}` | remove a destination (copies stay on disk) |
| POST | `/system/backups/{id}/verify-restore` | **real restore**: `psql` into a scratch database, schema/row checks, scratch dropped, drill recorded |
| GET | `/system/backups/drills` | last 50 restore drills with tables/rows/problems |
| GET | `/system/backups/pitr` | `archive_mode`, `wal_level`, archiver stats and passed drills; `pitr_ready` is true only with WAL archiving **and** a passed drill |

Schedule validation: `interval_hours` 1–168; retention count 0–365 and days
0–3650 (0 disables a rule); enabling the schedule with both rules at 0 is
refused (an unbounded schedule fills the disk). `verify-restore` returns
`409` when `psql`/`CREATEDB` is unavailable — it never reports a pass it did
not observe. The live database is never touched.

## General ledger (ledger.view / ledger.post / ledger.close — D-16)

| Method | Path | Permission |
|---|---|---|
| GET | `/ledger/accounts` | ledger.view |
| POST | `/ledger/accounts` | ledger.post |
| GET | `/ledger/entries?from=&to=&account=&source_type=&page=` | ledger.view |
| POST | `/ledger/entries` | ledger.post (unbalanced ⇒ `422` with the difference) |
| POST | `/ledger/entries/{id}/reverse` | ledger.post (one reversal per entry) |
| GET | `/ledger/trial-balance?from=&to=` | ledger.view |
| GET | `/ledger/periods` | ledger.view |
| POST | `/ledger/periods/{period}/lock` | ledger.close |
| DELETE | `/ledger/periods/{period}` | ledger.close (unlock) |

Generated entries are posted inside the source transaction: payment
(Dr tender / Cr 2200 deposits), invoice (Dr 2200 + Dr 4100 discounts / Cr
4000 revenue + Cr 2100 VAT), purchase receipt (Dr 1200 inventory / Cr 2000
payables) and one reversal per voided invoice. Locked periods accept no
postings at all.

## Installation wizard (public, rate-limited — Phase 9)

| Method | Path | Notes |
|---|---|---|
| GET | `/setup/status` | `{needs_setup, setup_enabled, version, restaurant_name, timezone, base_currency_code}` |
| POST | `/setup/initialize` | creates the first owner + restaurant profile; only while no active user exists **and** `ROS_SETUP_WIZARD=true`; the response carries the one-time `recovery_code` (shown once, stored hashed — P7) |
| GET | `/setup` | self-contained HTML wizard (works offline on the LAN); completion displays the recovery code and hosts the lockout-recovery form |
| POST | `/setup/recover` | P7: `{recovery_code, device_id}` → authorizes that **pending** device, consumes the code, returns `{device_id, status, recovery_code}` where `recovery_code` is the successor code (shown once); `409` before setup, `401` on a wrong/consumed code, `404` if the device is not pending |

Once any active user exists the initialize endpoint answers `409` forever —
it can never add accounts to a running system. Recovery is the inverse door:
when the last authorized device is revoked, logins are refused (`403`) until
the install card's code authorizes a pending device. The code rotates on every
successful use, lives only as a SHA-256 hash (`setup_recovery_codes`), gets
its own rate bucket (`ROS_RECOVERY_RATE_MAX`, default 5/min per IP), and every
use is audited as `security.device_recovered` with actor `recovery-code`.

## Users, roles, permissions, devices

| Method | Path | Permission |
|---|---|---|
| GET | `/users?page=&page_size=&q=` | users.view |
| POST | `/users` | users.manage |
| GET | `/users/{id}` | users.view / users.manage |
| PATCH | `/users/{id}` | users.manage |
| DELETE | `/users/{id}` (soft) | users.manage |
| PUT | `/users/{id}/roles` | users.manage |
| POST | `/users/{id}/revoke-sessions` | users.manage |
| GET | `/roles` | roles.view |
| POST | `/roles` | roles.manage |
| PATCH | `/roles/{id}` | roles.manage |
| DELETE | `/roles/{id}` (non-system only) | roles.manage |
| GET | `/permissions` | roles.view |
| POST | `/devices/register` | public (rate-limited) → returns one-time token |
| GET | `/devices` | devices.view |
| POST | `/devices/{id}/authorize` | devices.manage |
| POST | `/devices/{id}/revoke` | devices.manage |
| GET | `/audit-logs?action=&user_id=&since=&until=&page=` | system.logs |

## Catalog

| Method | Path | Permission |
|---|---|---|
| GET | `/categories` | products.view |
| POST | `/categories` | products.create |
| PATCH | `/categories/{id}` | products.edit |
| DELETE | `/categories/{id}` (deactivate) | products.delete |
| GET | `/products?category_id=&q=&page=&page_size=&include_inactive=` | products.view |
| POST | `/products` | products.create |
| GET | `/products/{id}` (includes modifiers) | products.view |
| PATCH | `/products/{id}` | products.edit |
| DELETE | `/products/{id}` (soft) | products.delete |
| GET/POST | `/modifiers` | products.view / products.create |
| PATCH/DELETE | `/modifiers/{id}` | products.edit |
| PUT | `/products/{id}/modifiers` | products.edit |

## Tables

| Method | Path | Permission |
|---|---|---|
| GET | `/table-sections` | orders.view |
| POST | `/table-sections` | system.configuration |
| GET | `/tables?section_id=` | orders.view |
| POST | `/tables` | system.configuration |
| PATCH | `/tables/{id}` | system.configuration |
| POST | `/tables/{id}/status` | orders.edit (available/reserved/out_of_service) |
| GET | `/tables/{id}/history` | orders.view |

`occupied` is controlled exclusively by orders.

## Orders

| Method | Path | Permission | Notes |
|---|---|---|---|
| GET | `/orders?status=&table_id=&mine=&page=` | orders.view | |
| POST | `/orders` | orders.create | body: `{ order_type, table_id?, guest_count?, notes?, items? }` |
| GET | `/orders/{id}` | orders.view | header + items + discounts + payments + notes |
| POST | `/orders/{id}/items` | orders.edit | `{ items: [{ product_id, quantity, notes?, modifier_ids?, line_discount? }], expected_version? }` |
| PATCH | `/orders/{id}/items/{item_id}` | orders.edit | `{ quantity?, notes?, expected_version? }` |
| POST | `/orders/{id}/items/{item_id}/void` | orders.edit | keeps the row, status `void` |
| POST | `/orders/{id}/submit` | orders.edit | draft/held → submitted |
| POST | `/orders/{id}/hold` | orders.edit | draft → held |
| POST | `/orders/{id}/resume` | orders.edit | held → draft |
| POST | `/orders/{id}/complete` | orders.edit / payments.create | requires `paid_total = total` |
| POST | `/orders/{id}/cancel` | orders.cancel | reason required; blocked when payments exist |
| POST | `/orders/{id}/transfer` | orders.edit | `{ to_table_id, expected_version? }` |
| POST | `/orders/{id}/split` | orders.edit | `{ items: [{ order_item_id, quantity }], to_table_id? }` |
| POST | `/orders/{id}/merge` | orders.edit | `{ source_order_id }` — both orders must have zero payments |
| POST | `/orders/{id}/discounts` | orders.discount | `{ discount_type, value, name? }` — amount computed server-side |
| DELETE | `/orders/{id}/discounts/{discount_id}` | orders.discount | |
| POST | `/orders/{id}/notes` | orders.edit | |
| GET | `/orders/{id}/history` | orders.view | status transitions |

Mutating endpoints accept optional `expected_version`; a mismatch returns
`409 STALE_VERSION` (optimistic locking).

## Payments & invoices

| Method | Path | Permission | Notes |
|---|---|---|---|
| GET | `/payment-methods` | payments.view / orders.view | seeded: cash/card/mobile/other |
| POST | `/orders/{id}/payments` | payments.create | `{ payment_method_id, amount, idempotency_key, reference? }` |
| GET | `/payments?order_id=&since=&until=&page=` | payments.view | |
| GET | `/invoices?status=&page=` | payments.view | |
| GET | `/invoices/{id}` | payments.view | line snapshot from order items |
| POST | `/invoices/{id}/cancel` | orders.refund | reason required; voids payments, reopens order |

Payment rules: amount ≤ due; duplicate `idempotency_key` (per order) returns
the original payment with `"replayed": true`; full settlement completes the
order and issues the invoice in the same transaction.

## Reports (analytics dashboard)

| Method | Path | Auth | Notes |
|---|---|---|---|
| GET | `/reports/overview` | reports.view | Aggregation-only feed for the admin dashboard |

Returns `currency`, `kpis` (revenue/orders for the current month with
month-over-month trend percentages, product count, team size), `monthly`
(6-month revenue/order series), `completion` (completed vs non-cancelled
orders this month, percent), `top_items` (30-day best sellers by quantity)
and `by_category` (30-day revenue per category). All values are computed by
PostgreSQL from authoritative tables; money values are serialized as strings.

## System

| Method | Path | Auth | Notes |
|---|---|---|---|
| GET | `/system/health` | public | `{ status, database, uptime_secs, version }` — used pre-login |
| GET | `/system/metrics` | users.view | DB latency/size/connections, schema version, sessions, backups + schedule, print queue, ledger, `devices` (authorized/pending/stale), and a `host` block (CPU %, load, RAM, disk; `null` where the OS does not expose it) |
| GET | `/system/settings` | system.configuration | Restaurant profile, timezone, base currency, tax model, locale |
| PUT | `/system/settings` | system.configuration | Update the same fields; base currency is locked once payments exist; audited with before/after |
| GET | `/ws` | bearer via `?token=` | WebSocket upgrade (see WEBSOCKET.md) |

## Rate limiting

Authentication endpoints (login, PIN login, refresh, device registration) are
rate-limited per IP: 60 requests / 60 s sliding window. Account lockout adds
5-failure → 15-minute lock per username.

## Employees (Phase 7 — employees.view / employees.manage)

| Method | Path | Notes |
|---|---|---|
| GET | `/employees?q=&page=` | search name/phone/job title; archived records excluded |
| POST | `/employees` | `{ full_name, phone?, email?, position?, hire_date?, notes?, user_id? }` |
| PATCH | `/employees/{id}` | same fields + `is_active?`, `user_id?`, `clear_user?` |
| DELETE | `/employees/{id}` | soft delete (history and audit survive) |

`user_id` optionally links the HR record to one login account; the unique
index guarantees an account backs at most one employee. Payroll data is not
part of the employee record (spec 24).

## Customers (Phase 7 — customers.view / customers.manage)

| Method | Path | Notes |
|---|---|---|
| GET | `/customers?q=&page=` | search name/phone/email |
| POST | `/customers` | `{ full_name, phone?, email?, notes? }` — phone unique when present |
| GET | `/customers/{id}` | single profile |
| PATCH | `/customers/{id}` | same fields + `is_active?` |
| DELETE | `/customers/{id}` | soft delete |

Profiles are basic contact data only: no loyalty points, balances or history
(loyalty is out of scope per spec 24).

## Shifts (Phase 7 — shifts.view / shifts.manage)

| Method | Path | Notes |
|---|---|---|
| GET | `/shifts/current` | `{ shift: {...} \| null }` — open shift with live totals |
| POST | `/shifts/open` | `{ opening_float, notes? }` — refused with `409` when one is already open |
| GET | `/shifts?page=` | history, newest first, with `collected_total` |
| GET | `/shifts/{id}` | shift with live totals |
| POST | `/shifts/{id}/close` | `{ counted_cash, notes? }` → stores expected/counted/variance |

A shift is an optional cash-drawer session (D-14). New orders and payments
record the open shift's id (`shift_id`); with no open shift they store NULL and
sales continue normally. Expected cash includes the opening float:
`float + cash received − cash refunds issued while open`; variance is
`counted − expected`. Closing a shift never generates a Z or resets the X/Z
window (D-15). WS: `shifts.opened`, `shifts.closed`.

## Reports center & export (Phase 8 — reports.view / reports.export)

| Method | Path | Notes |
|---|---|---|
| GET | `/reports/sales?from=&to=&group_by=day\|month` | period rows + period totals |
| GET | `/reports/products?from=&to=&limit=` | quantity/revenue per product (completed orders) |
| GET | `/reports/hours?from=&to=` | gross/orders by local hour of day |
| GET | `/reports/inventory` | current on-hand snapshot, value and low flag |
| GET | `/reports/purchases?from=&to=` | fully received POs grouped by supplier |
| GET | `/reports/financial?from=&to=` | gross/discount/tax/net, refunds, cash expected, by method |
| GET | `/reports/export?report=&format=csv\|xlsx&from=&to=` | file download (attachment) |

`from`/`to` are inclusive **local business dates** (`YYYY-MM-DD`) resolved with
`restaurant_settings.timezone`, so `/reports/financial` matches `/reports/x`
over the same window. Ranges are capped at 366 days. Financial aggregation uses
the same sources as the X report (completed payments in the window; refunds by
`voided_at`; drawer cash net of refunds).

Exports: CSV is UTF-8 **with BOM** and CRLF (Arabic in Excel); XLSX is a real
workbook built server-side. Reading requires `reports.view`; downloading
requires `reports.export` (a viewer role gets `403` on export).
