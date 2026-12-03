---
name: restaurant-os-architecture
description: Use when planning or changing Restaurant OS architecture, module boundaries, desktop applications, local-server deployment, or client connectivity.
---

# Restaurant OS Architecture

## Overview

Treat the approved Restaurant OS specification as the requirements baseline and the checked-out code as evidence of implementation. The system is a cross-platform local-server modular monolith: Tauri 2 desktop clients use a shared Rust backend and PostgreSQL over the local network.

## When to Use

- Choosing where a feature belongs or defining a module boundary
- Changing deployment, LAN connectivity, or client/server responsibilities
- Working across POS, KDS, Waiter, Administration, Reports, or Customer Display
- Proposing a new service, protocol, application, or offline behavior

## Architecture Rules

1. Keep the baseline a modular monolith. Do not split it into microservices without an explicit approved architecture change.
2. Keep clients off the database. All client reads and writes go through the shared backend and approved APIs.
3. Keep domain rules out of API handlers. Separate domain, application, infrastructure, API, and tests where appropriate.
4. Do not access another module's tables directly without a clear internal interface. Document module dependencies.
5. Use PostgreSQL transactions for financial and other sensitive multi-step operations.
6. Preserve the separate application responsibilities:
   - POS: orders, tables, invoices, payments, discounts, receipts.
   - KDS: kitchen tickets, stations, preparation state, timing.
   - Waiter: tables, order entry, kitchen submission, order state.
   - Administration: users, roles, catalog, tax, inventory, purchasing, employees, devices, backups, and system settings.
   - Reports: operational and financial reporting and exports.
   - Customer Display: items, prices, total, and payment state.
7. Keep presentation logic out of business rules. Reuse shared backend services and authorization rather than duplicating behavior per client.
8. Use gRPC only when a concrete requirement justifies it; REST is the specified API baseline.

## Connectivity Boundary

“Local-first” describes the local-server deployment and basic operation without internet access. It does **not** mean clients can keep transacting when disconnected from the local server.

- The local central server is the source of truth.
- Clients require the server/LAN for server-backed operations.
- Client Offline Mode and local order queues for later synchronization are explicitly out of scope.
- On reconnect, clients can reload authoritative state from the server; do not invent offline writes, conflict resolution, or sync guarantees.

Treat any request to add offline client behavior as a scope and architecture change. Surface the conflict with the approved baseline before implementation.

## Workflow

1. Read the relevant requirements and inspect the current repository structure before choosing a module.
2. Trace the full path: client action → API/use case → domain rule → persistence → event/job where applicable.
3. Prefer existing module interfaces and patterns. Do not create a new service or cross-module table dependency for convenience.
4. Confirm the change preserves each application’s responsibility and the local-server connectivity contract.
5. Record an architecture decision when changing a boundary, deployment assumption, or approved protocol.

## Verification

- The design still uses a shared backend and PostgreSQL; clients do not connect directly to the database.
- The change stays within the modular-monolith baseline unless an explicit decision says otherwise.
- Client behavior does not imply offline transactions or later synchronization.
- Module dependencies and application responsibilities remain clear.
- Tests cover the affected boundary and behavior; do not claim implementation status from the requirements document alone.

## Common Rationalizations to Avoid

| Rationalization | Response |
|---|---|
| “Local-first means the POS should queue orders offline.” | The specification explicitly excludes client offline mode and local order queues. Treat this as a requirements change. |
| “A small feature deserves a microservice.” | The approved baseline is a modular monolith; first use a clear module boundary. |
| “The desktop client can query PostgreSQL directly.” | Client data access must go through the shared backend/API. |
| “The spec says it, so it must already be implemented.” | Requirements and implementation are different evidence; inspect the current code and tests. |

## Red Flags

- A proposed offline queue, conflict-resolution mechanism, or client-side source of truth.
- Cross-module SQL access added without an interface or documented dependency.
- Business rules implemented only in an API handler or duplicated across clients.
- A new protocol or service with no explicit requirement or recorded decision.
