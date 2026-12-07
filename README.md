# Restaurant OS

**نظام إدارة المطاعم المتكامل — خادم محلي، بنية Modular Monolith**

Version 1.4.0 · Phases 1–9 implemented (Foundation · Security & Administration · POS Core · Kitchen & Printing · Inventory & Purchasing · Financial Close & Backups · Employees, Customers & Shifts · Reports Center & Export · General Ledger · Scheduled Backups & Verified Restore + Install Wizard · Warehouse-level inventory) · Scope v1.1: QR Menu + Self-Service Kiosk order channels (payment stays at the POS)

Restaurant OS is a professional restaurant management system built per the
*Master Development Specification v1.0* (Approved Requirements Baseline).
A central Rust server owns all data; Tauri 2 desktop clients connect over the
LAN through a versioned REST API and authorized WebSocket notifications.

## Technology stack (spec 1.1)

| Layer | Technology |
|---|---|
| Desktop runtime | Tauri 2 |
| Frontend | React 18 + TypeScript (Vite) |
| Backend | Rust (axum + SQLx, modular monolith) |
| Database | PostgreSQL 17 |
| API | REST under `/api/v1` |
| Real-time | WebSocket (`/api/v1/ws`) |
| UI | "Showake" design system · light/dark themes · Arabic (RTL, default) · English · French scaffold |
| Deployment | Local server — Windows / macOS / Linux |

## Implemented in this delivery (Phases 1–9 + General Ledger)

- **Phase 1 — Foundation**: monorepo, Rust server (axum), embedded SQLx
  migrations, standard response envelope with request IDs, structured
  logging, CORS, Docker Compose for PostgreSQL, CI pipeline.
- **Phase 2 — Security & Administration**: password + PIN login (argon2id),
  rotating refresh sessions, account lockout, device registration and
  authorization gate, central RBAC (roles/permissions catalog seeded),
  per-user permission overrides, session management & revocation, audit logs,
  users/roles/devices administration.
- **Phase 3 — POS Core**: categories, products, modifiers, sections & tables
  with status history, full order lifecycle (create → submit → hold/resume →
  complete/cancel, transfer/split/merge), server-side totals with NUMERIC
  money and tax model, permission-gated discounts, idempotent payments with
  unique `(order_id, idempotency_key)` protection, sequential invoices
  (`INV-YYYY-NNNNNN`), invoice cancellation = payment-void refund flow,
  WebSocket events for orders/tables/payments/devices.

**Verified**: 44 hand-written unit tests (+134 generated ts-rs type-export
tests) + 29 integration tests (real PostgreSQL) + 6 money property tests + 1
schema-upgrade test
covering the spec 18.2 critical cases plus the Phase 4–8 flows (KDS bump/recall,
ingredient consumption, PO receiving, X/Z close, backup lifecycle, shift
reconciliation, employee/customer CRUD, report aggregation + CSV/XLSX export
permissions), plus a browser-driven UI walkthrough (see `docs/screenshots/`).

- **Phase 4 — Kitchen & Printing**: KDS stations with per-order/per-station
  tickets, item & ticket bumping, recall, re-fire of items added after
  submission (D-2), a dedicated touch-first KDS app (WebSocket-live), ESC/POS
  builders (receipts, kitchen tickets, X/Z sheets, CP1256 Arabic), a print
  job spool with best-effort LAN send (ADR-005) and reprint support.
- **Phase 5 — Inventory & Purchasing**: inventory items in base units with a
  full movements ledger, product↔ingredient links, automatic consumption on
  order completion (D-11: shortfall warns, never blocks), recount/waste,
  low-stock events, suppliers and purchase orders with partial receiving
  (D-12: last-receipt cost tracking).
- **Phase 6 — Financial close & backups**: live X report, transactional Z
  close with sequential numbering and window reset (D-13), refund-aware cash
  reconciliation, Z history; pg_dump backups with size/sha256 registry,
  download and delete (restore stays a documented manual step).
- **Phase 7 — Employees, customers & shifts**: staff master file with an
  optional single login link, optional cash-drawer shifts (one open at a time)
  with automatic `shift_id` attribution on orders/payments and float-aware
  close reconciliation (D-14/D-15), and basic customer profiles — no loyalty
  points (spec 24). New Administration screens for all three.
