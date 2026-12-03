# Restaurant OS — Architecture (v1.3 — Phases 1–9)

Status: implemented and verified · Baseline: Master Development Specification v1.0

## 1. System shape

Local-server modular monolith. One Rust process owns all business logic and
the PostgreSQL connection; desktop clients are thin Tauri 2 shells that speak
REST + WebSocket over the LAN.

```
POS / Admin (Tauri 2, React)
        │  REST /api/v1  +  WS /api/v1/ws (LAN)
        ▼
Central Rust server (axum, modular monolith)
├── auth/       password+PIN login, sessions, device gate, bootstrap
├── rbac/       users, roles, permissions, devices, audit viewer
├── products/   categories, products, modifiers
├── tables/     sections, tables, status history
├── orders/     lifecycle, items, discounts, transfer/split/merge
├── payments/   idempotent settlements (service shared by handlers)
├── invoices/   sequential invoices, cancellation/refund flow
├── system/     health (public), metrics, WebSocket hub
└── core infra: config, error envelope, request-id, events hub, audit
        ▼
PostgreSQL 17 (NUMERIC money, UUID PKs, TIMESTAMPTZ)
```

## 2. Layering rules (spec 4.1)

Every domain follows the same split:

- **service.rs** — domain rules and state transitions, all database access in
  transactions. Example: `orders/service.rs` owns the state machine,
  `recompute_totals`, table occupy/release, invoice sequencing.
- **mod.rs (handlers)** — extraction, permission checks via `auth.require()`,
  delegation to services, event publication after commit. No business rules
  in handlers.
- **events.rs** — notifications published only after the authoritative write
  commits; subscribers receive only channels their permissions allow.

Cross-module access goes through service APIs (`payments/service.rs` calls
`orders::service` helpers) — never direct table pokes across modules.

Phase 4–6 domains follow the same split: `kds.rs` (ticket firing is a
library called from the orders transaction), `printing/` (ESC/POS builders +
spool, ADR-005), `inventory.rs` (ledger helpers shared with purchasing),
`purchasing.rs`, `finreports.rs` (X/Z aggregation, D-13) and `backup.rs`
(pg_dump registry). Inventory consumption and ticket firing hooks run inside
the caller's transaction — order completion and payment settlement stay
atomic end-to-end.

## 3. Clients are not trusted

- No SQL from clients; every read/write crosses the REST boundary.
- Every protected route passes `auth_mw`: JWT → session liveness (revocation
  binds at `sid`) → user active → effective permission set reloaded from the
  database per request (role grants − user denials + user grants).
- `AuthContext.require("orders.create")` is the primary authorization mechanism;
  `require_any([...])` covers endpoints shared by two roles (e.g. complete order);
  nothing is checked in the UI alone.
- Devices: registration → administrator authorization → device token required
  on login once an authorized device exists (bootstrap on first run, ADR-004).

## 4. Financial integrity (financial-integrity skill)

- Money is `NUMERIC(12,2)` in PostgreSQL and strings over JSON; arithmetic
  uses `rust_decimal` with half-up rounding to 2 dp.
- `orders_service::recompute_totals` is the single writer of order money
  columns: subtotal (Σ live item lines) − discounts + tax (exclusive or
  inclusive per settings).
- Payments: single settlement path in one transaction; idempotency key unique
  per order at the storage layer AND checked first at the domain layer, so a
  replay of a settled order returns the original payment instead of erroring.
- Full settlement completes the order and issues the invoice atomically; the
  invoice number comes from a locked `invoice_sequences` row.
- Invoice cancellation voids payments and reopens the order — posted history
  is never mutated (documented decision, `docs/DECISIONS.md`).

## 5. Connectivity contract (architecture skill)

- The central server is the only source of truth; there is no client offline
  mode and no local queue. Losing the LAN stops server-backed operations.
- WebSocket events are notifications only — no replay guarantee. On reconnect
  the clients re-fetch authoritative state via REST (see `api-client`).
- Order mutations carry optimistic locking (`version` column); a stale write
  returns `409 STALE_VERSION` and the UI reloads.

## 6. Localization & UI (spec 15)

- Arabic is the default UI language with RTL direction; English is complete;
  French scaffolds to English until translated.
- One shared component library (`@ros/ui`) — dark theme, logical CSS
  properties for RTL/LTR, loading/empty/error states, toasts, dialogs.
- Locale-aware money/date/number formatting via `Intl`.

## 7. Failure & recovery behavior

- Server startup runs embedded migrations and refuses any schema older than
the newest embedded migration (not just the Phase-3 baseline)
  (spec 5.3 version gate).
- Health endpoint (`/system/health`, unauthenticated) reports DB liveness for
  the clients' pre-login reachability check.
- Rate limiting (per IP sliding window) protects authentication endpoints;
  account lockout (5 failures → 15 min) protects credentials; both audited.
- Audit trail: auth events, user/role/device changes, order transitions,
  discounts, payments, invoice cancellations — with actor, IP, request id.
