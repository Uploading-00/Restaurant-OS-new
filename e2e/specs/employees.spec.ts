/**
 * Employees through the real screen: the staff master file, the optional link
 * to an existing login account, and the archive-on-delete confirmation.
 * Serial: every case after the first works on the employee it created.
 */
import { test, expect } from '@playwright/test';
import { E2E_OWNER } from '../env';

test.describe.configure({ mode: 'serial' });

const NAME = 'خالد الموظف';
const POSITION = 'كاشير';
const EDITED_POSITION = 'مشرف صالة';

const row = (page: import('@playwright/test').Page) =>
  page.getByRole('row', { name: new RegExp(NAME) });

test('the screen opens on its empty state', async ({ page }) => {
  await page.goto('/#employees');

  await expect(page.getByRole('heading', { name: 'الموظفون' })).toBeVisible();
  await expect(page.getByText('لا يوجد موظفون بعد')).toBeVisible();
  // The screen states its boundary: staff records only, no payroll.
  await expect(page.getByText('الرواتب خارج النطاق')).toBeVisible();
});

test('an employee is created and linked to a login account', async ({ page }) => {
  await page.goto('/#employees');
  await page.getByRole('button', { name: 'إضافة موظف' }).click();

  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('الاسم الكامل').fill(NAME);
  await dialog.getByLabel('المسمى الوظيفي').fill(POSITION);
  await dialog.getByLabel('الهاتف').fill('0500000001');
  await dialog.getByLabel('البريد الإلكتروني').fill('khaled@example.test');
  await dialog.getByLabel('تاريخ التعيين').fill('2024-03-01');
  // The account select lists real login accounts (users.view) — link the owner.
  await dialog.getByLabel('حساب الدخول').selectOption({ label: E2E_OWNER.username });
  await dialog.getByRole('button', { name: 'حفظ' }).click();
  await expect(dialog).toBeHidden();

  const created = row(page);
  await expect(created).toContainText(POSITION);
  await expect(created).toContainText('0500000001');
  await expect(created).toContainText(E2E_OWNER.username);
  await expect(created).toContainText('نشط');
});

test('editing an employee updates its row', async ({ page }) => {
  await page.goto('/#employees');

  // The row buttons are icons; their accessible name is "<action> <employee>".
  await row(page).getByRole('button', { name: /تعديل موظف/ }).click();
  const dialog = page.getByRole('dialog');
  // The form opens prefilled from the record, not empty.
  await expect(dialog.getByLabel('الاسم الكامل')).toHaveValue(NAME);
  await expect(dialog.getByLabel('المسمى الوظيفي')).toHaveValue(POSITION);
  await dialog.getByLabel('المسمى الوظيفي').fill(EDITED_POSITION);
  await dialog.getByRole('button', { name: 'حفظ' }).click();
  await expect(dialog).toBeHidden();

  await expect(row(page)).toContainText(EDITED_POSITION);
  await expect(row(page)).not.toContainText(POSITION);
});

test('an employee is deactivated and reactivated', async ({ page }) => {
  await page.goto('/#employees');

  await row(page).getByRole('button', { name: /إيقاف/ }).click();
  await expect(row(page)).toContainText('غير نشط');

  await row(page).getByRole('button', { name: /تفعيل/ }).click();
  await expect(row(page)).toContainText('نشط');
});

test('deleting an employee asks for the archive confirmation', async ({ page }) => {
  await page.goto('/#employees');

  await row(page).getByRole('button', { name: /حذف/ }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('سيُؤرشف سجل الموظف');
  await dialog.getByRole('button', { name: 'حذف' }).click();

  await expect(page.getByRole('row', { name: new RegExp(NAME) })).toHaveCount(0);
  await expect(page.getByText('لا يوجد موظفون بعد')).toBeVisible();
});
