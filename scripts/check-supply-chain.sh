#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# Restaurant OS — supply-chain gate (cargo-deny)
#
# One command, four checks over server/Cargo.lock, policy in server/deny.toml:
#   advisories  unpatched RustSec vulnerabilities (triage: server/.cargo/audit.toml)
#   bans        wildcard requirements, denied crates, duplicate majors (warn)
#   licenses    permissive licences only — any copyleft dependency fails
#   sources     crates.io only — no unknown registries or git checkouts
#
# The four checks are named explicitly so adding a fifth category in a newer
# cargo-deny cannot change what this gate enforces silently. CI runs this exact
# script (job `supply-chain`), so a local pass means the gate passes.
#
# Usage:
#   scripts/check-supply-chain.sh            # refresh the advisory DB, then check
#   scripts/check-supply-chain.sh --offline  # cached advisory DB only (no network;
#                                            # fails if nothing is cached yet)
#   CARGO_DENY_OFFLINE=1 scripts/check-supply-chain.sh
# ---------------------------------------------------------------------------
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
offline=0

for arg in "$@"; do
  case "$arg" in
    --offline) offline=1 ;;
    -h | --help)
      sed -n '2,22p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "unknown argument: $arg (try --help)" >&2
      exit 2
      ;;
  esac
done

if [ "${CARGO_DENY_OFFLINE:-0}" = "1" ]; then
  offline=1
fi

if ! command -v cargo-deny >/dev/null 2>&1; then
  cat >&2 <<'EOF'
cargo-deny is not installed. Install it with one of:
  cargo install cargo-deny --locked
  brew install cargo-deny
EOF
  exit 1
fi

deny_args=(check advisories bans licenses sources)
if [ "$offline" = "1" ]; then
  deny_args=(--offline "${deny_args[@]}")
  echo "cargo-deny: offline — using the cached RustSec advisory database"
fi

cd "$root/server"
cargo deny "${deny_args[@]}"
echo "cargo-deny: advisories · bans · licenses · sources — ok"
