/**
 * Catalog management through the real UI: the seeded product is listed with its
 * category, then a category and a product are created, toggled inactive, opened
 * in the two wide editors and finally deleted so the suite leaves no residue.
 * Serial: each step depends on the record the previous one created.
 */
import { test, expect } from '@playwright/test';
import { api } from '../api';

test.describe.configure({ mode: 'serial' });

const PRODUCT_SKU = 'HMS';
const PRODUCT_NAME = 'حمص بالطحينة';
const CATEGORY_NAME = 'مقبلات';

test('the catalog lists the seeded product with its category', async ({ page }) => {
  await page.goto('/#catalog');

  const row = page.locator('tbody tr', { hasText: 'BRG' });
  await expect(row).toBeVisible();
  await expect(row).toContainText('برجر');
  await expect(row).toContainText('أطباق');
  await expect(row.getByText('مفعل')).toBeVisible();

  // The category chips card sits under the table in the default view.
  await expect(page.locator('.ros-card').filter({ hasText: 'التصنيفات' })).toContainText('أطباق');
});

test('a category is created from its card', async ({ page }) => {
  await page.goto('/#catalog');

  const card = page.locator('.ros-card').filter({ hasText: 'التصنيفات' });
  await card.getByRole('button', { name: 'إضافة' }).click();

  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('اسم المنتج').fill(CATEGORY_NAME);
  await dialog.getByRole('button', { name: 'إضافة' }).click();
  await expect(dialog).toBeHidden();

  await expect(card).toContainText(CATEGORY_NAME);
});

test('a product is created and listed under its category', async ({ page }) => {
  await page.goto('/#catalog');

  const card = page.locator('.ros-card').filter({ hasText: 'المنتجات' });
  await card.getByRole('button', { name: 'إضافة' }).click();

  const dialog = page.getByRole('dialog');
  // Creating is refused until sku, name and price are all filled.
  const create = dialog.getByRole('button', { name: 'إضافة' });
  await expect(create).toBeDisabled();

  await dialog.getByLabel('رمز المنتج').fill(PRODUCT_SKU);
  await dialog.getByLabel('اسم المنتج').fill(PRODUCT_NAME);
  await dialog.getByLabel('السعر').fill('18');
  await dialog.getByLabel('التصنيف').selectOption({ label: CATEGORY_NAME });
  await expect(create).toBeEnabled();
  await create.click();
  await expect(dialog).toBeHidden();

  const row = page.locator('tbody tr', { hasText: PRODUCT_SKU });
  await expect(row).toBeVisible();
  await expect(row).toContainText(PRODUCT_NAME);
  await expect(row).toContainText(CATEGORY_NAME);
  await expect(row).toContainText('18');
});

test('toggling a product flips its active badge', async ({ page }) => {
  await page.goto('/#catalog');
  const row = page.locator('tbody tr', { hasText: PRODUCT_SKU });

  await row.getByRole('button', { name: `معطل ${PRODUCT_NAME}` }).click();
  await expect(row.getByText('معطل')).toBeVisible();

  await row.getByRole('button', { name: `مفعل ${PRODUCT_NAME}` }).click();
  await expect(row.getByText('مفعل')).toBeVisible();
});

test('the ingredient and modifier editors open for the product', async ({ page }) => {
  await page.goto('/#catalog');
  const row = page.locator('tbody tr', { hasText: PRODUCT_SKU });

  await row.getByRole('button', { name: `المكونات المرتبطة ${PRODUCT_NAME}` }).click();
  const ingredients = page.getByRole('dialog');
  await expect(ingredients).toContainText(`المكونات المرتبطة — ${PRODUCT_NAME}`);
  await expect(ingredients).toContainText('لا مكونات مرتبطة');
  // Adding a row and saving zero-quantity links must not be offered as a change.
  await ingredients.getByRole('button', { name: '+ المكونات المرتبطة' }).click();
  await expect(ingredients.getByRole('combobox')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(ingredients).toBeHidden();

  await row.getByRole('button', { name: `الإضافات ${PRODUCT_NAME}` }).click();
  const modifiers = page.getByRole('dialog');
  await expect(modifiers).toContainText(`إضافات ${PRODUCT_NAME}`);
  await expect(modifiers.getByPlaceholder('اسم الإضافة')).toBeVisible();
  await expect(modifiers.getByPlaceholder('السعر')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(modifiers).toBeHidden();
});

test('the ingredient links of the product are saved and reload from the server', async ({ page }) => {
  await page.goto('/#catalog');

  // The editor needs an inventory item to link; reuse the seeded one when the
  // earlier inventory project created any, otherwise make one through the API.
  const token = await page.evaluate(() => localStorage.getItem('ros.access'));
  if (!token) throw new Error('the admin session has no access token');
  const listed = await api<{ items: { id: string; name: string; is_active: boolean }[] }>(
    '/inventory?page_size=200',
    { token },
  );
  const item =
    listed.items.filter((i) => i.is_active)[0] ??
    (await api<{ id: string; name: string }>('/inventory', {
      method: 'POST',
      token,
      body: {
        sku: 'CAT-ING',
        name: 'زيت زيتون للاختبار',
        unit: 'kg',
        reorder_level: '0',
        cost_per_unit: '1',
        opening_qty: '5',
      },
    }));

  const row = page.locator('tbody tr', { hasText: PRODUCT_SKU });
  await row.getByRole('button', { name: `المكونات المرتبطة ${PRODUCT_NAME}` }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('button', { name: '+ المكونات المرتبطة' }).click();
  await dialog.getByRole('combobox').selectOption({ label: item.name });
  await dialog.getByPlaceholder('الكمية لكل وحدة من المنتج').fill('0.25');
  await dialog.getByRole('button', { name: 'حفظ المكونات' }).click();
  await expect(dialog).toBeHidden();

  // Reopening reads the links back from the server, not from local state.
  await row.getByRole('button', { name: `المكونات المرتبطة ${PRODUCT_NAME}` }).click();
  const reopened = page.getByRole('dialog');
  await expect(reopened.getByRole('combobox')).toHaveValue(item.id);
  await expect(reopened.getByPlaceholder('الكمية لكل وحدة من المنتج')).toHaveValue(/^0\.25/);
  await page.keyboard.press('Escape');
  await expect(reopened).toBeHidden();
});

test('deleting the product asks for confirmation and removes it', async ({ page }) => {
  await page.goto('/#catalog');
  const row = page.locator('tbody tr', { hasText: PRODUCT_SKU });

  const asked: string[] = [];
  page.on('dialog', (dialog) => {
    asked.push(dialog.message());
    void dialog.accept();
  });

  await row.getByRole('button', { name: `حذف ${PRODUCT_NAME}` }).click();
  await expect(row).toBeHidden();

  // The confirm names the product, so the click is not a silent delete.
  expect(asked).toEqual([`حذف — ${PRODUCT_NAME}?`]);
  await expect(page.locator('tbody tr', { hasText: 'BRG' })).toBeVisible();
});
