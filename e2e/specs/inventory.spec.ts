/**
 * Multi-warehouse inventory through the real UI: create a warehouse, create an
 * item in the default warehouse, transfer stock between warehouses and read the
 * per-warehouse balance dialog. Serial: later steps depend on earlier records.
 */
import { test, expect } from '@playwright/test';

test.describe.configure({ mode: 'serial' });

test('a second warehouse can be created in Settings', async ({ page }) => {
  await page.goto('/#settings');

  const addButton = page.getByRole('button', { name: 'إضافة مخزن' });
  const card = page.locator('.ros-card').filter({ has: addButton });
  await expect(card).toContainText('MAIN · Main Warehouse');

  // The inline warehouse form uses placeholders, not <label> elements.
  await card.getByPlaceholder('الرمز').fill('BAR');
  await card.getByPlaceholder('الاسم').fill('مخزن البار');
  await addButton.click();

  await expect(card).toContainText('BAR · مخزن البار');
});

test('an item is created in the selected warehouse', async ({ page }) => {
  await page.goto('/#inventory');
  await page.getByRole('button', { name: 'إضافة صنف' }).click();

  const dialog = page.getByRole('dialog');
  await expect(dialog.getByLabel('المخزن')).toHaveValue(/.+/);
  await dialog.getByLabel('الرمز').fill('TOM');
  await dialog.getByLabel('الاسم').fill('طماطم');
  await dialog.getByLabel('تكلفة الوحدة').fill('5');
  await dialog.getByLabel('حد إعادة الطلب').fill('2');
  await dialog.getByLabel('الرصيد الحالي').fill('10');
  await dialog.getByRole('button', { name: 'إضافة' }).click();

  const row = page.locator('tbody tr', { hasText: 'TOM' });
  await expect(row).toBeVisible();
  await expect(row).toContainText('10');
});

test('stock transfers between warehouses and keeps the global total', async ({ page }) => {
  await page.goto('/#inventory');
  const row = page.locator('tbody tr', { hasText: 'TOM' });
  await row.getByRole('button', { name: 'تحويل' }).click();

  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('من مخزن').selectOption({ label: 'MAIN · Main Warehouse' });
  await dialog.getByLabel('إلى مخزن').selectOption({ label: 'BAR · مخزن البار' });
  await dialog.getByLabel(/الكمية المحوَّلة/).fill('3');
  await dialog.getByRole('button', { name: 'تأكيد' }).click();
  await expect(dialog).toBeHidden();

  await row.getByRole('button', { name: 'الرصيد حسب المخزن' }).click();
  const stock = page.getByRole('dialog');
  await expect(stock).toContainText('MAIN');
  await expect(stock).toContainText('BAR');
  await expect(stock).toContainText('الإجمالي العالمي');
  // Rows render the level and the item's unit in one text node.
  await expect(stock.getByText(/^7 كيلوجرام$/)).toBeVisible();
  await expect(stock.getByText(/^3 كيلوجرام$/)).toBeVisible();
  await expect(stock.getByText(/^10 كيلوجرام$/)).toBeVisible();

  // The list keeps showing the global total, not one warehouse's level.
  await page.keyboard.press('Escape');
  await expect(row).toContainText('10');
});

test('movements show the warehouse and the transfer pair', async ({ page }) => {
  await page.goto('/#inventory');
  const row = page.locator('tbody tr', { hasText: 'TOM' });
  await row.getByRole('button', { name: 'حركات المخزون' }).click();

  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('تحويل');
  await expect(dialog).toContainText('MAIN');
  await expect(dialog).toContainText('BAR');
  await expect(dialog).toContainText('إخراج');
  await expect(dialog).toContainText('إدخال');
});
