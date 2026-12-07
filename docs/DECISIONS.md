# Recorded workflow decisions — D-1…D-27

The specification lists operations but does not fully define every transition
and financial policy (order-workflows skill: "request an owner decision rather
than inventing semantics"). The following decisions were required to complete
Phases 1–8 and the Showake redesign. Each is intentionally conservative,
reversible, and documented; none contradicts the approved baseline. Any owner
override replaces the decision here and in code/tests (adoption status:
[REMAINING-WORK.md](REMAINING-WORK.md) §3).

## D-1 Order state machine

```
draft ─→ held | submitted | cancelled
held  ─→ draft | submitted | cancelled
submitted ─→ completed (full payment) | cancelled (only if paid_total = 0)
completed, cancelled ─→ terminal
```

- `hold` only from draft; a submitted order is already with the kitchen, so
  holding it would confuse Phase-4 tickets. Resume returns held → draft.
- Cancelling a submitted order with payments is refused (`409`) — use the
  invoice cancellation (refund) flow instead. This prevents silently
  discarding settled money.

## D-2 Editing after kitchen submission

Spec test case 2 requires editing before AND after sending to the kitchen.
Added items and quantity/notes changes on non-void items are allowed while the
order is open (draft/held/submitted). Voiding keeps the row (`status=void`)
for auditability. Kitchen tickets are fired on submission; additions made
after submission are fired as new ticket items by the same KDS flow.

## D-3 Split semantics

`POST /orders/{id}/split` moves chosen quantities into a NEW order (status
draft) on the same table or a chosen one. Source items are reduced or removed;
line totals recomputed from stored unit price + modifiers; payments stay with
the source order. Splitting an order that already has payments is refused —
money must not follow items silently.

## D-4 Merge semantics

`POST /orders/{id}/merge` moves all live items and notes from the source into
the target and closes the source as `cancelled` with reason "merged into …"
(history preserved). Allowed only when BOTH orders have zero payments — a
merge-with-settlements needs an owner-approved accounting rule (Phase 6).

## D-5 Invoice cancellation = refund flow

`POST /invoices/{id}/cancel` voids the invoice, voids its completed payments
(`status=void`, voided_by/at/reason recorded), reopens a completed order to
`submitted`, and recomputes `paid_total` from non-void payments. Posted
financial history is never mutated. The ledger is posted inside the same
transaction: invoice and payment entries are reversed, never edited, and a
locked accounting period refuses the whole cancellation.

## D-6 Tax model for Phase 3

Single configurable rate on `restaurant_settings` (exclusive by default;
inclusive fully supported) applied to the discounted net. `orders.net_total`
is the taxable base (`total − tax`), so the invariant `total = net_total +
tax_total` holds for both models and the ledger balances in both.

**Deferred:** the full tax module (multiple rates, groups, exemptions) is NOT
implemented — see D-20. `products.tax_rate` and `tax_settings` exist in the
schema but recompute_totals reads only `restaurant_settings.tax_rate`; the UI
must not imply per-product rates.

## D-7 Device authorization bootstrap (ADR-004)

First device that logs in while NO authorized device exists is auto-authorized
and receives its device token in the login response (first-run convenience).
From the second device onward, login requires a registered + authorized device
token; revoking a device immediately kills its sessions.

## D-8 Discount bounds

Discounts are applied server-side. Percentage 0–100; cumulative discounts can
never exceed the subtotal (excess rejected); amounts stored as applied so
totals remain reproducible. Permission `orders.discount` gates every path.

## D-9 Payment-before-submission

Payments require the order to be `submitted` (or later). Draft/held orders
must be sent to the kitchen first — matches POS practice (quick-sale = create
→ submit → pay) and keeps the "sent to kitchen" timestamp meaningful.

## D-10 Analytics dashboard data mapping (Showake UI)

The redesigned admin dashboard follows an approved design brief (Showake /
"Dashboard V32" language). Two brief items needed a mapping decision:

- **"Total Customers" KPI** → rendered as **Team Members** (user count).
  The Phase 1–3 schema has no customer entity; showing a zero would be
  dishonest and inventing one is out of scope. The sidebar still lists
  *Customers* with an explicit "later phase" empty state, and the KPI can be
  renamed in the i18n dictionaries when the entity lands.
- **"Conversions gauge"** → **order completion rate** (completed ÷
  non-cancelled orders, current month) — the closest restaurant-meaningful
  conversion. The current, still-open month is drawn dimmed in the revenue
  chart.

Dashes of honesty: every dashboard number is server-computed
(`GET /reports/overview`, permission `reports.view`); the UI only formats.

## D-11 Inventory shortfall never blocks service

Completing an order deducts the linked ingredients (`product_ingredients` ×
item quantity) inside the completion transaction. When the balance would go
below zero the sale still completes — hospitality first — and the balance is
allowed to go negative. The UI is warned through the `inventory.low_stock`
WebSocket event, the item row is highlighted, and the shortfall is visible
in the movements ledger. An owner who prefers hard-blocking can flip the
policy once the settings module gains a toggle (recorded here as the default
until then).

## D-12 Inventory unit cost tracks the latest receipt

`inventory_items.cost_per_unit` is replaced with the received line's
`unit_cost` on every purchase receipt (no moving-average). This keeps the
field a faithful "what we last paid" reference for purchasing decisions;
per-line `stock_movements.unit_cost` preserves the full cost history for any
future valuation method. Food-cost margins remain out of scope (spec 24).

## D-13 X/Z window semantics

The counting window opens at the previous Z's `window_closed_at` (or the
epoch for the very first Z) and closes when a Z is generated. Aggregation is
server-side only:

