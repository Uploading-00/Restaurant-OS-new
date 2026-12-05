/**
 * General ledger through the real UI: post a balanced manual entry and see it
 * in the journal + trial balance (financial integrity: double-entry,
 * source-linked), read the journal row it produced, filter the period, and
 * lock/unlock an accounting period. The last case proves the other side of the
 * gate: a role with ledger.view alone reads every figure but never posts.
 * Serial: the later steps read the entry the first one posted.
 */
import { readFileSync } from 'node:fs';
import { test, expect } from '@playwright/test';
import { api, storageStateFor, type LoginData, type RegisteredDevice } from '../api';
import { E2E_API_URL, E2E_STATE_PATH, E2E_UI_URL } from '../env';

test.describe.configure({ mode: 'serial' });

const MEMO = 'إيداع افتتاحي للاختبار';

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

test('a balanced manual entry posts and appears in the trial balance', async ({ page }) => {
  await page.goto('/#ledger');

  await page.getByRole('textbox', { name: 'البيان' }).fill(MEMO);
  await page.getByRole('combobox', { name: 'الحساب المدين' }).selectOption({ label: '1000 — النقد بالصندوق' });
  await page.getByRole('combobox', { name: 'الحساب الدائن' }).selectOption({ label: '3000 — حقوق الملكية الافتتاحية' });
  await page.getByRole('textbox', { name: 'المبلغ' }).fill('250.00');
  await page.getByRole('button', { name: /ترحيل القيد/ }).click();

  await expect(page.getByText(/#\d+/).first()).toBeVisible();
  await expect(page.getByText('متوازن', { exact: true })).toBeVisible();
});

test('a zero-amount entry is refused by the server', async ({ page }) => {
  await page.goto('/#ledger');
  // Manual entries balance by construction (one amount → one debit + one
  // credit), so the server's refusal path is a ZERO-value entry.
  await page.getByRole('textbox', { name: 'البيان' }).fill('قيد صفر مرفوض');
  await page.getByRole('combobox', { name: 'الحساب المدين' }).selectOption({ label: '1000 — النقد بالصندوق' });
  await page.getByRole('combobox', { name: 'الحساب الدائن' }).selectOption({ label: '3000 — حقوق الملكية الافتتاحية' });
  await page.getByRole('textbox', { name: 'المبلغ' }).fill('0.00');
  await page.getByRole('button', { name: /ترحيل القيد/ }).click();

  // The server answers 422 "entry has no value (all lines are zero)"; the
  // toast surfaces it briefly — assert fast, and that no entry was posted.
  await expect(page.locator('.ros-toast--error').last()).toContainText(/no value|zero/i, {
    timeout: 5000,
  });
});

test('the journal row shows both lines and its source', async ({ page }) => {
  await page.goto('/#ledger');

  const row = page.locator('tbody tr', { hasText: MEMO });
  await expect(row).toBeVisible();
  // Both sides of the double entry, with their account codes and names.
  await expect(row).toContainText('1000');
  await expect(row).toContainText('3000');
  await expect(row).toContainText('مدين');
  await expect(row).toContainText('دائن');
  // A manual posting is labelled as such, not as a payment or an invoice.
  await expect(row.getByText('يدوي', { exact: true })).toBeVisible();
  await expect(page.locator('tbody tr', { hasText: 'قيد صفر مرفوض' })).toHaveCount(0);
});

test('a range with no entries empties the journal but keeps the trial balance', async ({ page }) => {
  await page.goto('/#ledger');

  await page.getByLabel('من', { exact: true }).fill('2019-01-01');
  await page.getByLabel('إلى', { exact: true }).fill('2019-01-31');
  await page.getByRole('button', { name: /تحديث/ }).click();

  const journal = page.locator('.ros-card').filter({ hasText: 'القيود اليومية' });
  await expect(journal).toContainText('لا توجد قيود في هذه الفترة');

  // The trial balance is a trial balance even for an empty range: the seeded
  // chart of accounts is listed with a zero total.
  const balance = page.locator('.ros-card').filter({ hasText: 'ميزان المراجعة' });
  await expect(balance).toContainText('1000');
  await expect(balance).toContainText('الإجمالي');
  await expect(page.getByText('متوازن', { exact: true })).toBeVisible();
});

test('an accounting period locks and unlocks', async ({ page }) => {
  await page.goto('/#ledger');

  // A closed month with no postings: locking it cannot block the entries the
  // other projects create in the current month.
  await page.getByPlaceholder('YYYY-MM').fill('2019-01');
  await page.getByRole('button', { name: /إقفال/ }).click();

  const card = page.locator('.ros-card').filter({ hasText: 'الفترات المحاسبية' });
  await expect(card).toContainText('2019-01');
  await expect(card).toContainText('أقفلها');

  await card.getByRole('button', { name: /فتح/ }).click();
  await expect(card).not.toContainText('2019-01');
});

test('a role without ledger.post reads the ledger but cannot post', async ({
  browser,
  request,
}) => {
  const token = ownerToken();
  // A role that may read the ledger and nothing else.
  await api('/roles', {
    method: 'POST',
    token,
    body: {
      name: 'e2e-ledger-viewer',
      description: 'E2E: reads the ledger, cannot post',
      permission_codes: ['ledger.view'],
    },
  });
  const roles = await api<{ items: { id: string; name: string }[] }>('/roles', { token });
  const role = roles.items.find((r) => r.name === 'e2e-ledger-viewer');
  await api('/users', {
    method: 'POST',
    token,
    body: {
      username: 'e2e.ledger.viewer',
      full_name: 'Ledger Viewer',
      password: 'ViewerPass.2024',
      role_ids: [role!.id],
    },
  });

  // It signs in on its own admin-console device, authorized by the owner.
  const device = await api<RegisteredDevice>('/devices/register', {
    method: 'POST',
    body: { name: 'e2e-ledger-device', app_type: 'admin' },
  });
  await api(`/devices/${device.device_id}/authorize`, {
    method: 'POST',
    token,
    body: {},
  });
  const session = await api<LoginData>('/auth/login', {
    method: 'POST',
    body: {
      username: 'e2e.ledger.viewer',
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
  await viewer.goto('/#ledger');

  // ledger.view is enough for every figure…
  await expect(viewer.getByRole('heading', { name: 'دفتر الأستاذ', exact: true })).toBeVisible();
  await expect(viewer.getByText('ميزان المراجعة').first()).toBeVisible();
  await expect(viewer.getByText('القيود اليومية').first()).toBeVisible();

  // …but the manual-entry card greys out and the post action is absent.
  await expect(viewer.getByText('عرض فقط — لا تملك صلاحية الترحيل')).toBeVisible();
  await expect(viewer.getByRole('button', { name: 'ترحيل القيد' })).toHaveCount(0);

  // The server refuses the same write: the UI is not the gate.
  const refused = await request.post(`${E2E_API_URL}/api/v1/ledger/entries`, {
    headers: { Authorization: `Bearer ${session.access_token}` },
    data: {
      memo: 'محاولة بلا صلاحية',
      lines: [
        { account_code: '1000', debit: '1.00' },
        { account_code: '3000', credit: '1.00' },
      ],
    },
  });
  expect(refused.status()).toBe(403);

  await context.close();
});
