/**
 * Playwright configuration for the browser E2E suite.
 *
 * Servers started by Playwright:
 *  - the real Rust server against a throwaway PostgreSQL database (`restaurant_os_e2e`),
 *  - the Administration, POS and KDS Vite dev servers on their own ports.
 *  - the roles/permissions project runs last so its cashier session observes
 *    the catalog and orders the earlier projects created.
 *
 * The suite uses the installed Chrome channel by default so no browser download
 * is required; set E2E_BROWSER_CHANNEL=chromium to use Playwright's own build.
 */
import { defineConfig } from '@playwright/test';
import {
  E2E_API_PORT,
  E2E_API_URL,
  E2E_DATABASE_URL,
  E2E_KDS_PORT,
  E2E_KDS_URL,
  E2E_POS_PORT,
  E2E_POS_URL,
  E2E_QR_PORT,
  E2E_QR_URL,
  E2E_UI_PORT,
  E2E_UI_URL,
} from './env';

const ALLOWED_ORIGINS = [E2E_UI_URL, E2E_POS_URL, E2E_KDS_URL, E2E_QR_URL].join(',');

export default defineConfig({
  testDir: '.',
  // Each project narrows this to its own file(s).
  testMatch: ['**/*.spec.ts', '**/*.setup.ts'],
  globalSetup: './global-setup.ts',
  outputDir: './.artifacts',
  fullyParallel: false,
  workers: 1,
  retries: 0,
  timeout: 90_000,
  expect: { timeout: 15_000 },
  reporter: [
    ['list'],
    // Machine-readable summary next to the traces: CI uploads it on failure.
    ['json', { outputFile: 'e2e/.artifacts/results.json' }],
  ],
  use: {
    baseURL: E2E_UI_URL,
    channel: process.env.E2E_BROWSER_CHANNEL ?? 'chrome',
    viewport: { width: 1280, height: 900 },
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
  },
  projects: [
    // Signs in once: the fresh installation auto-authorizes the first device.
    { name: 'setup', testMatch: /auth\.setup\.ts/ },
    // Seeds the catalog/tables and provisions the POS/KDS devices.
    { name: 'seed', testMatch: /seed\.setup\.ts/, dependencies: ['setup'] },
    {
      name: 'admin',
      testMatch: /(dialogs|inventory|purchasing|ledger|shifts)\.spec\.ts/,
      dependencies: ['setup'],
      use: { storageState: 'e2e/.auth/state.json' },
    },
    {
      // Writes the restaurant's legal identity and reloads to prove the save
      // reached the server. Only these four fields change, so nothing that
      // later projects read (name, currency, tax) is affected.
      name: 'settings',
      testMatch: /settings\.spec\.ts/,
      dependencies: ['setup'],
      use: { storageState: 'e2e/.auth/state.json' },
    },
    {
      // The staff master file starts empty and the spec creates, edits and
      // archives its own employee, so nothing leaks into the later projects.
      name: 'employees',
      testMatch: /employees\.spec\.ts/,
      dependencies: ['seed'],
      use: { storageState: 'e2e/.auth/state.json' },
    },
    {
      // The customer book starts empty and the spec creates, edits and archives
      // its own profile, so nothing leaks into the later projects.
      name: 'customers',
      testMatch: /customers\.spec\.ts/,
      dependencies: ['seed'],
      use: { storageState: 'e2e/.auth/state.json' },
    },
    {
      // Needs the seeded category/product; creates and deletes its own rows, so
      // it never changes what the later projects see.
      name: 'catalog',
      testMatch: /catalog\.spec\.ts/,
      dependencies: ['seed'],
      use: { storageState: 'e2e/.auth/state.json' },
    },
    {
      name: 'pos',
      testMatch: /pos\.spec\.ts/,
      dependencies: ['seed'],
      use: { baseURL: E2E_POS_URL, storageState: 'e2e/.auth/pos.json' },
    },
    {
      name: 'kds',
      testMatch: /kds\.spec\.ts/,
      dependencies: ['pos'],
      use: { baseURL: E2E_KDS_URL, storageState: 'e2e/.auth/kds.json' },
    },
    {
      // Product Scope v1.1 W2: guest orders from the QR Menu.
      name: 'qr',
      testMatch: /qr\.spec\.ts/,
      dependencies: ['seed'],
      use: { baseURL: E2E_QR_URL },
    },
    {
      name: 'reports',
      testMatch: /reports\.spec\.ts/,
      dependencies: ['pos'],
      use: { storageState: 'e2e/.auth/state.json' },
    },
    {
      name: 'devices',
      testMatch: /devices\.spec\.ts/,
      dependencies: ['seed'],
      use: { storageState: 'e2e/.auth/state.json' },
    },
    {
      // Reads the POS project's order while it is still completed: the invoices
      // project reopens it by cancelling the invoice, so this runs before it.
      name: 'orders',
      testMatch: /orders\.spec\.ts/,
      dependencies: ['pos'],
      use: { storageState: 'e2e/.auth/state.json' },
    },
    {
      // Uses the receipt/kitchen jobs the POS project spooled.
      name: 'printing',
      testMatch: /printing\.spec\.ts/,
      dependencies: ['pos'],
      use: { storageState: 'e2e/.auth/state.json' },
    },
    {
      name: 'reportscenter',
      testMatch: /reports-center\.spec\.ts/,
      dependencies: ['reports'],
      use: { storageState: 'e2e/.auth/state.json' },
    },
    {
      // Needs the POS project's completed order — the invoice it issued is what
      // this register lists. It also cancels that document, which removes it
      // from paid sales, so it must run after every report that reads them.
      name: 'invoices',
      testMatch: /invoices\.spec\.ts/,
      dependencies: ['pos', 'reportscenter'],
      use: { storageState: 'e2e/.auth/state.json' },
    },
    {
      // Creates a user/role, and its cashier session must see the final
      // permission set of the seeded data — so it runs after those projects.
      name: 'roles',
      testMatch: /roles\.spec\.ts/,
      dependencies: ['reports', 'devices'],
      use: { storageState: 'e2e/.auth/state.json' },
    },
  ],
  webServer: [
    {
      command: 'node e2e/ensure-db.mjs && cargo run --manifest-path server/Cargo.toml',
      url: `${E2E_API_URL}/api/v1/system/health`,
      cwd: '..',
      // A cold target/ (fresh CI checkout) needs a full debug build; the
      // 240s default is not enough for the first run.
      timeout: 600_000,
      reuseExistingServer: false,
      env: {
        ROS_DATABASE_URL: E2E_DATABASE_URL,
        ROS_BIND_ADDR: `127.0.0.1:${E2E_API_PORT}`,
        ROS_PUBLIC_URL: E2E_API_URL,
        ROS_ALLOWED_ORIGINS: ALLOWED_ORIGINS,
        ROS_ALLOW_INSECURE_DEFAULTS: '1',
        ROS_ADMIN_PASSWORD: process.env.E2E_OWNER_PASSWORD ?? 'OwnerPass.2024',
        ROS_LOG_LEVEL: 'warn',
      },
    },
    {
      command: `npm run dev -w @ros/app-admin -- --port ${E2E_UI_PORT} --host 127.0.0.1`,
      url: E2E_UI_URL,
      cwd: '..',
      timeout: 300_000,
      reuseExistingServer: false,
    },
    {
      command: `npm run dev -w @ros/app-pos -- --port ${E2E_POS_PORT} --host 127.0.0.1`,
      url: E2E_POS_URL,
      cwd: '..',
      timeout: 300_000,
      reuseExistingServer: false,
    },
    {
      command: `npm run dev -w @ros/app-kds -- --port ${E2E_KDS_PORT} --host 127.0.0.1`,
      url: E2E_KDS_URL,
      cwd: '..',
      timeout: 300_000,
      reuseExistingServer: false,
    },
    {
      command: `npm run dev -w @ros/app-qr -- --port ${E2E_QR_PORT} --host 127.0.0.1`,
      url: E2E_QR_URL,
      cwd: '..',
      timeout: 300_000,
      reuseExistingServer: false,
    },
  ],
});
