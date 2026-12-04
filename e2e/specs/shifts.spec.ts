/**
 * Cash shifts through the real UI (D-14/D-15): open a shift with a float,
 * see the live totals panel, close it with counted cash and a recorded
 * variance. Shifts are optional and separate from the X/Z window.
 */
import { test, expect } from '@playwright/test';

test.describe.configure({ mode: 'serial' });

test('a shift opens with a float and shows live totals', async ({ page }) => {
  await page.goto('/#shifts');

  // The open form is inline on the card (no dialog).
  await page.getByRole('spinbutton', { name: /رصيد البداية/ }).fill('100.00');
  await page.getByRole('button', { name: /فتح/ }).first().click();

  await expect(page.getByText(/الوردية الحالية|وردية #/).first()).toBeVisible();
  await expect(page.getByText('رصيد البداية')).toBeVisible();
  await expect(page.getByText('100.00').first()).toBeVisible();
});

test('closing the shift records counted cash and variance', async ({ page }) => {
  await page.goto('/#shifts');
  await page.getByRole('button', { name: 'إقفال الوردية' }).click();

  const dialog = page.getByRole('dialog');
  await dialog.getByRole('spinbutton', { name: /النقد المعدود/ }).fill('100.00');
  await dialog.getByRole('textbox', { name: /ملاحظات/ }).fill('إقفال اختبار e2e');
  await dialog.getByRole('button', { name: 'إقفال الوردية' }).click();

  await expect(page.getByText(/أُقفلت/).first()).toBeVisible();
  // Expected 0 cash, counted 100 → variance 100 recorded.
  await expect(page.getByText('100.00').first()).toBeVisible();
});