- **Phase 8 — Reports center & export**: six server-computed reports (sales,
  products, hours, inventory, purchases, financial) over local business dates,
  financial totals matching the X/Z sources, and CSV (UTF-8 BOM) / real XLSX
  downloads gated by `reports.export`. New Reports screen in Administration.
- **General ledger (spec §9 finance, D-16)**: double-entry journal with a
  conservative chart of accounts, automatic postings inside the source
  transaction (payment, invoice, purchase receipt, invoice-cancellation
  reversals), unbalanced entries refused with the exact difference, one entry
  per source document, reversals only for corrections, locked accounting
  periods, trial balance and a Ledger screen in Administration.
- **Phase 9 — Scheduled backups & verified recovery**: in-process schedule with
  retention (count/days), digest-verified copies to extra destinations
  (USB/NAS), a **real restore drill** that restores an archive with `psql` into
  a scratch database, checks schema version and row counts, records the result
  and drops the scratch DB, honest PITR reporting (never `ready` without WAL
  archiving + a passed drill), first-run **installation wizard**
  (`ROS_SETUP_WIZARD=true` → `/api/v1/setup`), and operational monitoring in
  `/system/metrics` + the Settings screen. An optional LAN **print agent**
  lives in `tools/print-agent`.

## Not yet implemented (later phases per roadmap 21)

Operational PITR (needs `archive_mode` on PostgreSQL itself; the server only
reports readiness), and Phase 10 packaging: the tooling, icons, bundle metadata
and release checklist are in place (`scripts/package.sh`, `docs/RELEASE.md`),
but signed `.msi`/`.deb`/`.dmg` builds plus a clean-machine install test need
the owner's hardware and certificates. Out of scope by the baseline: client offline mode,
offline queues, multi-branch, multi-tenancy, recipes/food-cost, loyalty,
external integrations, multi-currency accounting (spec 24).

## Quick start

### 1. PostgreSQL

```bash
docker compose up -d          # postgres:17 on localhost:5432
```

Or use an existing server — the database must exist; migrations run
automatically at server startup.

### 2. Central server (Rust)

```bash
cd server
cp .env.example .env          # adjust credentials + ROS_JWT_SECRET
cargo run --release           # applies migrations, bootstraps the owner
```

The server listens on `0.0.0.0:8080` and answers
`GET /api/v1/system/health` for LAN reachability checks.

First start creates the bootstrap owner account (`ROS_ADMIN_USERNAME` /
`ROS_ADMIN_PASSWORD`) and auto-authorizes the first logging device, handing
its device token to that client (ADR-004). Later clients must register
(Administration → Devices) and be authorized before they can log in.

### 3. Desktop applications

```bash
npm install

# Web development (Vite dev servers)
npm run dev:pos               # http://localhost:5173
npm run dev:admin             # http://localhost:5174
npm run dev:kds               # http://localhost:5175
npm run dev:qr                # http://localhost:5176
npm run dev:kiosk             # http://localhost:5177

# Production builds (Vite + TypeScript checks)
npm run build

# Tauri desktop shells (requires Rust + system webview deps, see Tauri docs)
cd apps/pos    && npm run tauri dev
cd apps/admin  && npm run tauri dev
```

In each client, set the server address on the login screen
(e.g. `http://192.168.1.10:8080`) — credentials persist per device.

### Default login

| Field | Value |
|---|---|
| Server | `http://localhost:8080` |
| Username | `owner` (`ROS_ADMIN_USERNAME`) |
| Password | your own `ROS_ADMIN_PASSWORD` (10+ chars), or `ROS_SETUP_WIZARD=true` and create the owner at `/setup` |

The `ChangeMe.2024` value in `server/.env.example` is a development-only
placeholder — set your own password before any real use, or let the setup
wizard create the owner so no default password exists (D-18/D-24).

## Repository layout

