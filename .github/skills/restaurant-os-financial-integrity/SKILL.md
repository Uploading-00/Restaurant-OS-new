---
name: restaurant-os-financial-integrity
description: Use when changing Restaurant OS orders, payments, invoices, accounting entries, purchasing, inventory movements, taxes, or financial reports.
---

# Restaurant OS Financial Integrity

## Overview

Treat every financial effect as an auditable, source-linked state transition. Preserve exact amounts, transaction atomicity, duplicate protection, and the approved double-entry accounting rules.

## When to Use

- Changing order totals, discounts, payments, refunds, invoices, or payment methods
- Creating or correcting journal entries or financial reports
- Connecting sales, purchases, supplier payables, taxes, expenses, or payroll to accounting
- Changing inventory movements that have financial consequences

## Financial Rules

- Use PostgreSQL `NUMERIC` for money; do not use floating-point types for financial values.
- Use transactions for multi-step financial operations.
- Apply double-entry accounting: total debits must equal total credits before an entry can be posted.
- Never edit a posted journal entry directly. Correct it through a documented reversing or corrective entry.
- Link each financial movement to its source, record the responsible user, and prevent the same source operation from posting twice.
- Support accounting periods and period closing; preserve the audit trail.
- Integrate sales, payments, expenses, purchases, supplier payables, taxes, discounts, and payroll only through documented accounting rules.
- The approved baseline has one accounting base currency. Foreign currencies may be displayed in reports, but multi-currency accounting and foreign-balance revaluation are out of scope.
- Recipes and food cost are out of scope. Do not claim precise ingredient cost or per-dish margin without reliable cost data.

## Workflow

1. Trace the business event from its originating order, payment, purchase, or adjustment through the accounting effect.
2. Define invariants before implementation: amount precision, debit/credit balance, source reference, actor, period, and duplicate behavior.
3. Perform related writes atomically. Identify what happens if any write fails or a request is retried.
4. Preserve immutable posted history; use reversal/correction flows rather than mutation.
5. Add tests for balanced and unbalanced entries, duplicate posting, transaction rollback, source traceability, and period restrictions as relevant.
6. Reconcile affected reports against the underlying posted entries.

## Verification

- Financial calculations use exact decimal storage and arithmetic.
- No unbalanced journal entry can be posted.
- Posted entries are immutable and corrections retain a traceable history.
- Repeated requests cannot duplicate a payment or accounting effect.
- Every financial effect is linked to its source and responsible actor.
- Tests cover atomicity, failure, and accounting invariants; reports agree with ledger data.
- No unsupported multi-currency, food-cost, or per-dish margin claim is introduced.

## Common Rationalizations to Avoid

| Rationalization | Response |
|---|---|
| “The values are small, so floating point is accurate enough.” | Use exact numeric money handling; rounding errors affect totals and reconciliation. |
| “Fixing a posted entry in place is simpler.” | Posted history is immutable; use an auditable reversal or correction. |
| “The API may be retried, but duplicates are unlikely.” | Protect the source operation from duplicate financial posting and test retries. |
| “We can estimate recipe cost from inventory totals.” | Recipes and food cost are out of scope; do not present unsupported per-dish margins. |

## Red Flags

- A payment or journal entry can be created twice from the same source action.
- A posting path can persist only part of a multi-step financial operation.
- Posted entries can be edited or deleted without an auditable correction.
- Reports use estimates while presenting them as precise food cost or profit.
