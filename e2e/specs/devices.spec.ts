/**
 * The device console through the real admin screen: register a device from the
 * dialog and read its one-time credentials, authorize it, rename it, rotate its
 * pairing token, then delete it with the name in the confirmation. Spec 8:
 * devices on the LAN are not trusted by network position — pair → authorize.
 * Serial: every case works on the device the first one registers.
 */
import { test, expect, type Page } from '@playwright/test';

test.describe.configure({ mode: 'serial' });

const DEVICE = 'e2e-paired';
const RENAMED = 'e2e-paired-renamed';

/** Each device row is a named group, so it can be addressed by its device name. */
const row = (page: Page, name: string) => page.getByRole('group', { name, exact: true });

/** The one-time credentials dialog — the only dialog with a token field. */
const credsDialog = (page: Page) =>
  page.getByRole('dialog').filter({ has: page.getByLabel('device_token') });

let firstToken = '';

test('a device is registered from the dialog and its credentials are shown once', async ({
  page,
}) => {
  await page.goto('/#devices');
  await expect(page.getByRole('heading', { name: 'الأجهزة' })).toBeVisible();

  await page.getByRole('button', { name: '+ الجهاز' }).click();
  const create = page.getByRole('dialog');
  await create.getByLabel('الجهاز').fill(DEVICE);
  await create.getByLabel('النوع').selectOption('kds');
  await create.getByRole('button', { name: 'إضافة' }).click();

  // The issued credentials dialog replaces the form and cannot be reopened.
  const issued = credsDialog(page);
  await expect(issued).toBeVisible();
  const token = await issued.getByLabel('device_token').inputValue();
  expect(token.length).toBeGreaterThan(20);
  expect(await issued.getByLabel('device_id').inputValue()).toBeTruthy();
  firstToken = token;
  await issued.getByRole('button', { name: 'تأكيد' }).click();
  await expect(issued).toBeHidden();

  // The new device starts pending — pairing never grants trust by itself.
  const created = row(page, DEVICE);
  await expect(created).toContainText('kds');
  await expect(created).toContainText('pending');
});

test('a pending device is authorized and then revoked', async ({ page }) => {
  await page.goto('/#devices');

  await row(page, DEVICE).getByRole('button', { name: 'تفويض' }).click();
  await expect(row(page, DEVICE)).toContainText('authorized');

  await row(page, DEVICE).getByRole('button', { name: 'إلغاء التفويض' }).click();
  await expect(row(page, DEVICE)).toContainText('revoked');
});

test('renaming a device updates its row and survives a reload', async ({ page }) => {
  await page.goto('/#devices');

  await row(page, DEVICE).getByRole('button', { name: new RegExp(`تعديل ${DEVICE}`) }).click();
  const dialog = page.getByRole('dialog');
  // The rename form opens with the current name.
  await expect(dialog.getByLabel('الجهاز')).toHaveValue(DEVICE);
  await dialog.getByLabel('الجهاز').fill(RENAMED);
  await dialog.getByRole('button', { name: 'حفظ' }).click();
  await expect(dialog).toBeHidden();

  await expect(row(page, RENAMED)).toContainText('revoked');
  await page.reload();
  await expect(row(page, RENAMED)).toContainText('revoked');
  // The old name is gone from the list, not just from the row.
  await expect(page.getByRole('group', { name: DEVICE, exact: true })).toHaveCount(0);
});

test('rotating the token asks first and issues a new one', async ({ page }) => {
  await page.goto('/#devices');

  await row(page, RENAMED).getByRole('button', { name: new RegExp(`تدوير التوكن ${RENAMED}`) }).click();
  const confirm = page.getByRole('dialog');
  // The confirmation states the consequence: old token dies, sessions end.
  await expect(confirm).toContainText('يتوقف التوكن القديم');
  await confirm.getByRole('button', { name: 'تدوير التوكن' }).click();

  const issued = credsDialog(page);
  const token = await issued.getByLabel('device_token').inputValue();
  expect(token).toBeTruthy();
  expect(token).not.toBe(firstToken);
  await issued.getByRole('button', { name: 'تأكيد' }).click();
  await expect(issued).toBeHidden();
});

test('deleting a device names it in the confirmation and removes the row', async ({ page }) => {
  await page.goto('/#devices');

  await row(page, RENAMED).getByRole('button', { name: new RegExp(`حذف ${RENAMED}`) }).click();
  const confirm = page.getByRole('dialog');
  await expect(confirm).toContainText(RENAMED);
  await confirm.getByRole('button', { name: 'حذف' }).click();

  await expect(row(page, RENAMED)).toHaveCount(0);
});
