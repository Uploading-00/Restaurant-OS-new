/**
 * POS end to end on a real server: open a table, add a menu item, send the
 * order to the kitchen, then take payment and get a numbered invoice.
 */
import { test, expect } from '@playwright/test';

test.describe.configure({ mode: 'serial' });

test('cashier takes an order and closes the bill', async ({ page }) => {
  await page.goto('/');

  // Session restored from the seeded device credentials.
  await expect(page.getByRole('heading', { name: 'خريطة الطاولات' })).toBeVisible({ timeout: 30_000 });

  await page.getByRole('button', { name: /T1/ }).click();
  await expect(page.getByRole('heading', { name: /الطلب رقم/ })).toBeVisible();

  await page.getByRole('button', { name: /برجر/ }).click();
  await expect(page.getByText('برجر').first()).toBeVisible();

  await page.getByRole('button', { name: /إرسال للمطبخ/ }).click();
  await expect(page.getByText('مُرسل للمطبخ').first()).toBeVisible();

  await page.getByRole('button', { name: /الدفع/ }).click();
  const checkout = page.getByRole('dialog', { name: 'إغلاق الفاتورة' });
  await expect(checkout).toBeVisible();
  await checkout.getByRole('button', { name: 'تأكيد الدفع' }).click();

  // The paid order completes and the receipt carries a sequential invoice no.
  await expect(page.getByRole('dialog')).toBeHidden();
  await expect(page.getByText('مكتمل').first()).toBeVisible();
  await expect(page.getByText(/INV-\d{4}-\d+/)).toBeVisible();
});
