/**
 * Admin orders list (orders.view) through the real screen: the paid POS order
 * appears with its status, type and channel, the status and channel filters
 * narrow it, and a row opens a read-only detail with items and the money
 * breakdown. Runs before the invoices project, whose cancellation reopens the
 * order and would change the status this spec reads.
 */
import { test, expect, type Page } from '@playwright/test';

test.describe.configure({ mode: 'serial' });

const EMPTY = 'الطلب فارغ';
const row = (page: Page) => page.locator('tbody tr').first();
const statusFilter = (page: Page) => page.locator('select').first();
const channelFilter = (page: Page) => page.getByLabel('القناة');

let orderNumber = '';

test('the list shows the paid order with its status, type and channel', async ({ page }) => {
  await page.goto('/#orders');

  await expect(page.getByRole('heading', { name: 'الطلبات', exact: true })).toBeVisible();
  await expect(row(page)).toBeVisible();
  await expect(row(page)).toContainText('مكتمل');
  await expect(row(page)).toContainText('نقطة البيع');
  await expect(row(page)).toContainText('40.00');
  orderNumber = (await row(page).locator('td').first().innerText()).trim();
});

test('the status filter narrows the list and clears back to everything', async ({ page }) => {
  await page.goto('/#orders');
  await expect(row(page)).toContainText(orderNumber);

  // Nothing is held in this run, so the filter must empty the table.
  await statusFilter(page).selectOption('held');
  await expect(page.getByText(EMPTY)).toBeVisible();
  await expect(page.locator('tbody tr')).toHaveCount(0);

  await statusFilter(page).selectOption('');
  await expect(row(page)).toContainText(orderNumber);
});

test('the channel filter keeps the POS order and can empty the list', async ({ page }) => {
  await page.goto('/#orders');

  await channelFilter(page).selectOption('qr');
  await expect(page.getByText(EMPTY)).toBeVisible();

  await channelFilter(page).selectOption('pos');
  await expect(row(page)).toContainText(orderNumber);
  await expect(row(page)).toContainText('نقطة البيع');
});

test('a row opens a read-only detail with items and the money breakdown', async ({ page }) => {
  await page.goto('/#orders');

  await row(page).getByRole('button', { name: `الطلب رقم ${orderNumber}` }).click();

  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText(`الطلب رقم ${orderNumber}`);
  await expect(dialog).toContainText('مكتمل');
  // The POS order's single line.
  await expect(dialog).toContainText('برجر');
  await expect(dialog.getByText('المجموع الفرعي')).toBeVisible();
  await expect(dialog.getByText('الضريبة')).toBeVisible();
  await expect(dialog.getByText('المدفوع')).toBeVisible();
  await expect(dialog.getByText('المتبقي')).toBeVisible();
});
