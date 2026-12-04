/**
 * General ledger through the real UI: post a balanced manual entry and see it
 * in the journal + trial balance (financial integrity: double-entry,
 * source-linked), read the journal row it produced, filter the period, and
 * lock/unlock an accounting period. Serial: the later steps read the entry the
 * first one posted.
 */
import { test, expect } from '@playwright/test';

test.describe.configure({ mode: 'serial' });

const MEMO = 'إيداع افتتاحي للاختبار';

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
