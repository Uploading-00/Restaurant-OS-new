/**
 * Invoices screen (Product Scope v1.1 addition): the register lists documents
 * with their status, a row opens the document detail, and cancellation needs a
 * written reason before it can run (owner holds orders.refund). Serial: the
 * cancellation case works on the document the first case opened, and the last
 * case reads that same document back.
 */
import { readFileSync } from 'node:fs';
import { test, expect, type Page } from '@playwright/test';
import { api, storageStateFor, type LoginData, type RegisteredDevice } from '../api';
import { E2E_API_URL, E2E_STATE_PATH, E2E_UI_URL } from '../env';

/** The admin storage state's bearer token (the owner, written by auth.setup). */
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

test.describe.configure({ mode: 'serial' });

const REASON = 'عميل ألغى الطلب قبل التحضير';

const registerRow = (page: Page) => page.locator('tbody tr').first();

let invoiceNumber = '';

test('the register lists documents and opens a document detail', async ({ page }) => {
  await page.goto('/#invoices');

  // The seed + POS project produce invoices (INV-YYYY-NNNNNN).
  await expect(registerRow(page)).toBeVisible({ timeout: 15_000 });
  await expect(registerRow(page)).toContainText('INV-');
  invoiceNumber = (await registerRow(page).locator('td').first().innerText()).trim();

  await registerRow(page).click();

  await expect(page.getByText(`تفاصيل الفاتورة — ${invoiceNumber}`)).toBeVisible();
  // The document itself: its lines and the money breakdown.
  await expect(page.getByRole('columnheader', { name: 'البند' })).toBeVisible();
  await expect(page.getByRole('columnheader', { name: 'إجمالي السطر' })).toBeVisible();
  await expect(page.getByText('المجموع الفرعي')).toBeVisible();
  await expect(page.getByText('الضريبة')).toBeVisible();
});

test('the detail closes and leaves the register untouched', async ({ page }) => {
  await page.goto('/#invoices');
  await registerRow(page).click();

  const detail = page.getByText(`تفاصيل الفاتورة — ${invoiceNumber}`);
  await expect(detail).toBeVisible();
  await page.getByRole('button', { name: 'إغلاق' }).click();

  await expect(detail).toBeHidden();
  await expect(registerRow(page)).toContainText(invoiceNumber);
});

test('cancelling needs a written reason and marks the document cancelled', async ({ page }) => {
  await page.goto('/#invoices');
  await expect(registerRow(page)).toContainText(invoiceNumber);

  // The row action is not the dialog's: it opens the confirmation first.
  await registerRow(page).getByRole('button', { name: 'إلغاء الفاتورة' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('لا يمكن التراجع');
  const confirm = dialog.getByRole('button', { name: 'إلغاء الفاتورة' });

  // Irreversible, so the confirm stays disabled until a reason exists.
  await expect(confirm).toBeDisabled();
  await dialog.getByLabel('سبب الإلغاء').fill(REASON);
  await expect(confirm).toBeEnabled();
  await confirm.click();

  await expect(page.getByText('تم إلغاء الفاتورة')).toBeVisible();
  await expect(dialog).toBeHidden();
  await expect(registerRow(page)).toContainText('ملغاة');
  // A cancelled document offers no second cancellation.
  await expect(registerRow(page).getByRole('button', { name: 'إلغاء الفاتورة' })).toHaveCount(0);
});

test('a viewer without orders.refund sees the register but no cancel action', async ({
  browser,
  request,
}) => {
  const token = ownerToken();
  // A role that may read payments and nothing else.
  await api('/roles', {
    method: 'POST',
    token,
    body: {
      name: 'e2e-invoice-viewer',
      description: 'E2E: reads invoices, cannot refund',
      permission_codes: ['payments.view'],
    },
  });
  const roles = await api<{ items: { id: string; name: string }[] }>('/roles', { token });
  const role = roles.items.find((r) => r.name === 'e2e-invoice-viewer');
  await api('/users', {
    method: 'POST',
    token,
    body: {
      username: 'e2e.invoice.viewer',
      full_name: 'Invoice Viewer',
      password: 'ViewerPass.2024',
      role_ids: [role!.id],
    },
  });

  // It signs in on its own admin-console device, authorized by the owner.
  const device = await api<RegisteredDevice>('/devices/register', {
    method: 'POST',
    body: { name: 'e2e-viewer-device', app_type: 'admin' },
  });
  await api(`/devices/${device.device_id}/authorize`, {
    method: 'POST',
    token,
    body: {},
  });
  const session = await api<LoginData>('/auth/login', {
    method: 'POST',
    body: {
      username: 'e2e.invoice.viewer',
      password: 'ViewerPass.2024',
      app_type: 'admin',
      device_id: device.device_id,
      device_token: device.device_token,
    },
  });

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
  const viewer = await context.newPage();
  await viewer.goto('/#invoices');

  // payments.view is enough to read the register…
  await expect(viewer.getByRole('heading', { name: 'الفواتير' })).toBeVisible();
  await expect(viewer.locator('tbody tr').first()).toBeVisible();
  // …but orders.refund is what the cancel action is gated on, in the UI and
  // on the server (the row action is absent, and the endpoint refuses).
  await expect(viewer.getByRole('button', { name: 'إلغاء الفاتورة' })).toHaveCount(0);

  const listed = await api<{ items: { id: string }[] }>('/invoices?page_size=5', {
    token: session.access_token,
  });
  const refused = await request.post(
    `${E2E_API_URL}/api/v1/invoices/${listed.items[0].id}/cancel`,
    {
      headers: { Authorization: `Bearer ${session.access_token}` },
      data: { reason: 'محاولة بلا صلاحية' },
    },
  );
  expect(refused.status()).toBe(403);

  await context.close();
});

test('the cancelled detail names who cancelled and why', async ({ page }) => {
  await page.goto('/#invoices');
  await expect(registerRow(page)).toContainText(invoiceNumber);
  await registerRow(page).click();

  await expect(page.getByText(`تفاصيل الفاتورة — ${invoiceNumber}`)).toBeVisible();
  await expect(page.getByText('ألغاها')).toBeVisible();
  await expect(page.getByText(REASON)).toBeVisible();
  // The row behind the overlay carries the same badge, so scope to the first.
  await expect(page.getByText('ملغاة').first()).toBeVisible();
});
