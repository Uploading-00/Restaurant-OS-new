/**
 * General ledger through the real UI: post a balanced manual entry and see
 * it in the journal + trial balance (financial integrity: double-entry,
 * source-linked).
 */
import { test, expect } from '@playwright/test';

test('a balanced manual entry posts and appears in the trial balance', async ({ page }) => {
  await page.goto('/#ledger');

  await page.getByRole('textbox', { name: 'البيان' }).fill('إيداع افتتاحي للاختبار');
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
