# ADR-008 — No `.sqlx` offline cache; lockfile + cargo-deny are the gates

- **Status**: Accepted
- **Date**: 2026-12-04 · **Milestone**: M1
- **Supersedes**: nothing · **Related**: ADR-007, IMPROVEMENT-PLAN §3 (M1-أ)

## Context

The plan's M1-أ asks for `cargo sqlx prepare` + `SQLX_OFFLINE=true` so the
server can be built without a database. The premise is sqlx's compile-time
query checking: `sqlx::query!`, `query_as!`, `query_scalar!`, `query_file!`
read the schema at build time and persist their results in a `.sqlx/` cache.

This codebase does not use them. Verified with `grep -rn "sqlx::query!|query_as!|
query_scalar!|query_file" server/src server/tests`: zero hits. Every query is
runtime `sqlx::query(...)` / `sqlx::query_as::<_, T>(...)`, and `sqlx::Row`
column extraction. The only sqlx macro in use is `sqlx::migrate!("./migrations")`,
which embeds migration files from disk at compile time and needs no database.

Adding a `.sqlx/` directory now would produce an empty cache and a gate that
cannot fail — a green check that proves nothing.

## Decision

1. Do **not** add `cargo sqlx prepare`, `.sqlx/`, or `SQLX_OFFLINE`. The
   `server` build already requires no database; CI proves it by compiling and
   running the suite against a disposable PostgreSQL service.
2. The real supply-chain/CI gates for M1-أ are:
   - `--locked` on every `cargo clippy` / `cargo test` invocation, so a change
     that silently drifts `Cargo.lock` fails CI instead of being regenerated;
   - `cargo deny check` (advisories · licences · bans · sources) configured in
     `server/deny.toml`, sharing the advisory triage in `server/.cargo/audit.toml`;
   - the existing `cargo clippy --all-targets -- -D warnings`.
3. If a compile-time query macro is ever introduced, this ADR is superseded:
   that PR must add `.sqlx/` via `cargo sqlx prepare`, commit it, and set
   `SQLX_OFFLINE=true` in CI. A reviewer rejecting such a PR without the cache
   is the enforcement point until then.

## Consequences

- No new build artifact and no schema-connection requirement in CI.
- Type/schema drift between SQL strings and tables is not caught at compile
  time; the integration suite (25 tests on real PostgreSQL) is the guard, which
  is why it must stay green before and after every mechanical move.
- `cargo-deny` now fails the build on a GPL/AGPL dependency or an unpatched
  advisory, which the previous pipeline did not enforce.
