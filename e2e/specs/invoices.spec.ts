/**
 * Invoices screen (Product Scope v1.1 addition): the invoice register shows
 * documents with items and totals; cancellation requires a written reason
 * and is permission-gated (owner holds orders.refund).
 */
import { test, expect } from '@playwright/test';

test('the invoice register lists documents and opens a detail', async ({ page }) => {
  await page.goto('/#invoices');

  // The seed + POS spec produce at least one invoice (INV-YYYY-NNNNNN).
  await expect(page.locator('tbody tr').first()).toBeVisible({ timeout: 15_000 });

  const row = page.locator('tbody tr').first();
  await expect(row).toContainText('INV-');
  await row.click();

  const detail = page.getByText('تفاصيل الفاتورة');
  await expect(detail).toBeVisible();
  await expect(page.getByText('الإجمالي').first()).toBeVisible();
  await expect(page.getByText('المجموع الفرعي')).toBeVisible();
});
