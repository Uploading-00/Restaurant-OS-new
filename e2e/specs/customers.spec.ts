/**
 * Customers through the real screen: basic profiles only (spec 24 keeps
 * loyalty out of scope). Serial: every case after the first works on the
 * profile it created.
 */
import { test, expect, type Page } from '@playwright/test';

test.describe.configure({ mode: 'serial' });

const NAME = 'سلمى العميلة';
const PHONE = '0550000002';
const EDITED_PHONE = '0550000009';

const row = (page: Page) => page.getByRole('row', { name: new RegExp(NAME) });

test('the screen opens on its empty state', async ({ page }) => {
  await page.goto('/#customers');

  await expect(page.getByRole('heading', { name: 'العملاء', exact: true })).toBeVisible();
  await expect(page.getByText('لا يوجد عملاء بعد')).toBeVisible();
  // The screen states its boundary: no loyalty programme.
  await expect(page.getByText('برامج الولاء خارج النطاق')).toBeVisible();
});

test('a customer is created with every field', async ({ page }) => {
  await page.goto('/#customers');
  await page.getByRole('button', { name: 'إضافة عميل' }).click();

  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('الاسم الكامل').fill(NAME);
  await dialog.getByLabel('الهاتف').fill(PHONE);
  await dialog.getByLabel('البريد الإلكتروني').fill('salma@example.test');
  await dialog.getByLabel('ملاحظات').fill('تفضّل الطاولات القريبة من النافذة');
  await dialog.getByRole('button', { name: 'حفظ' }).click();
  await expect(dialog).toBeHidden();

  const created = row(page);
  await expect(created).toContainText(NAME);
  await expect(created).toContainText(PHONE);
  await expect(created).toContainText('salma@example.test');
  await expect(created).toContainText('تفضّل الطاولات القريبة من النافذة');
  await expect(created).toContainText('نشط');
});

test('editing a customer updates it and survives a reload', async ({ page }) => {
  await page.goto('/#customers');

  // The row buttons are icons; their accessible name is "<action> <name>".
  await row(page).getByRole('button', { name: /تعديل عميل/ }).click();
  const dialog = page.getByRole('dialog');
  // The form opens prefilled from the record, not empty.
  await expect(dialog.getByLabel('الاسم الكامل')).toHaveValue(NAME);
  await expect(dialog.getByLabel('الهاتف')).toHaveValue(PHONE);
  await dialog.getByLabel('الهاتف').fill(EDITED_PHONE);
  await dialog.getByLabel('ملاحظات').fill('لا مكالمات بعد التاسعة');
  await dialog.getByRole('button', { name: 'حفظ' }).click();
  await expect(dialog).toBeHidden();

  await expect(row(page)).toContainText(EDITED_PHONE);
  await page.reload();
  await expect(row(page)).toContainText(EDITED_PHONE);
  await expect(row(page)).toContainText('لا مكالمات بعد التاسعة');
  await expect(row(page)).not.toContainText(PHONE);
});

test('deleting a customer asks for the archive confirmation', async ({ page }) => {
  await page.goto('/#customers');

  await row(page).getByRole('button', { name: /حذف/ }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('سيُؤرشف ملف العميل');
  await dialog.getByRole('button', { name: 'حذف' }).click();

  await expect(page.getByRole('row', { name: new RegExp(NAME) })).toHaveCount(0);
  await expect(page.getByText('لا يوجد عملاء بعد')).toBeVisible();
});
