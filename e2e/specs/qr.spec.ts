/**
 * Product Scope v1.1 — W2 QR Menu happy path (guest, no login):
 * device self-registration → pending → owner authorizes → menu loads →
 * cart → submit → confirmation with order reference → the order lands in
 * the unified lane with source=qr (visible to the POS via the API).
 * NO payment here — collection is cashier-only (approved scope §1).
 */
import { expect, test } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { E2E_API_URL, E2E_QR_URL } from '../env';

type Device = { device_id: string; status: string };

async function ownerToken(): Promise<string> {
  const state = JSON.parse(readFileSync('e2e/.auth/state.json', 'utf8')) as {
    origins: { localStorage: { name: string; value: string }[] }[];
  };
  for (const origin of state.origins) {
    const entry = origin.localStorage.find((item) => item.name === 'ros.access');
    if (entry) return entry.value;
  }
  throw new Error('admin storage state has no access token');
}

test('guest orders from the QR menu — pending → authorized → order with source=qr', async ({
  page,
}) => {
  const owner = { Authorization: `Bearer ${await ownerToken()}` };
  const api = async (path: string, init?: RequestInit) => {
    const resp = await fetch(`${E2E_API_URL}/api/v1${path}`, {
      ...init,
      headers: { 'Content-Type': 'application/json', ...owner, ...(init?.headers ?? {}) },
    });
    const body = await resp.json();
    return { status: resp.status, body };
  };

  // Open the QR menu with the server address baked into the URL (as a real
  // QR code would). Fresh browser → the app self-registers a qr device and
  // lands on the "pending authorization" screen.
  await page.goto(`${E2E_QR_URL}/?server=${E2E_API_URL}`);
  await expect(page.getByText('بانتظار الاعتماد')).toBeVisible({ timeout: 20_000 });

  // Owner authorizes the new pending qr device (Devices-lane behavior).
  // StrictMode may register twice; authorize EVERY pending qr device — the
  // app's localStorage pair belongs to whichever it registered last.
  const { body: list } = await api('/devices');
  // NOTE: the devices LIST returns rows keyed `id` (register returns
  // `device_id` — different shape on purpose).
  const pendingDevices = list.data.items.filter(
    (d: Device) => d.app_type === 'qr' && d.status === 'pending',
  ) as { id: string }[];
  expect(pendingDevices.length, 'a pending qr device exists').toBeGreaterThan(0);
  for (const d of pendingDevices) {
    const authResp = await api(`/devices/${d.id}/authorize`, {
      method: 'POST',
      body: JSON.stringify({}),
    });
    expect(authResp.status).toBe(200);
  }

  // Reload → device identity accepted → menu renders with seeded products.
  await page.reload();
  await expect(page.getByRole('heading', { name: 'القائمة' })).toBeVisible({
    timeout: 20_000,
  });
  await expect(page.getByText('برجر').first()).toBeVisible();

  // Tap the seeded burger → detail overlay → add to cart.
  await page.getByText('برجر').first().click();
  await expect(page.getByRole('button', { name: 'أضف للسلة' })).toBeVisible();
  await page.getByRole('button', { name: 'أضف للسلة' }).click();

  // Cart bar appears with the server-priced total; submit the order.
  await expect(page.getByText('إرسال الطلب')).toBeVisible();
  await page.getByText('إرسال الطلب').click();

  // Confirmation with the order reference.
  await expect(page.getByText('تم إرسال طلبك')).toBeVisible({ timeout: 15_000 });
  const refText = await page.locator('.ros-num', { hasText: '#' }).first().innerText();
  const orderNumber = Number(refText.replace('#', '').trim());
  expect(orderNumber).toBeGreaterThan(0);

  // Unified lane: the order exists with source=qr, unpaid draft, and the
  // POS lane (owner) can see it via the channel filter.
  const { body: filtered } = await api('/orders?source=qr');
  const qrOrders = filtered.data.items as {
    id: string;
    order_source: string;
    order_number: number;
    status: string;
  }[];
  const placed = qrOrders.find((o) => o.order_number === orderNumber);
  expect(placed, 'placed order visible through the qr filter').toBeTruthy();
  expect(placed!.order_source).toBe('qr');
  expect(placed!.status).toBe('draft', 'unpaid draft — payment is cashier-only');
});