- Sales: non-void payments joined to their order totals (gross, discounts,
  tax, net) — money is never recomputed from line items.
- Refunds: payments voided inside the window (invoice-cancellation flow),
  summed into `refunds_total` and excluded from live sales.
- Cash expected: every cash payment RECEIVED in the window (including ones
  voided later — the money did hit the drawer) minus cash refunds issued in
  the window, so the drawer reconciles even after same-window refunds.

A Z stores the snapshot with a sequential `z_number` and business date
resolved from `restaurant_settings.timezone`; X is a live read-only view of
the open window and never persists or resets anything. KDS ticket state
(`pending → cooking → ready`) is operational, not financial: bumping tickets
has no effect on the X/Z aggregation.

## D-14 Shifts are optional; one drawer session at a time

A shift is a cash-drawer session, not a precondition for selling. Orders and
payments store the id of the shift that was open when they happened, and NULL
when none was open — so a restaurant can ignore shifts entirely without
blocking a single sale. Only one shift may be open at a time (enforced by a
partial unique index); opening a second one is refused with `409`.
`opened_by` is the authenticated user, never a client-supplied id, so the
shift always matches the audit trail. An HR employee record is not required
to operate a shift.

Status transitions are `open → closed` only. Closing requires a counted cash
amount: expected cash = opening float + cash received under the shift − cash
refunds issued while it was open, and variance = counted − expected. There is
no reopen — a correction is a new shift, so both drawer snapshots survive.

## D-15 Shift close is independent from the X/Z window

Closing a shift never generates a Z, never resets counters and never changes
the X/Z window (D-13). The two concepts answer different questions: Z closes
the financial day/window; a shift reconciles one drawer session. A Z may be
generated while a shift is open, and a shift may be closed between Z reports.
Shift sales are attributed by `shift_id`; refunds are counted by `voided_at`
inside the shift's open window, so a refund issued later reconciles the later
drawer instead of rewriting a closed snapshot.

## D-16 General ledger: conservative chart of accounts, reversals only

The ledger posts only what the implemented flows actually produce, so no
account is invented for a business policy the specification leaves open:

| Event | Debit | Credit |
|---|---|---|
| Payment received | tender account (1000 cash / 1010 card / 1050 other) | 2200 customer deposits |
| Invoice issued | 2200 deposits, 4100 sales discounts | 4000 sales revenue, 2100 VAT payable |
| Purchase received | 1200 inventory | 2000 supplier payables |
| Invoice cancelled | reversal entry per payment and per invoice | — |

