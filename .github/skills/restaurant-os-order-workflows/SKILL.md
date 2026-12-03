---
name: restaurant-os-order-workflows
description: Use when changing Restaurant OS POS, Waiter, KDS, table, order, kitchen-ticket, invoice, or order-status workflows.
---

# Restaurant OS Order Workflows

## Overview

Order behavior spans multiple applications but belongs to one shared server-side domain. Preserve a consistent, authorized order state across POS, Waiter, KDS, payments, and reporting.

## When to Use

- Creating, editing, holding, submitting, completing, or cancelling an order
- Transferring, splitting, or merging orders, tables, or bills
- Sending order items to kitchen stations or updating preparation state
- Changing discounts, payment, invoice, receipt, or order-history behavior

## Application Responsibilities

- POS manages orders, products, modifiers, quantities, kitchen notes, tables, bill split/merge, hold/resume, close, payments, permitted discounts, receipts, and authorized history.
- Waiter supports table viewing, order entry, kitchen submission, order status, and permission-controlled transfers.
- KDS receives tickets in real time, groups work by preparation station, shows notes and priority, updates preparation state, tracks elapsed time/delays, and sends status updates to POS.
- The backend is the shared source of truth; clients must not maintain independent authoritative order state.

## Workflow Rules

1. Trace each user action through server-side authorization, validation, the order domain operation, persistence, and any kitchen or payment effect.
2. Keep order and kitchen state changes auditable through the documented status-history entities.
3. Use server-side permissions for transfers, discounts, cancellations, refunds, and access to order history.
4. Treat payment and invoice operations as financial operations; use the financial-integrity skill for ledger and duplicate-posting rules.
5. Publish authorized realtime notifications only after the authoritative state change. Consumers must tolerate duplicate events and reload current state through REST after reconnect.
6. Require the local server for order operations. The approved requirements exclude offline order creation and local queues.
7. The specification lists operations and endpoints but does not fully define every transition, cancellation/refund policy, split/merge accounting rule, or kitchen re-fire behavior. Inspect implemented contracts and tests; request an owner decision rather than inventing semantics.

## Workflow

1. Identify the initiating application, actor permission, current state, requested transition, and affected records.
2. Identify all side effects: table status, kitchen ticket, payment, invoice, audit, and realtime event.
3. Make the state change and required database effects atomic where needed; protect retries against duplicate financial or kitchen effects.
4. Keep each client aligned with server state and provide a REST recovery path after realtime disconnect.
5. Test allowed and denied transitions, duplicate requests/events, failures between steps, and cross-application status updates.

## Verification

- The transition is permitted for the authenticated role and current order state.
- POS, Waiter, and KDS converge on server-authoritative state.
- Table, kitchen, payment, invoice, audit, and event side effects are consistent.
- Failed or repeated requests cannot silently duplicate a payment or kitchen submission.
- Disconnected clients do not create offline orders or claim later synchronization.
- Underspecified business behavior is escalated instead of silently invented.

## Common Rationalizations to Avoid

| Rationalization | Response |
|---|---|
| “The UI can update the order optimistically and treat it as saved.” | Show pending state if needed, but confirm authoritative persistence through the server. |
| “Submitting twice only creates a duplicate kitchen ticket.” | Duplicate tickets affect operations; define and test idempotent submission behavior. |
| “Transfer/split/merge semantics are obvious.” | The specification lists capabilities, not all rules; follow implementation evidence or get a decision. |
| “A network outage is rare, so save the order locally.” | Client offline order queues are explicitly out of scope. |

## Red Flags

- Clients disagree about current order or table state.
- Kitchen tickets are created without an authorized, persisted order transition.
- A retry causes duplicate tickets, payments, invoices, or status-history entries.
- A role check exists only in the UI.
- Unspecified refund, cancellation, or split/merge rules are assumed.
