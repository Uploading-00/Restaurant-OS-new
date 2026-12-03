#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# Restaurant OS — Phase 10 packaging helper
#
# Builds the web bundles, then the Tauri desktop installers for the host OS.
# Run it on each target OS (bundles are not cross-compiled):
#
#   macOS    → .app + .dmg
#   Windows  → .msi (+ .exe NSIS)   [needs WiX / NSIS, installed by Tauri]
#   Linux    → .deb + .AppImage
#
# Usage:
#   scripts/package.sh                     # POS + Admin + KDS, default targets
#   scripts/package.sh pos                 # one app
#   scripts/package.sh admin dmg           # one app, explicit bundle targets
#   scripts/package.sh kds                 # Kitchen Display installer
#
# Everything lands in dist-packages/<os>/ for hand-off.
# ---------------------------------------------------------------------------
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

APP_ARG="${1:-all}"
BUNDLES="${2:-}"

case "$APP_ARG" in
  all|pos|admin|kds) ;;
  *) echo "usage: scripts/package.sh [all|pos|admin] [bundle targets]" >&2; exit 2 ;;
esac

need() {
  command -v "$1" >/dev/null 2>&1 || { echo "missing required tool: $1" >&2; exit 1; }
}

need node
need npm
need cargo

NODE_MAJOR="$(node -p 'process.versions.node.split(".")[0]')"
if [ "$NODE_MAJOR" -lt 20 ]; then
  echo "Node 20+ is required (found $(node -v))" >&2
  exit 1
fi

if [ ! -d node_modules ]; then
  echo "==> Installing JavaScript dependencies"
  npm ci
fi

case "$(uname -s)" in
  Darwin) OS_DIR="macos" ;;
  Linux)  OS_DIR="linux" ;;
  MINGW*|MSYS*|CYGWIN*) OS_DIR="windows" ;;
  *) OS_DIR="$(uname -s | tr '[:upper:]' '[:lower:]')" ;;
esac

OUT="$ROOT/dist-packages/$OS_DIR"
mkdir -p "$OUT"

echo "==> Typechecking workspaces"
npm run typecheck

if [ "$APP_ARG" = "all" ] || [ "$APP_ARG" = "pos" ]; then
  echo "==> Building POS web bundle"
  npm run build -w @ros/app-pos
fi
if [ "$APP_ARG" = "all" ] || [ "$APP_ARG" = "admin" ]; then
  echo "==> Building Admin web bundle"
  npm run build -w @ros/app-admin
fi
if [ "$APP_ARG" = "all" ] || [ "$APP_ARG" = "kds" ]; then
  echo "==> Building KDS web bundle"
  npm run build -w @ros/app-kds
fi

build_bundle() {
  local app="$1"
  echo "==> Packaging desktop app: $app"
  (
    cd "apps/$app"
    if [ -n "$BUNDLES" ]; then
      npm run tauri -- build --bundles "$BUNDLES"
    else
      npm run tauri -- build
    fi
  )
}

[ "$APP_ARG" = "all" ] || [ "$APP_ARG" = "pos" ] && build_bundle pos
[ "$APP_ARG" = "all" ] || [ "$APP_ARG" = "admin" ] && build_bundle admin
[ "$APP_ARG" = "all" ] || [ "$APP_ARG" = "kds" ] && build_bundle kds

echo "==> Collecting artifacts into $OUT"
for app in pos admin kds; do
  src="apps/$app/src-tauri/target/release/bundle"
  [ -d "$src" ] || continue
  mkdir -p "$OUT/$app"
  # Only the installable artifacts, never the intermediate build tree.
  find "$src" -type f \( -name '*.dmg' -o -name '*.msi' -o -name '*.exe' -o -name '*.deb' -o -name '*.rpm' -o -name '*.AppImage' \) \
    -exec cp {} "$OUT/$app/" \;
  if [ -d "$src/macos" ]; then
    cp -R "$src/macos"/*.app "$OUT/$app/" 2>/dev/null || true
  fi
done

echo
echo "Artifacts:"
find "$OUT" -maxdepth 2 -type f | sort
echo
echo "Reminder: signing/notarization (Windows certificate, Apple Developer ID)"
echo "is an owner-supplied step — see docs/RELEASE.md. Unsigned builds are"
echo "installable but show the OS trust prompt."
