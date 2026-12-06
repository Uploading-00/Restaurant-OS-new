/**
 * Restaurant settings through the real admin screen (system.configuration):
 * the legal identity fields the server always stored are editable, and a save
 * is persisted — a reload reads them back from the server, not from state.
 */
import { test, expect } from '@playwright/test';

const LEGAL_NAME = 'E2E Restaurant LLC';
const ADDRESS = '12 Test Street, Riyadh';
const PHONE = '+966500000001';
const EMAIL = 'e2e-settings@example.com';

test('legal name, address, phone and email save and survive a reload', async ({ page }) => {
  await page.goto('/#settings');
  await expect(page.getByRole('heading', { name: 'الإعدادات', exact: true })).toBeVisible();

  await page.getByLabel('الاسم القانوني').fill(LEGAL_NAME);
  await page.getByLabel('العنوان').fill(ADDRESS);
  await page.getByLabel('الهاتف').fill(PHONE);
  await page.getByLabel('البريد الإلكتروني').fill(EMAIL);

  // The settings form's save button comes first; the backup schedule further
  // down the page has its own "حفظ".
  await page.getByRole('button', { name: 'حفظ', exact: true }).first().click();
  await expect(page.getByText('حفظ ✓')).toBeVisible();

  // A reload fetches the singleton from the server: the values must be there.
  await page.reload();
  await expect(page.getByLabel('الاسم القانوني')).toHaveValue(LEGAL_NAME);
  await expect(page.getByLabel('العنوان')).toHaveValue(ADDRESS);
  await expect(page.getByLabel('الهاتف')).toHaveValue(PHONE);
  await expect(page.getByLabel('البريد الإلكتروني')).toHaveValue(EMAIL);
});