```
restaurant-os/
├── server/                 # Rust central server (axum + SQLx + migrations)
│   ├── migrations/         # 0001–0019 (foundation → security → POS → KDS/printing
│   │                       #   → inventory/purchasing → finance/backup → HR/shifts
│   │                       #   → ledger → maintenance → financial integrity →
│   │                       #   app_type → order sources → device channels →
│   │                       #   warehouses → restore kind)
│   ├── src/                # auth, rbac, catalog/{products, tables, inventory,
│   │                       #   purchasing}, orders (+ device_channel), payments,
│   │                       #   invoices, kds, printing, reports/{sales, center,
│   │                       #   financial}, ledger, hr, shifts, backup, settings,
│   │                       #   system/{health, metrics, ws, install}, config,
│   │                       #   error, events, money, time, host, audit
│   └── tests/              # integration (real PostgreSQL) + upgrade + money properties
├── apps/
│   ├── pos/                # POS Tauri 2 app (React + Vite + src-tauri)
│   ├── admin/              # Administration Tauri 2 app
│   ├── kds/                # Kitchen Display Tauri 2 app
│   ├── qr/                 # QR Menu (web, per-table order channel)
│   └── kiosk/              # Self-Service Kiosk (web, self-order)
├── packages/
│   ├── types/              # API contract types — generated from Rust (ts-rs) + CI drift gate
│   ├── api-client/         # REST/WS client (refresh, device, reconnect)
│   ├── ui/                 # "Showake" design system: light/dark, RTL-aware (spec 15.3 + docs/UI-DESIGN.md)
│   └── i18n/               # ar/en/fr resources + formatters
├── e2e/                    # Playwright browser suite (19 spec files)
├── scripts/                # package.sh · version gate · supply-chain gate · icons
├── tools/                  # print-agent (LAN) · loadtest
├── docs/                   # INDEX (فهرس) · SPECIFICATION · STATUS · REMAINING-WORK
│                           # OPERATIONS · TESTING · CHANGELOG · API · WEBSOCKET
│                           # ARCHITECTURE · ERD · UI-DESIGN · DECISIONS · adr/
│                           # IMPROVEMENT-PLAN · SCOPE-UPDATE-v1.1 · PROPOSALS-W4
├── .github/
│   ├── skills/             # project skills package (unchanged, authoritative)
│   └── workflows/          # CI: 7 jobs — server · sqlx-offline · supply-chain · web
│                           #   · e2e (Playwright) · security-audit · coverage
└── docker-compose.yml      # local PostgreSQL
```

## Documentation

- [docs/INDEX.md](docs/INDEX.md) — **فهرس الوثائق — ابدأ من هنا**
- [docs/SPECIFICATION.md](docs/SPECIFICATION.md) — خط الأساس المعتمد للمتطلبات (المستند المرجعي الأول؛ النص الحرفي في `.github/skills/`)
- [docs/STATUS.md](docs/STATUS.md) — **لقطة تاريخية** لتسليم المراحل 1–9؛ الحالة الحية في [IMPROVEMENT-PLAN.md §8.2](docs/IMPROVEMENT-PLAN.md)
- [docs/REMAINING-WORK.md](docs/REMAINING-WORK.md) — ما تبقّى: تغليف منصات المرحلة 10، PITR التشغيلي، القرارات المعلّقة، فجوات المواصفة
- [docs/IMPROVEMENT-PLAN.md](docs/IMPROVEMENT-PLAN.md) — خطة التحسين والجاهزية المنتجية (M0–M3، المثبّت المتكامل، القرارات P1–P6)
- [docs/OPERATIONS.md](docs/OPERATIONS.md) — دليل التشغيل: المتغيرات، العمليات اليومية، الاستعادة، استكشاف الأخطاء
- [docs/TESTING.md](docs/TESTING.md) — الاختبارات والتحقق (44 وحدة + 134 مولّدة + 29 تكامل + 64 E2E)
- [docs/RELEASE.md](docs/RELEASE.md) — تغليف المرحلة 10، التوقيع، وقائمة QA قبل الإطلاق
- [docs/CHANGELOG.md](docs/CHANGELOG.md) — سجل الإصدارات
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — system, modules, boundaries
- [docs/API.md](docs/API.md) — REST endpoints, envelope, auth flow
- [docs/WEBSOCKET.md](docs/WEBSOCKET.md) — events, envelope, reconnect rules
- [docs/ERD.md](docs/ERD.md) — database diagram
- [docs/DECISIONS.md](docs/DECISIONS.md) — recorded workflow decisions (D-1…D-27)
- [docs/adr/](docs/adr/) — architecture decision records
- [.github/skills/](.github/skills/) — project skill pack for agent-driven work (verbatim baseline)

## Development principles (spec 26)

1. Data integrity first, then accounting correctness, server stability,
   security, printing/backup reliability — then UX and performance.
2. The modular monolith stays one deployable; clients never touch PostgreSQL.
3. Any decision that deviates from the spec is recorded as an ADR before it
   is adopted.
