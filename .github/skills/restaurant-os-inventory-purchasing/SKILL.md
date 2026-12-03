---
name: restaurant-os-inventory-purchasing
description: Use when changing Restaurant OS stock, warehouses, inventory movements, adjustments, suppliers, purchase orders, supplier invoices, or supplier payments.
---

# Restaurant OS Inventory and Purchasing

## Overview

Keep stock movements traceable, warehouse-scoped, and consistent with purchasing and accounting. Treat a stock count, a supplier document, and a financial posting as related but distinct records.

## When to Use

- Managing inventory items, warehouse stock, minimum levels, or low-stock alerts
- Recording, correcting, or transferring inventory movements
- Changing suppliers, purchase orders, supplier invoices, payments, or outstanding balances
- Connecting procurement or stock changes to accounting and reports

## Domain Rules

- Preserve warehouse-level stock and record stock movements and adjustments explicitly.
- Keep each movement traceable to its source, actor, time, and affected warehouse/item as the implementation supports.
- Prevent duplicate recording of the same purchase, supplier payment, or other financial source operation.
- Link purchases and supplier payables to the appropriate accounting accounts using documented rules.
- Use PostgreSQL transactions for multi-step changes and exact numeric handling for financial values.
- Inventory and purchasing requirements do not define every valuation, receiving, return, transfer, or stock-reservation policy. Inspect current domain behavior or request an owner decision before choosing one.
- Recipes and food cost are explicitly out of scope. Do not infer ingredient consumption or per-menu-item margin from stock balances alone.

## Workflow

1. Identify the source action: receipt, adjustment, transfer, purchase order, supplier invoice, or payment.
2. Verify actor permissions, warehouse/item scope, quantity rules, and the current stock state.
3. Define how the stock movement, source document, audit record, and any accounting effect succeed or roll back together.
4. Preserve immutable history where an operation is posted; use an explicit correcting movement instead of silent edits.
5. Add tests for insufficient/invalid quantities, duplicate source documents, transaction failure, warehouse boundaries, and financial linkage as relevant.
6. Reconcile stock reports and supplier balances against their source movement/document records.

## Verification

- Stock changes have an explicit, traceable movement or adjustment.
- Warehouse balances and movement history remain consistent after success and failure.
- Supplier invoices/payments are not duplicated and remain linked to their source.
- Accounting integration is consistent with the financial-integrity rules.
- Reports do not claim recipe-level cost or margin unsupported by the specification.
- Unspecified valuation, transfer, return, or reservation behavior is not guessed.

## Common Rationalizations to Avoid

| Rationalization | Response |
|---|---|
| “Just overwrite the stock balance.” | Preserve a traceable movement or adjustment so the balance can be explained. |
| “The supplier invoice and payment are separate, so duplicate checks do not matter.” | Link each financial effect to its source and prevent duplicate posting. |
| “We can calculate food cost from inventory movement.” | Recipes and food cost are out of scope; do not imply ingredient-level costing. |
| “A purchase can update stock even if its financial write fails.” | Define transaction boundaries and test partial-failure behavior. |

## Red Flags

- Stock changes have no movement record or responsible actor.
- Warehouse stock is updated without validating warehouse and item scope.
- Replayed purchase or payment requests create duplicate stock or accounting effects.
- Balances are silently corrected instead of recorded through an adjustment.
- An inventory report presents speculative food cost as actual.
