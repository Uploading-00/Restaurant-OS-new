/**
 * Invoices screen (Product Scope v1.1 addition): the register lists documents
 * with their status, a row opens the document detail, and cancellation needs a
 * written reason before it can run (owner holds orders.refund). Serial: the
 * cancellation case works on the document the first case opened, and the last
 * case reads that same document back.
 */
import { test, expect, type Page } from '@playwright/test';

test.describe.configure({ mode: 'serial' });

const REASON = 'عميل ألغى الطلب قبل التحضير';

const registerRow = (page: Page) => page.locator('tbody tr').first();

let invoiceNumber = '';

test('the register lists documents and opens a document detail', async ({ page }) => {
  await page.goto('/#invoices');

  // The seed + POS project produce invoices (INV-YYYY-NNNNNN).
  await expect(registerRow(page)).toBeVisible({ timeout: 15_000 });
  await expect(registerRow(page)).toContainText('INV-');
  invoiceNumber = (await registerRow(page).locator('td').first().innerText()).trim();

  await registerRow(page).click();

  await expect(page.getByText(`تفاصيل الفاتورة — ${invoiceNumber}`)).toBeVisible();
  // The document itself: its lines and the money breakdown.
  await expect(page.getByRole('columnheader', { name: 'البند' })).toBeVisible();
  await expect(page.getByRole('columnheader', { name: 'إجمالي السطر' })).toBeVisible();
  await expect(page.getByText('المجموع الفرعي')).toBeVisible();
  await expect(page.getByText('الضريبة')).toBeVisible();
});

test('the detail closes and leaves the register untouched', async ({ page }) => {
  await page.goto('/#invoices');
  await registerRow(page).click();

  const detail = page.getByText(`تفاصيل الفاتورة — ${invoiceNumber}`);
  await expect(detail).toBeVisible();
  await page.getByRole('button', { name: 'إغلاق' }).click();

  await expect(detail).toBeHidden();
  await expect(registerRow(page)).toContainText(invoiceNumber);
});

test('cancelling needs a written reason and marks the document cancelled', async ({ page }) => {
  await page.goto('/#invoices');
  await expect(registerRow(page)).toContainText(invoiceNumber);

  // The row action is not the dialog's: it opens the confirmation first.
  await registerRow(page).getByRole('button', { name: 'إلغاء الفاتورة' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('لا يمكن التراجع');
  const confirm = dialog.getByRole('button', { name: 'إلغاء الفاتورة' });

  // Irreversible, so the confirm stays disabled until a reason exists.
  await expect(confirm).toBeDisabled();
  await dialog.getByLabel('سبب الإلغاء').fill(REASON);
  await expect(confirm).toBeEnabled();
  await confirm.click();

  await expect(page.getByText('تم إلغاء الفاتورة')).toBeVisible();
  await expect(dialog).toBeHidden();
  await expect(registerRow(page)).toContainText('ملغاة');
  // A cancelled document offers no second cancellation.
  await expect(registerRow(page).getByRole('button', { name: 'إلغاء الفاتورة' })).toHaveCount(0);
});

test('the cancelled detail names who cancelled and why', async ({ page }) => {
  await page.goto('/#invoices');
  await expect(registerRow(page)).toContainText(invoiceNumber);
  await registerRow(page).click();

  await expect(page.getByText(`تفاصيل الفاتورة — ${invoiceNumber}`)).toBeVisible();
  await expect(page.getByText('ألغاها')).toBeVisible();
  await expect(page.getByText(REASON)).toBeVisible();
  // The row behind the overlay carries the same badge, so scope to the first.
  await expect(page.getByText('ملغاة').first()).toBeVisible();
});