Rules: an entry must balance (otherwise `422` with the exact difference, and
the stored sum is re-verified inside the same transaction); a posted entry is
never edited, only reversed, once; generated entries carry their source
(`payment` / `invoice` / `purchase_receipt`) and the actor, with a partial
unique index preventing duplicate posting; locked accounting periods accept no
posting at all. **Cost of goods sold is deliberately not posted**: cost is
"last receipt" for purchasing reference (D-12), and inventing a valuation
(moving average / FIFO) would be a new accounting policy, not an
implementation detail. The chart is seeded but `is_system` accounts are not
editable — new accounts may be added.

## D-17 Scheduled backups keep themselves bounded

A schedule without retention eventually fills the disk and takes the database
down. Therefore: `backup_settings` has one row; enabling the schedule requires
at least one active retention rule (count and/or days); the in-process tokio
task ticks every minute, runs a dump when `now − last_run_at ≥ interval`, then
prunes. Retention keeps the newest N archives and removes archives older than
the day limit, deleting file and row together. Extra destinations are copied
after a successful dump and verified by SHA-256; a destination failure is
recorded per destination and never invalidates the primary archive. RPO/RTO
numbers are still **not** chosen here — they need the owner's hardware and data
volume (REMAINING-WORK §4).

## D-18 The installation wizard must be able to refuse

`ROS_SETUP_WIZARD=true` stops environment bootstrap and exposes `/setup` +
`POST /setup/initialize`. The endpoint works **only while no active user
exists**, re-checks that inside its transaction, and requires a password of at
least 10 characters; once an owner exists it is closed permanently (`409`).
Restaurant name, timezone, currency, tax model and locale are written in the
same transaction as the owner, so a half-configured installation cannot exist.
The page is self-contained HTML/CSS/JS with no external assets: a LAN
installation must be able to finish setup without internet access.

## D-19 PITR is reported, never asserted

Continuous archiving is a PostgreSQL server setting (`archive_mode=on` +
`archive_command`), not something the application can turn on safely at
runtime. The server therefore reports `archive_mode`, `wal_level`, archiver
counters and the number of **passed** restore drills, and `pitr_ready` is true
only when WAL archiving is on **and** a drill has actually passed. A drill is
a real `psql` restore of a real archive into a scratch database that is
inspected (migration version, tables, rows) and then dropped; the live
database is never touched. Restoring over the live database remains a manual,
offline operator step. No RPO/RTO claim is made anywhere.

## D-20 Baseline requirements deliberately deferred (v1.3)

The audit (reports/01–06) found that these baseline requirements are **not
implemented**. They are recorded here as explicit deviations instead of being
presented as delivered:

1. **TLS for LAN traffic.** *Addressed 2026-12-03*: native TLS is available
   (`ROS_TLS_CERT` + `ROS_TLS_KEY` → HTTPS + WSS, half a pair refuses to
   start). Plain HTTP remains the default and a TLS reverse proxy is still
   supported. `ROS_ALLOWED_ORIGINS` restricts CORS, not transport.
2. **Incremental backups / PITR.** The implemented backup is a full
   `pg_dump`. WAL archiving and point-in-time recovery remain PostgreSQL
   owner configuration plus a passing restore drill (D-19); no incremental
   chain is implemented.
3. **Warehouse-level inventory.** *Addressed by D-23*: stock is now scoped per
   warehouse (`warehouses` + `stock_levels`), with inter-warehouse transfers.
4. **Extended tax module.** One configurable rate; no tax groups, per-product
   rates or exemptions (see D-6).
5. **Full monitoring.** `/system/metrics` covers DB size/connections,
   sessions, orders, backups, print queue, ledger and — since D-21 — host CPU
   utilization, load average and RAM (`host`). Storage, LAN reachability,
   per-device health and a graphical monitor are still not implemented.
6. **Full print-job lifecycle.** *Addressed by D-22*: statuses are now
   `pending/retrying/sent/printed/failed/cancelled`, with cancel, retry and a
   recorded station/requester/print time.
