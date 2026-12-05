/**
 * Cash shifts through the real UI (D-14/D-15): the empty state, opening a
 * shift with a float and reading its live totals, closing it with a cash count
 * and a recorded variance, then a second shift opened with the default float
 * and closed exactly on the expected cash (zero variance). Shifts are optional
 * and separate from the X/Z window.
 */
import { test, expect } from '@playwright/test';

test.describe.configure({ mode: 'serial' });

// The history number cell is the bare sequence number (the "وردية #" prefix is
// the column header), so the row is found by that exact cell.
const row = (page: import('@playwright/test').Page, shift: number) =>
  page.getByRole('row').filter({ has: page.getByRole('cell', { name: String(shift), exact: true }) });

test('nothing is open and the history is empty', async ({ page }) => {
  await page.goto('/#shifts');

  await expect(page.getByRole('heading', { name: 'الورديات', exact: true })).toBeVisible();
  // The screen states its decision: optional shifts, separate from X/Z.
  await expect(page.getByText('D-14/D-15')).toBeVisible();
  await expect(page.getByText('لا توجد وردية مفتوحة')).toBeVisible();
  await expect(page.getByText('لا توجد ورديات بعد')).toBeVisible();
});

test('a shift opens with a float and shows live totals', async ({ page }) => {
  await page.goto('/#shifts');

  // The open form is inline on the card (no dialog).
  await page.getByRole('spinbutton', { name: /رصيد البداية/ }).fill('100.00');
  await page.getByRole('button', { name: 'فتح وردية' }).click();

  await expect(page.getByText('تم فتح الوردية')).toBeVisible();
  await expect(page.getByRole('heading', { name: 'الوردية الحالية' })).toBeVisible();
  await expect(page.getByText('وردية #1')).toBeVisible();
  await expect(page.getByText('فتحها')).toBeVisible();

  // Live totals come from the server; with no sales the float is the expected cash.
  await expect(page.getByText('مجاميع الوردية')).toBeVisible();
  await expect(page.getByText('النقد المتوقع')).toHaveCount(2); // current card row + history header
  await expect(page.getByText('100.00').first()).toBeVisible();

  // The row is in the history and still marked open.
  await expect(row(page, 1)).toContainText('مفتوحة');
});

test('closing the shift records counted cash and variance', async ({ page }) => {
  await page.goto('/#shifts');
  await page.getByRole('button', { name: 'إقفال الوردية' }).click();

  const dialog = page.getByRole('dialog');
  // The dialog repeats the expected cash it is about to compare against.
  await expect(dialog.getByText('100.00')).toBeVisible();
  await dialog.getByRole('spinbutton', { name: /النقد المعدود/ }).fill('96.50');
  await dialog.getByRole('textbox', { name: /ملاحظات الإقفال/ }).fill('إقفال اختبار e2e');
  await dialog.getByRole('button', { name: 'إقفال الوردية' }).click();

  await expect(page.getByText('تم إقفال الوردية')).toBeVisible();
  // No shift is open any more: the header action and the current card are gone.
  await expect(page.getByRole('button', { name: 'إقفال الوردية' })).toHaveCount(0);
  await expect(page.getByText('لا توجد وردية مفتوحة')).toBeVisible();

  // Expected 100.00, counted 96.50 → variance -3.50 recorded on the row.
  await expect(row(page, 1)).toContainText('96.50');
  await expect(row(page, 1)).toContainText('-3.50');
  await expect(row(page, 1)).not.toContainText('مفتوحة');
});

test('a second shift opens with the default float and closes flat', async ({ page }) => {
  await page.goto('/#shifts');

  // Typing nothing keeps the default float (0).
  await page.getByRole('button', { name: 'فتح وردية' }).click();
  await expect(row(page, 2)).toContainText('مفتوحة');

  await page.getByRole('button', { name: 'إقفال الوردية' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('spinbutton', { name: /النقد المعدود/ }).fill('0.00');
  await dialog.getByRole('button', { name: 'إقفال الوردية' }).click();

  await expect(page.getByText('تم إقفال الوردية')).toBeVisible();
  // Counting exactly the expected cash leaves a zero variance.
  await expect(row(page, 2)).toContainText('0.00');
  await expect(row(page, 1)).toContainText('96.50');
});
