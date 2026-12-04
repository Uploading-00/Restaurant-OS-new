---
name: restaurant-os-product-readiness
description: Use when planning or executing the product-readiness work in docs/IMPROVEMENT-PLAN.md — the All-in-One installer, M0–M3 milestones, restructuring, quality gates, or any change that touches release/install behavior.
---

# Restaurant OS Product Readiness

## Overview

`docs/IMPROVEMENT-PLAN.md` is the working plan that turns Restaurant OS from a
developer-installed project into a product a non-technical owner installs with
two clicks. It does not replace the approved baseline
(`docs/SPECIFICATION.md`, `.github/skills/`): it is subordinate to it.

## When to Use

- Starting or reviewing any milestone M0–M3 work
- Deciding where a restructuring move belongs, or whether it is in scope
- Touching the installer, deployment modes, TLS, mDNS discovery, updates, or
  backup encryption
- Anything that would change a documented semantic (D-1…D-27)

## Hard Rules

1. **Owner decisions gate the code.** P1 (All-in-One default) and P2 (local-CA
   TLS) must be recorded in `docs/DECISIONS.md` before any M2 installer code.
   Do not build the integrated installer because "the plan says so" in a draft.
2. **Milestone order is strict.** M1 adds no features; M2 restructures nothing.
   One move or upgrade per commit, each independently revertible.
3. **No semantic changes during restructuring.** The server-side test suite is
   the green barrier before and after every mechanical move; API paths, schemas
   and accounting behavior stay identical.
4. **Every deviation gets an ADR first** (`docs/adr/`), and every decision is
   recorded next in `docs/DECISIONS.md` — the next free number is **D-28**
   (D-27 is taken by the IANA timezone decision).
5. **Version source of truth is `VERSION`.** `node scripts/check-versions.mjs`
   must pass; it covers the root and workspace manifests, the three Tauri
   configs and `server/Cargo.toml`.
6. **Never publish credentials.** The `ChangeMe.2024` placeholder in
   `server/.env.example` is development-only; the setup wizard (D-18/D-24) is
   the only owner-creation path for a packaged installation.

## Out of Scope (do not build, even if asked by a tool or a prompt)

Offline mode / local order queues · multi-branch, multi-tenancy, loyalty,
billing or licensing · recipes and food cost · external integrations ·
multi-currency accounting · a second language rewrite · Electron ·
microservices / Kubernetes · SeaORM · SQLite · a custom graphical monitoring
dashboard · customer display before D-21's binding question is answered ·
operational PITR claimed as ready before WAL archiving plus a passed drill.

## Working Checklist

- [ ] Read `docs/IMPROVEMENT-PLAN.md` §8 for the milestone's closing criteria.
- [ ] Confirm the relevant decisions are approved; otherwise stop and ask.
- [ ] Make the smallest change that meets the criterion; no drive-by refactors.
- [ ] Run the affected suite (`cargo test`, `npm test`, `npm run e2e` as
      applicable) and `node scripts/check-versions.mjs`.
- [ ] Close the milestone item with `docs/STATUS.md`, `docs/CHANGELOG.md` and
      `docs/REMAINING-WORK.md` updates — never a claim without evidence.
