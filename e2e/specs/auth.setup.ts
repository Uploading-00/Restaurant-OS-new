/**
 * Signs in once and caches the browser storage state for the other specs.
 *
 * The E2E database is empty, so this first login also exercises the documented
 * first-run bootstrap: the device registers itself, the server auto-authorizes
 * it because no authorized device exists yet, and the token is persisted.
 */
import { test as setup, expect } from '@playwright/test';
import { E2E_API_URL, E2E_OWNER, E2E_STATE_PATH } from '../env';

setup('owner signs in once', async ({ page }) => {
  await page.addInitScript(
    ([api, locale]) => {
      localStorage.setItem('ros.server', api);
      localStorage.setItem('ros.locale', locale);
    },
    [E2E_API_URL, 'ar'] as const,
  );
  await page.goto('/');

  await expect(page.getByRole('heading', { name: 'Restaurant OS' })).toBeVisible();
  await page.getByRole('button', { name: 'دخول بكلمة المرور' }).click();
  await page.getByLabel('اسم المستخدم').fill(E2E_OWNER.username);
  await page.getByLabel('كلمة المرور').fill(E2E_OWNER.password);
  await page.getByRole('button', { name: 'دخول بكلمة المرور' }).click();

  await expect(page.getByRole('heading', { name: 'نظرة عامة' })).toBeVisible({ timeout: 30_000 });
  await page.context().storageState({ path: E2E_STATE_PATH });
});
