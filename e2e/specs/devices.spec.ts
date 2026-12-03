/**
 * Device authorization gate through the real admin screen: a freshly paired
 * device is pending, the owner authorizes it, then revokes it again. Uses the
 * public pairing endpoint a real client calls, so no fixture rows are faked.
 */
import { test, expect } from '@playwright/test';
import { E2E_API_URL } from '../env';

test('owner authorizes and revokes a newly paired device', async ({ page, request }) => {
  const probe = `e2e-probe-${Date.now()}`;
  const registered = await request.post(`${E2E_API_URL}/api/v1/devices/register`, {
    data: { name: probe, app_type: 'pos' },
  });
  expect(registered.ok()).toBeTruthy();
  const body = (await registered.json()) as { data: { status: string } };
  expect(body.data.status).toBe('pending');

  await page.goto('/#devices');

  const row = page.locator('.ros-row', { hasText: probe }).last();
  await expect(row).toContainText('pending');

  await row.getByRole('button', { name: 'تفويض' }).click();
  await expect(row).toContainText('authorized');

  await row.getByRole('button', { name: 'إلغاء التفويض' }).click();
  await expect(row).toContainText('revoked');
});
