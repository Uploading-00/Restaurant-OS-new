/**
 * Recreates the isolated E2E database before the server starts.
 *
 * Playwright launches `webServer` before `globalSetup`, so the database must
 * exist before the server boots; this script is chained in front of it.
 * The development database is never touched.
 */
import { Client } from 'pg';

const dbName = process.env.E2E_DB_NAME ?? 'restaurant_os_e2e';
const adminUrl =
  process.env.E2E_ADMIN_DATABASE_URL ??
  'postgres://restaurant_os:restaurant_os@127.0.0.1:5432/postgres';

if (!/^[a-z_][a-z0-9_]*$/i.test(dbName)) {
  throw new Error(`refusing unsafe database name: ${dbName}`);
}

const client = new Client({ connectionString: adminUrl });
await client.connect();
try {
  await client.query(`DROP DATABASE IF EXISTS "${dbName}" WITH (FORCE)`);
  await client.query(`CREATE DATABASE "${dbName}"`);
  console.log(`[e2e] recreated database ${dbName}`);
} finally {
  await client.end();
}
