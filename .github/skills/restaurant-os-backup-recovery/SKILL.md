---
name: restaurant-os-backup-recovery
description: Use when changing Restaurant OS backups, PostgreSQL WAL/PITR, retention, restore workflows, disaster recovery, RPO/RTO, or operational monitoring.
---

# Restaurant OS Backup and Recovery

## Overview

A backup is useful only when it is intact, authorized, compatible, and restorable. Treat restore testing as an acceptance requirement, not an optional follow-up.

## When to Use

- Changing full/incremental backup jobs, WAL archiving, retention, or destinations
- Implementing backup integrity checks or PostgreSQL point-in-time recovery
- Changing restore validation, authorization, logging, or operator workflows
- Defining disaster-recovery readiness, RPO/RTO, or server monitoring

## Backup and Restore Rules

- Preserve the specified strategy: automatic full and incremental backups, PostgreSQL WAL archiving, PITR when a valid WAL chain exists, retention, integrity verification, and multiple destinations.
- Supported destination types include internal storage, external USB storage, NAS, and optional cloud destinations.
- Validate backup integrity and database-version compatibility before restore.
- Record each backup and restore operation and restrict restore access.
- Test actual restoration periodically. A backup file’s existence does not prove recoverability.
- Do not claim PITR unless the required backup and continuous WAL chain are available and verified.
- Do not select RPO or RTO numbers without the required hardware, data volume, and operational information. These objectives remain decisions for infrastructure design.
- Monitor the operational surfaces specified by the project: CPU, RAM, storage, LAN, PostgreSQL, Rust server, API, WebSocket, connected devices, background jobs, and printing services.

## Workflow

1. Identify the backup source, destination, database version, retention policy, and authorized operator.
2. Trace the complete restore path, including integrity checks, WAL availability, compatibility validation, and failure reporting.
3. Test backup and restore in a non-production environment using representative data.
4. Measure and report observed recovery results; do not infer RPO/RTO from configuration alone.
5. Add tests for invalid/corrupt backups, incompatible versions, missing WAL, denied restore access, and successful restore as appropriate.
6. Keep operational logs useful while excluding secrets and unnecessary sensitive data.

## Specification Gap

The supplied approved specification ends at the heading `14.2 Log` without defining logging requirements. Do not invent log formats, retention periods, or compliance guarantees from that incomplete section. Surface the gap for an owner decision when it affects the work.

## Verification

- Backup integrity and compatibility are checked before restore.
- Restore access is authorized and operations are logged.
- A real restore test—not merely a successful backup command—has been performed for readiness claims.
- PITR claims are supported by a verified WAL chain.
- RPO/RTO values are approved and evidence-based, not guessed.
- Monitoring covers the affected system components and reports actionable failures.

## Common Rationalizations to Avoid

| Rationalization | Response |
|---|---|
| “The backup job completed, so recovery is proven.” | Verify integrity and perform an actual restore. |
| “PITR is enabled, so any timestamp is recoverable.” | Confirm the backup and WAL chain cover the requested point. |
| “We need an RPO/RTO now; choose typical values.” | The spec requires hardware, data-volume, and operational context before setting targets. |
| “The logging section is obvious.” | The source ends before requirements are provided; obtain a decision instead of inventing policy. |

## Red Flags

- Restore is considered safe without an authorization check or compatibility validation.
- RPO/RTO targets are invented or presented as approved.
- PITR readiness is claimed without verified WAL continuity.
- Backups are never restored in a test, or restore outcomes are not recorded.
