# ADR-007 — All-in-One installer as the default deployment mode (Windows first)

- **Status**: Proposed — needs the owner's approval of decisions P1 + P2
  (see `docs/IMPROVEMENT-PLAN.md` §2)
- **Date**: 2026-12-04 · **Milestone**: M2 (not before M0/M1 close)
- **Supersedes**: nothing · **Related**: D-24 (fail-closed production),
  D-18/D-24 (setup wizard is the only owner-creation path), ADR-005 (printing)

## Context

`docs/OPERATIONS.md` §9.4 states that an integrated installation (PostgreSQL +
server + applications together on one machine) is possible **only if it is
explicitly chosen as a documented product decision**. Today the installation
requires Docker, a hand-written `.env` with dozens of `ROS_*` variables,
`cargo run` and `npm install` — a developer install, not a product install.

The measurable goal (IMPROVEMENT-PLAN §0) is a single
`RestaurantOS-Setup.exe`: two clicks, at most three user decisions (language,
restaurant name, owner password), zero terminal, zero Docker, zero `.env`,
zero IP typing, first cash sale within 10 minutes, automatic start after
reboot, power-loss safe, self-updating, and restorable from inside the UI.

## Decision

1. **One Windows installer (NSIS via Tauri)** bundling PostgreSQL 17 binaries
   (`initdb` / `postgres` / `pg_dump` / `psql`, one matching version), the
   `ros-server` Windows service, a Rust print agent service, the POS/Admin/KDS
   applications and the offline WebView2 bootstrapper.
2. **Data lives in `%ProgramData%\RestaurantOS\data`** (not `Program Files`).
   The database listens on a random free port, loopback only, with a generated
   `scram-sha-256` password; `synchronous_commit = on`.
3. **Secrets are generated during install**, never documented defaults: a
   32+ byte JWT secret in an ACL-restricted file; nothing secret is logged.
4. **TLS stays fail-closed (P2)**: a local CA (10 years) and a server
   certificate are generated at install time and the CA is added to the
   machine trust store; other stations install the exported `.cer` with one
   click. A missing certificate is still a refusal to start, never a silent
   HTTP fallback.
5. **The setup wizard is the only owner-creation path** in this mode
   (D-18/D-24); the placeholder `ChangeMe.2024` disappears from the
   documentation and `.env.example` usage guidance.
6. **Server discovery is mDNS** (`_ros._tcp`); a new station sends a pairing
   request and an administrator approves it with one button. The security gate
   itself is unchanged (admin authorization + device token + audit event).
7. **Updates**: applications via `tauri-plugin-updater` with mandatory
   minisign signatures; the server via a signed binary replacement preceded by
   a mandatory `pg_dump` and followed by the existing version gate and a
   rollback on failed startup.
8. **Uninstall keeps data by default**, with an explicit, double-confirmed
   full-deletion option.

Separate-server deployment (mode B) and Docker/Linux (mode C) remain
supported and unchanged; they are documented as advanced modes.

## Consequences

- Meets the measurable goal: no Docker, no `.env`, no terminal on the
  restaurant machine.
- Bundled `pg_dump`/`psql` match the embedded server, so backups and restore
  drills work on a clean machine (they currently depend on host binaries).
- Installer size grows to roughly 100–150 MB; one UAC elevation at install.
- Requires an upgrade-over-existing-install test (Tauri v2 NSIS sidecar
  replacement is a known trap) and maintenance of the PostgreSQL bundle at
  major upgrades.
- Mode B must not regress: the existing CI suite covers it, so it acts as the
  guard.

## Rejected alternatives

SQLite (loses `NUMERIC` money, `FOR UPDATE SKIP LOCKED` printing leases, the
`psql` restore drill and the whole ledger design) · Docker Desktop as a
prerequisite (a non-technical owner will not install it) · plain HTTP on the
LAN (rejected on security grounds — P2) · Electron / microservices / a second
language.
