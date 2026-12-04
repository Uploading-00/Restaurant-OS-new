# Restaurant OS project skills

These skills are tailored to the **Restaurant OS — Master Development Specification v1.0**, marked “Approved Requirements Baseline”:

<https://docs.google.com/document/d/1WFYYqOpq-CjItHKeGvrqRUfK8q8qkCYfOySs7JfHnBs/edit>

| Skill | Use it for |
|---|---|
| [restaurant-os-architecture](./restaurant-os-architecture/SKILL.md) | Modular monolith, client/server boundaries, applications, and LAN/offline scope |
| [restaurant-os-api-realtime](./restaurant-os-api-realtime/SKILL.md) | REST contracts, WebSocket events, retries, and reconnect behavior |
| [restaurant-os-security-rbac](./restaurant-os-security-rbac/SKILL.md) | Authentication, central RBAC, sessions, devices, and sensitive data |
| [restaurant-os-order-workflows](./restaurant-os-order-workflows/SKILL.md) | POS, Waiter, KDS, table, order, and kitchen-ticket workflows |
| [restaurant-os-financial-integrity](./restaurant-os-financial-integrity/SKILL.md) | Orders, payments, double-entry accounting, inventory links, and financial reports |
| [restaurant-os-inventory-purchasing](./restaurant-os-inventory-purchasing/SKILL.md) | Warehouse stock, movements, suppliers, purchases, and supplier balances |
| [restaurant-os-printing](./restaurant-os-printing/SKILL.md) | Central print routing, job lifecycle, retries, and failure visibility |
| [restaurant-os-backup-recovery](./restaurant-os-backup-recovery/SKILL.md) | PostgreSQL backup, WAL/PITR, restore testing, and recovery objectives |
| [restaurant-os-product-readiness](./restaurant-os-product-readiness/SKILL.md) | The All-in-One installer plan (`docs/IMPROVEMENT-PLAN.md`), M0–M3 order, quality gates, and what stays out of scope |

## Baseline cautions

- “Local-first” means a local central server; it does not permit client-side offline transactions or order queues.
- Requirements in the Google Doc are not proof that a feature exists in the implementation. Inspect the repository and tests before making status claims.
- The source specification ends at the incomplete heading `14.2 Log`. Confirm logging requirements with the project owner rather than filling the gap by assumption.