7. **Device-bound app-type authorization.** *Addressed by D-21*: `kds` and
   `customer_display` sessions are now limited to their own route families.

## D-21 Device `app_type` bounds API access (F-29)

The session records which device opened it, so the auth middleware now loads
`devices.app_type` on every protected request and enforces a route boundary:

| app_type | Allowed |
|---|---|
| `admin`, `pos`, `waiter`, `reports` | no extra restriction — the user's permissions decide |
| `kds` | `/kds/**`, `/auth/**`, `/system/health`, `/ws` |
| `customer_display` | `GET` only on `/orders/**`, `/tables/**`, `/auth/**`, `/system/health`, `/ws` |

A session with no bound device (created before the gate) stays
permission-based. The boundary is enforced server-side in `rbac::app_type`; the
UI is unchanged, and the login response now reports `device_app_type` so a
client can explain a 403. Login accepts an optional `app_type` used only for
first-run bootstrap and rejects unknown values with 422. A device's type is
fixed at registration: to change it, revoke the device and register it again
(the admin console already offers revoke).

## D-22 Print-job lifecycle (D-20/6)

`print_jobs.status` gained `retrying` and `cancelled` (migration 0011). Rules:

- A direct LAN send that fails sets `retrying` for the first two attempts and
  `failed` on the third; a print agent (or the admin console) can retry either.
- `POST /print/jobs/{id}/cancel` is allowed from `pending/retrying/failed` and
  makes the job terminal: `mark` refuses to move a cancelled job.
- `POST /print/jobs/{id}/retry` accepts `failed/retrying/cancelled`, clears the
  error and re-queues (`pending`), then attempts the direct send again.
- Each job records `station_id` (kitchen tickets), `requested_by`, `sent_at`,
  `printed_at` and `cancelled_at/by`.

Routing is recorded, not enforced per physical printer: the deployment still
has one `ROS_PRINTER_HOST` (or one agent) and one spool, both documented in
ADR-005. Per-station printers would need a printer registry, which is not part
of this decision.

## D-23 Warehouse-scoped stock (H-6 / SPEC §10)

Stock moved from one global balance to a per-warehouse balance (migration 0012):

- `warehouses` holds the physical stores. Exactly one default (`MAIN`) is
  enforced by a partial unique index, and existing balances were seeded into it.
- `stock_levels` is the per-warehouse balance; `inventory_items.current_qty`
  stays the **global total** so existing reports, low-stock alerts and D-11
  keep working unchanged. The invariant `current_qty = SUM(stock_levels)` is
  maintained by every movement in the same transaction.
- Movements and purchase orders name a warehouse. A purchase receipt lands in
  the PO's warehouse; a transfer writes two movements (`out` + `in`) sharing
  one `ref_id`.
- Unlike a sale (D-11), a transfer **cannot** ship stock the source warehouse
  does not hold: it is refused `400` (a negative on-hand from selling is a
  service decision; a move between stores is a counting error). Recounts and
  write-offs accept a `warehouse_id` and default to `MAIN`.
- A warehouse's `code` is unique and normalised to uppercase; `is_default` is
  not client-editable, so exactly one default always exists.

## D-24 Explicit deployment mode gates TLS, CORS and bootstrap secrets (ROS-SEC-001/002, ROS-OPS-001)

`ROS_ENV` (`development` | `production`, defaulting to the build profile) decides
what "production" means, and production is fail-closed:

- Startup is refused without native TLS (`ROS_TLS_CERT`/`ROS_TLS_KEY`) **or** a
  declared trusted proxy (`ROS_TLS_PROXY=true`), and without an `https://`
  `ROS_PUBLIC_URL`. There is no silent HTTPS → HTTP fallback.
- `ROS_ALLOWED_ORIGINS` is mandatory; every entry must be a bare origin and a
  typo fails startup instead of being dropped by `filter_map`. Development keeps
  the logged permissive mode.
- `ROS_SETUP_WIZARD` is read before the bootstrap password decision: with the
  wizard on, `ROS_ADMIN_PASSWORD` is neither required nor used, so no default
  owner password can exist. With it off, a strong password (or the documented
  debug-only insecure default) is still required.

