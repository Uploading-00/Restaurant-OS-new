/**
 * Financial reports against real data: the X report reflects the order the POS
 * spec paid (40.00), and closing the day produces the first sequential Z.
 * Runs after the POS project.
 */
import { test, expect } from '@playwright/test';

test('X reflects the paid order and closing the day issues Z-0001', async ({ page }) => {
  await page.goto('/#finreports');
  await expect(page.getByRole('heading', { name: 'التقارير المالية' })).toBeVisible();

  const xCard = page.locator('.ros-card').filter({ hasText: 'تقرير X' }).first();
  await expect(xCard).toContainText('عدد الفواتير');
  await expect(xCard).toContainText('40.00');

  await page.getByRole('button', { name: 'إقفال اليوم (Z)' }).click();
  const confirm = page.getByRole('dialog');
  await expect(confirm).toBeVisible();
  await confirm.getByRole('button', { name: 'إقفال اليوم (Z)' }).click();
  await expect(confirm).toBeHidden();

  const history = page.locator('.ros-card').filter({ hasText: 'سجل تقارير Z' }).last();
  await expect(history).toContainText('Z-0001');
});
