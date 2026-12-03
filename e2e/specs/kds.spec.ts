/**
 * Kitchen display: the order just submitted by the POS test shows up as a
 * ticket, can be started and marked ready. Runs after the POS project so the
 * ticket exists.
 */
import { test, expect } from '@playwright/test';

test('kitchen starts and finishes the ticket sent by POS', async ({ page }) => {
  await page.goto('/');

  await expect(page.getByRole('heading', { name: 'شاشة المطبخ' })).toBeVisible({ timeout: 30_000 });

  // The item row is a card too; anchor on the ticket header instead.
  const ticket = page.locator('.ros-card', { hasText: /طلب #/ }).last();
  await expect(ticket).toBeVisible();
  await expect(ticket).toContainText('برجر');
  await expect(ticket).toContainText('بانتظار البدء');

  await ticket.getByRole('button', { name: 'بدء التحضير' }).click();
  await expect(ticket).toContainText('قيد التحضير');

  await ticket.getByRole('button', { name: 'تم التحضير' }).click();
  await expect(ticket).toContainText('جاهزة للتقديم');
});