## D-25 Auth rate limits are per operation and per account (ROS-SEC-003)

The per-IP sliding window stays as the first layer; password login, PIN login,
refresh and setup each get their own documented limit on top of it. Expired
entries are pruned on every request, so the in-memory store stays bounded.
An additional per-account throttle (10 attempts / 5 minutes) slows guessing
without letting an attacker lock an account for long, and the database lockout
is now progressive (60 s doubling to a 15-minute cap) instead of a flat 15
minutes. PIN, password and refresh counters remain independent (F-28).

## D-26 Print jobs are leased, not read-and-marked (ROS-PRINT-001/002)

One queue with one state machine: `pending | retrying → claimed → sending →
sent | failed | retrying`. `POST /print/jobs/claim` leases jobs inside a
transaction with `FOR UPDATE SKIP LOCKED`, recording `claimed_by`, `claimed_at`
and `lease_expires_at`; a crashed worker's lease expires and the job becomes
claimable again. The direct sender claims the same way, so it can never race a
LAN agent. A `dedupe_key` (`kitchen_ticket:{id}` / `receipt:{id}`) makes the
same source document idempotent, while a manual reprint is a new explicit job
and always audited.

`sent` means the bytes reached the socket under the available confirmation
level — never that paper physically printed. The LAN agent therefore follows
the local Node write lifecycle (write callback / `finish`) instead of waiting
for the printer's `end` event, which many printers never send.

## D-27 Business time is IANA TZDB, not a fixed offset (ROS-LOC-001/002)

`restaurant_settings.timezone` is validated against `chrono-tz` when saved
(Settings, Setup) and read through the same TZDB; a stored value that no longer
parses degrades to UTC on read so reports stay available. Day windows are
resolved as local midnight → UTC with DST handling (gap resolves forward,
ambiguous resolves to the first occurrence), and grouping in SQL uses
`AT TIME ZONE` instead of `make_interval(secs => offset)`. A new Morocco
installation defaults to `MAD` and `Africa/Casablanca`; migration 0013 only
re-seeds the untouched default row of a database with no users and no
payments, so an existing installation's currency is never rewritten.

## D-28…D-32 — W4 policies signed at Sprint 0 (2026-12-07)

Adopted together with P3–P6 in the Sprint 0 decision session
(`docs/MASTER-PLAN.md` §2/§6 — the master plan uses this D-numbering; the
same content is mirrored as **P10–P14** in the table below). Full policy text
lives in `docs/PROPOSALS-W4.md`; implementation is scheduled **after v1.5.0**
and every item needs a fresh forward-only migration, ts-rs types, integration
tests and docs on landing.

| # | Policy | Scheduling |
|---|---|---|
| **D-28** (≡ P10) | COGS = moving weighted average, automatic balanced posting (5000 Dr / 1200 Cr) inside the order-completion transaction, margin in the financial report — **amends D-12/D-16** when it lands | v1.6.0 |
| **D-29** (≡ P11) | Advanced tax phase A (per-product `tax_rate` override) + phase B (by-rate report / Z summary) — **amends D-6** | v1.6.0, after 1.5.0 |
| **D-30** (≡ P12) | Customer display pairs via a **6-digit code valid 5 minutes** — completes the D-21 `customer_display` device story; build starts only after two weeks of field operation | v1.7.0 |
| **D-31** (≡ P13) | Loyalty stays **deferred** — conflicts with spec 24; any future adoption requires a documented scope amendment (new ADR) | out of scope |
| **D-32** (≡ P14) | Waiter standalone app stays **deferred** — covered inside POS | out of scope |

## Product decisions (P-series) — adopted by the owner, 2026-12-06

These mirror `docs/IMPROVEMENT-PLAN.md` §2 and gate the M2/M3 product
milestones. P1–P2 were required before any installer work; P7–P9 close the
gaps the 2026-12-06 productization audit surfaced. The **Sprint 0 decision
session (2026-12-07)** adopted P3–P6 and P10–P14 — the latter record the
`docs/PROPOSALS-W4.md` policies with their schedule as laid out in
`docs/IMPROVEMENT-PLAN.md` §8.3.

