/**
 * Runs once per Playwright run, before the test projects: a cached session from
 * an earlier run belongs to a database that no longer exists, so it is removed.
 * (The E2E database itself is recreated by `ensure-db.mjs`, which Playwright
 * chains in front of the server command.)
 */
import { mkdirSync, rmSync } from 'node:fs';
import { dirname } from 'node:path';
import { E2E_STATE_PATH } from './env';

export default async function globalSetup(): Promise<void> {
  mkdirSync(dirname(E2E_STATE_PATH), { recursive: true });
  rmSync(E2E_STATE_PATH, { force: true });
}
