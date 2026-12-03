/**
 * Roles & permissions through the real screens and the real API.
 *
 * Proves the two halves of the RBAC contract:
 *  1. the Owner can create a user, create a role and edit its permission matrix
 *     from the Administration app (persisted, not just optimistic UI);
 *  2. the same server enforces permissions: a Cashier session gets the nav it
 *     is allowed and `403 forbidden` from `GET /users`, while `GET /orders`
 *     (Cashier has `orders.view`) still answers 200.
 */
import { readFileSync } from 'node:fs';
import { test, expect } from '@playwright/test';
import { api, storageStateFor, type LoginData, type RegisteredDevice } from '../api';
import { E2E_API_URL, E2E_OWNER, E2E_STATE_PATH, E2E_UI_URL } from '../env';

// Fixed names: the E2E database is recreated for every run, and Playwright may
// restart the worker between tests (a failed test tears the module state down),
// so a timestamp generated at import time would not survive into the next test.
const CASHIER_USERNAME = 'cashier.e2e';
const CASHIER_PASSWORD = 'CashierPass.2024';
const CUSTOM_ROLE_NAME = 'e2e-viewer';

function ownerToken(): string {
  const state = JSON.parse(readFileSync(E2E_STATE_PATH, 'utf8')) as {
    origins: { localStorage: { name: string; value: string }[] }[];
  };
  for (const origin of state.origins) {
    const entry = origin.localStorage.find((item) => item.name === 'ros.access');
    if (entry) return entry.value;
  }
  throw new Error('admin storage state has no access token');
}

test('owner creates a cashier from the users screen', async ({ page }) => {
  await page.goto('/#users');
  await expect(page.getByRole('heading', { name: 'المستخدمون' })).toBeVisible();

  await page.getByRole('button', { name: '+ إضافة' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('اسم المستخدم').fill(CASHIER_USERNAME);
  await dialog.getByLabel('الاسم الكامل').fill('E2E Cashier');
  await dialog.getByLabel('كلمة المرور').fill(CASHIER_PASSWORD);
  await dialog.getByLabel('PIN (4-6)').fill('4321');
  // The role checkboxes are rendered inside one field, so target the label text.
  await dialog.locator('label', { hasText: 'Cashier' }).locator('input').check();
  await dialog.getByRole('button', { name: 'حفظ' }).click();

  const row = page.getByRole('row', { name: new RegExp(CASHIER_USERNAME) }).last();
  await expect(row).toContainText('Cashier');
  await expect(row).toContainText('E2E Cashier');
});

test('owner creates a role and its permission matrix persists', async ({ page }) => {
  await page.goto('/#roles');
  await expect(page.getByRole('heading', { name: 'الأدوار والصلاحيات' })).toBeVisible();

  await page.getByRole('button', { name: '+ إضافة' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('اسم الدور').fill(CUSTOM_ROLE_NAME);
  await dialog.getByRole('button', { name: 'إضافة' }).click();
  await expect(dialog).toBeHidden();

  const roleButton = page.getByRole('button', { name: new RegExp(CUSTOM_ROLE_NAME) });
  await roleButton.click();

  const productsView = page
    .locator('label', { hasText: 'products.view' })
    .locator('input')
    .first();
  await expect(productsView).not.toBeChecked();
  await productsView.check();
  await page.getByRole('button', { name: 'حفظ' }).click();
  await expect(page.getByText('تم حفظ الصلاحيات')).toBeVisible();

  // Reload: the grant came back from the server, not from local component state.
  await page.reload();
  await page.getByRole('button', { name: new RegExp(CUSTOM_ROLE_NAME) }).click();
  await expect(
    page.locator('label', { hasText: 'products.view' }).locator('input').first(),
  ).toBeChecked();
});

test('cashier session is limited to permitted screens and endpoints', async ({ browser, request }) => {
  const token = ownerToken();

  // The cashier signs in on its own admin-console device, authorized by the owner.
  const device = await api<RegisteredDevice>('/devices/register', {
    method: 'POST',
    body: { name: 'e2e-cashier-device', app_type: 'admin' },
  });
  await api(`/devices/${device.device_id}/authorize`, {
    method: 'POST',
    token,
    body: {},
  });
  const session = await api<LoginData>('/auth/login', {
    method: 'POST',
    body: {
      username: CASHIER_USERNAME,
      password: CASHIER_PASSWORD,
      app_type: 'admin',
      device_id: device.device_id,
      device_token: device.device_token,
    },
  });

  const headers = { Authorization: `Bearer ${session.access_token}` };
  const forbidden = await request.get(`${E2E_API_URL}/api/v1/users`, { headers });
  expect(forbidden.status()).toBe(403);
  const allowed = await request.get(`${E2E_API_URL}/api/v1/orders`, { headers });
  expect(allowed.status()).toBe(200);

  const context = await browser.newContext({
    baseURL: E2E_UI_URL,
    storageState: storageStateFor(E2E_UI_URL, {
      'ros.server': E2E_API_URL,
      'ros.access': session.access_token,
      'ros.refresh': session.refresh_token,
      'ros.access_expires': Date.now() + (session.expires_in ?? 900) * 1000,
      'ros.device_id': session.device_id,
      'ros.device_token': session.device_token,
      'ros.locale': 'ar',
    }),
  });
  const cashierPage = await context.newPage();
  await cashierPage.goto('/');
  // A cashier has no `overview` entry, so the app lands on the first route it may see.
  await expect(cashierPage.getByRole('heading', { name: 'المنتجات', level: 2 })).toBeVisible();

  // Nav mirrors the permissions: orders yes, users/roles/devices no.
  await expect(cashierPage.getByRole('link', { name: 'الطلبات' })).toBeVisible();
  await expect(cashierPage.getByRole('link', { name: 'المستخدمون' })).toHaveCount(0);
  await expect(cashierPage.getByRole('link', { name: 'الأدوار والصلاحيات' })).toHaveCount(0);
  await expect(cashierPage.getByRole('link', { name: 'الأجهزة' })).toHaveCount(0);

  // A deep link bypasses the nav, but the server still refuses the data.
  await cashierPage.goto('/#users');
  await expect(cashierPage.getByRole('row', { name: new RegExp(CASHIER_USERNAME) })).toHaveCount(0);
  await expect(cashierPage.getByRole('row', { name: new RegExp(E2E_OWNER.username) })).toHaveCount(0);

  await context.close();
});
