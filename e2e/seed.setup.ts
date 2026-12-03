/**
 * Seeds the E2E installation through the public/persisted API:
 *  - one section + table + category + product (what POS/KDS need),
 *  - an authorized `pos` and `kds` device, each with its own signed-in session
 *    written as a storage state (the device gate refuses unapproved devices,
 *    so the owner authorizes them the same way the Devices screen does).
 *
 * The owner token comes from the browser session cached by `auth.setup.ts`.
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { test as setup, expect } from '@playwright/test';
import { api, storageStateFor, type LoginData, type RegisteredDevice } from './api';
import {
  E2E_KDS_URL,
  E2E_OWNER,
  E2E_POS_URL,
  E2E_STATE_PATH,
} from './env';

function ownerTokenFromAdminState(): string {
  const state = JSON.parse(readFileSync(E2E_STATE_PATH, 'utf8')) as {
    origins: { localStorage: { name: string; value: string }[] }[];
  };
  for (const origin of state.origins) {
    const entry = origin.localStorage.find((item) => item.name === 'ros.access');
    if (entry) return entry.value;
  }
  throw new Error('admin storage state has no access token');
}

async function provisionDevice(
  ownerToken: string,
  appType: 'pos' | 'kds',
  name: string,
): Promise<LoginData> {
  const device = await api<RegisteredDevice>('/devices/register', {
    method: 'POST',
    body: { name, app_type: appType },
  });
  expect(device.status).toBe('pending');

  await api(`/devices/${device.device_id}/authorize`, {
    method: 'POST',
    token: ownerToken,
    body: {},
  });

  return api<LoginData>('/auth/login', {
    method: 'POST',
    body: {
      username: E2E_OWNER.username,
      password: E2E_OWNER.password,
      app_type: appType,
      device_id: device.device_id,
      device_token: device.device_token,
    },
  });
}

setup('seed catalog, tables and app devices', async () => {
  const token = ownerTokenFromAdminState();

  const section = await api<{ id: string }>('/table-sections', {
    method: 'POST',
    token,
    body: { name: 'الصالة' },
  });
  await api('/tables', {
    method: 'POST',
    token,
    body: { name: 'T1', seats: 4, section_id: section.id },
  });

  const category = await api<{ id: string }>('/categories', {
    method: 'POST',
    token,
    body: { name: 'أطباق' },
  });
  await api('/products', {
    method: 'POST',
    token,
    body: { sku: 'BRG', name: 'برجر', price: '40.00', category_id: category.id },
  });

  for (const [appType, origin, file] of [
    ['pos', E2E_POS_URL, 'e2e/.auth/pos.json'],
    ['kds', E2E_KDS_URL, 'e2e/.auth/kds.json'],
  ] as const) {
    const session = await provisionDevice(token, appType, `e2e-${appType}`);
    writeFileSync(
      file,
      JSON.stringify(
        storageStateFor(origin, {
          'ros.server': 'http://127.0.0.1:8090',
          'ros.access': session.access_token,
          'ros.refresh': session.refresh_token,
          'ros.access_expires': Date.now() + (session.expires_in ?? 900) * 1000,
          'ros.device_id': session.device_id,
          'ros.device_token': session.device_token,
          'ros.locale': 'ar',
        }),
        null,
        2,
      ),
    );
  }
});
