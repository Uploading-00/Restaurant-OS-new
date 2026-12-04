#!/usr/bin/env node
// Release version gate — one source of truth: the VERSION file at the repo root.
//
// Every manifest that can end up in a shipped artifact must agree with it:
//   package.json (root) · apps/*/package.json · packages/*/package.json
//   apps/*/src-tauri/tauri.conf.json · server/Cargo.toml ([package].version)
//
// Usage: node scripts/check-versions.mjs   (CI: web job, and locally before a tag)
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const read = (relPath) => readFileSync(join(root, relPath), "utf8");

if (!existsSync(join(root, "VERSION"))) {
  console.error("VERSION file is missing at the repository root.");
  process.exit(1);
}

const expected = read("VERSION").trim();
if (!/^\d+\.\d+\.\d+$/.test(expected)) {
  console.error(`VERSION must be a bare semver (e.g. 1.4.0), got "${expected}".`);
  process.exit(1);
}

/** @type {Array<[string, string]>} */
const found = [];
const add = (label, version) => found.push([label, String(version).trim()]);

const pkgVersion = (relPath) => JSON.parse(read(relPath)).version;

add("package.json", pkgVersion("package.json"));

for (const group of ["apps", "packages"]) {
  for (const entry of readdirSync(join(root, group), { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const pkg = join(group, entry.name, "package.json");
    if (existsSync(join(root, pkg))) add(pkg, pkgVersion(pkg));

    const tauri = join(group, entry.name, "src-tauri", "tauri.conf.json");
    if (existsSync(join(root, tauri))) add(tauri, pkgVersion(tauri));
  }
}

// server/Cargo.toml — the [package] version only (dependency pins are ignored).
const cargo = read("server/Cargo.toml");
const cargoVersion = cargo.match(/^\[package\][\s\S]*?^version\s*=\s*"([^"]+)"/m)?.[1];
add("server/Cargo.toml", cargoVersion ?? "missing");

const mismatches = found.filter(([, version]) => version !== expected);
if (mismatches.length > 0) {
  console.error(`Version drift: VERSION says ${expected}, but:`);
  for (const [label, version] of mismatches) {
    console.error(`  - ${label}: ${version}`);
  }
  console.error("Update VERSION and every manifest together (see docs/IMPROVEMENT-PLAN.md §4.4).");
  process.exit(1);
}

console.log(`Version ${expected} is consistent across ${found.length} manifests:`);
for (const [label] of found) console.log(`  ✓ ${label}`);
