/**
 * Regression guard for dialog positioning.
 *
 * An animated ancestor with a lingering `transform` used to become the
 * containing block for `position: fixed`, so dialogs were clipped above the
 * viewport. Dialogs now render in a portal on `document.body`; this test fails
 * if one is ever positioned outside the visible viewport again.
 */
import { test, expect } from '@playwright/test';

test('dialog stays fully inside the viewport', async ({ page }) => {
  await page.goto('/#inventory');
  await page.getByRole('button', { name: 'إضافة صنف' }).click();

  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeVisible();

  const box = await dialog.boundingBox();
  const viewport = page.viewportSize();
  expect(box).not.toBeNull();
  expect(viewport).not.toBeNull();
  if (!box || !viewport) return;

  expect(box.y).toBeGreaterThanOrEqual(0);
  expect(box.y + box.height).toBeLessThanOrEqual(viewport.height);
  expect(box.x).toBeGreaterThanOrEqual(0);
  expect(box.x + box.width).toBeLessThanOrEqual(viewport.width);

  // The portal target is the document body, not the animated screen container.
  await expect(dialog.locator('xpath=ancestor::body[1]')).toHaveCount(1);

  await page.keyboard.press('Escape');
  await expect(dialog).toBeHidden();
});