| # | Decision | Status |
|---|---|---|
| **P1** | The **All-in-One installer** is the default deployment mode (embedded PostgreSQL 17 + `ros-server` as a service + POS/Admin/KDS in one `RestaurantOS-Setup.exe`); separate-server and Docker/Linux stay documented advanced modes | ✅ Adopted 2026-12-06 — unblocks ADR-007/M2 |
| **P2** | **TLS on the LAN stays fail-closed with an automated path**: the installer generates a local CA (rcgen) + server certificate, adds the CA to the machine trust store, exports a `.cer` per station; plain-HTTP production remains refused | ✅ Adopted 2026-12-06 |
| **P7** | **Device-gate lockout recovery** (new — audit finding: zero authorized devices refuses every login with no API recovery): the installer prints a one-time recovery code stored with install records; `POST /setup/recover` accepts it once, re-authorizes a device, and writes a full audit trail | ✅ Adopted — implement in M2/C2 |
| **P8** | **LICENSE stays proprietary** ("all rights reserved") — consistent with D-1 (internal, non-commercial, no third-party distribution); revisited only if the owner ever chooses to distribute | ✅ Adopted — no file change needed |
| **P9** | **Backup encryption (age) is optional-but-recommended** for USB/NAS destinations, with an explicit warning that losing the passphrase loses the archive and a mandatory restore test right after enabling | ✅ Adopted — implement in M2/C1 |
| **P3** | Platform priority **Windows → Linux → macOS** | ✅ Adopted 2026-12-07 (Sprint 0) |
| **P4** | Rewrite `tools/print-agent` in **Rust** (~300 lines, same ROS-PRINT-001 lease contract) and bury it in the installer | ✅ Adopted 2026-12-07 (Sprint 0) |
| **P5** | Operational policies: 30-day rotating logs · daily backup with 14 retained · weekly USB copy · initial RPO 24h | ✅ Adopted 2026-12-07 (Sprint 0) |
| **P6** | Batch adoption of D-1…D-19 workflow decisions **as implemented** (faithful, documented, reversible) | ✅ Adopted 2026-12-07 (Sprint 0) |
| **P10** (≡ D-28) | W4-2 COGS: **moving weighted average** + automatic balanced posting (5000 Dr / 1200 Cr) inside the order-completion transaction, margin in the financial report — scheduled for **1.6.0** | ✅ Adopted 2026-12-07 (Sprint 0) |
| **P11** (≡ D-29) | W4-3 tax: phase A per-product tax-rate override + phase B by-rate report — after 1.5.0 | ✅ Adopted 2026-12-07 (Sprint 0) |
| **P12** (≡ D-30) | W4-4 customer display: **6-digit pairing code, 5-minute validity** is the pairing spec (completes the D-21 customer-display device story) — build starts only after two weeks of field operation | ✅ Adopted 2026-12-07 (Sprint 0) |
| **P13** (≡ D-31) | W4-1 loyalty: **deferred** — conflicts with spec 24 (out-of-scope list); any future adoption requires a documented scope amendment (new ADR) | ✅ Adopted 2026-12-07 (Sprint 0) |
| **P14** (≡ D-32) | W4-5 waiter standalone app: stays deferred — covered inside POS | ✅ Adopted 2026-12-07 (Sprint 0) |

Repo protections enabled the same day (public repository): secret scanning,
secret-scanning push protection, Dependabot security updates, and required
status checks on the `protect-main` ruleset (the 7 CI jobs).

**Sprint 0 session (2026-12-07):** the owner adopted the full Sprint 0 table
(`docs/IMPROVEMENT-PLAN.md` §8.3) — P3–P6 flipped from pending to adopted and
P10–P14 recorded the W4 policies above. With this, every product decision that
gates the v1.5.0 track is signed; the remaining owner-gated items are
operational (code-signing credential choice for M3, field-operation window
before P12 implementation).
