/**
 * Purchasing through the real UI (suppliers + PO lifecycle): add a supplier,
 * create a PO with one line, send it, receive PART of the ordered quantity,
 * and verify the inventory balance and unit cost updated (D-12: unit cost
 * tracks the latest receipt). Serial: one PO across tests.
 */
import { readFileSync } from 'node:fs';
import { test, expect } from '@playwright/test';
import { E2E_API_URL } from '../env';

test.describe.configure({ mode: 'serial' });

let ownerToken = '';

test('owner can drive the purchasing flow from the admin UI', async ({ page }) => {
  // Owner token from the cached admin session (auth.setup).
  const state = JSON.parse(readFileSync('e2e/.auth/state.json', 'utf8')) as {
    origins: { localStorage: { name: string; value: string }[] }[];
  };
  for (const origin of state.origins) {
    const entry = origin.localStorage.find((item) => item.name === 'ros.access');
    if (entry) { ownerToken = entry.value; break; }
  }
  expect(ownerToken).toBeTruthy();

  await page.goto('/#purchasing');

  // --- supplier ---------------------------------------------------------
  await page.getByRole('button', { name: 'المورّدون' }).click();
  await page.getByRole('button', { name: '+ إضافة مورّد' }).click();
  const supplierDialog = page.getByRole('dialog');
  await supplierDialog.getByRole('textbox', { name: 'اسم المورّد' }).fill('مورّد الاختبار');
  await supplierDialog.getByRole('button', { name: 'إضافة' }).click();
  await expect(page.getByText('مورّد الاختبار')).toBeVisible();

  // --- PO with one line -------------------------------------------------
  await page.getByRole('button', { name: 'أوامر الشراء' }).click();
  await page.getByRole('button', { name: '+ أمر شراء جديد' }).click();
  const poDialog = page.getByRole('dialog');
  await poDialog.getByRole('combobox', { name: 'اختر مورّداً' }).selectOption({ label: 'مورّد الاختبار' });
  await poDialog.getByRole('button', { name: '+ إضافة بند' }).click();
  await poDialog.locator('select').nth(1).selectOption({ label: 'طماطم' });
  const numbers = poDialog.locator('input[type=number]');
  await numbers.first().fill('10');
  await numbers.last().fill('4.00');
  await poDialog.getByRole('button', { name: 'إضافة', exact: true }).click();

  await expect(page.getByText(/PO-\d{6}/).first()).toBeVisible();
  await page.getByRole('button', { name: 'إرسال' }).click();
  await expect(page.getByRole('button', { name: 'استلام' })).toBeVisible();

  // --- partial receive (6 of 10) ---------------------------------------
  await page.getByRole('button', { name: 'استلام' }).click();
  const receiveDialog = page.getByRole('dialog');
  await receiveDialog.getByRole('spinbutton').fill('6');
  await receiveDialog.getByRole('button', { name: 'استلام' }).click();
  // Wait for the receive POST round-trip (dialog closes on success) before
  // navigating — otherwise the inventory screen races the write.
  await expect(receiveDialog).toBeHidden({ timeout: 10_000 });
  await page.goto('/#inventory');
  // The inventory screen may already be mounted from an earlier spec on the
  // same route — hash navigation alone doesn't refetch. Force fresh data.
  await page.reload();

  const row = page.locator('tbody tr', { hasText: 'TOM' });
  await expect(row).toContainText('16');
  await expect(row).toContainText('4.0000'); // D-12 latest-receipt cost
});
