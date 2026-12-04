/**
 * Device-channel client for the Self-Service Kiosk: plain fetch with the device pair
 * headers (X-Device-Id / X-Device-Token). No user session, no JWT — the
 * registered device IS the identity (registered → authorized by an admin).
 */

const LS = {
  server: 'rosk.server',
  deviceId: 'rosk.device_id',
  deviceToken: 'rosk.device_token',
};

export function serverUrl(): string {
  const fromUrl = new URLSearchParams(location.search).get('server');
  if (fromUrl) localStorage.setItem(LS.server, fromUrl.replace(/\/+$/, ''));
  const stored = localStorage.getItem(LS.server);
  return (stored ?? '').replace(/\/+$/, '');
}

export function setServerUrl(url: string): void {
  localStorage.setItem(LS.server, url.trim().replace(/\/+$/, ''));
}

/** Register this browser as a qr device (open endpoint) and persist the
 *  pair. Re-registering with the same stored credentials is a no-op. */
export async function ensureDevice(): Promise<void> {
  const base = serverUrl();
  if (!base) throw new Error('no server');
  const existingId = localStorage.getItem(LS.deviceId);
  const existingToken = localStorage.getItem(LS.deviceToken);
  if (existingId && existingToken) {
    // Probe: if the stored device is still valid we're done — and we must
    // CLEAR the pending flag, or the UI stays stuck on "awaiting
    // authorization" forever even though the device was authorized.
    const probe = await fetch(`${base}/api/v1/device/menu`, {
      headers: { 'x-device-id': existingId, 'x-device-token': existingToken },
    });
    if (probe.ok) {
      localStorage.setItem('rosk.pending', '0');
      return;
    }
  }
  const resp = await fetch(`${base}/api/v1/devices/register`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      name: `kiosk-${navigator.platform || 'web'}-${Date.now().toString(36)}`,
      app_type: 'kiosk',
    }),
  });
  if (!resp.ok) throw new Error('device register failed');
  const body = (await resp.json()) as {
    data: { device_id: string; device_token: string; status: string };
  };
  localStorage.setItem(LS.deviceId, body.data.device_id);
  localStorage.setItem(LS.deviceToken, body.data.device_token);
  localStorage.setItem('rosk.pending', body.data.status === 'pending' ? '1' : '0');
}

export function devicePending(): boolean {
  return localStorage.getItem('rosk.pending') === '1';
}

export function clearDevice(): void {
  localStorage.removeItem(LS.deviceId);
  localStorage.removeItem(LS.deviceToken);
  localStorage.removeItem('rosk.pending');
}

async function deviceFetch<T>(path: string, init?: RequestInit): Promise<T> {
  const id = localStorage.getItem(LS.deviceId);
  const token = localStorage.getItem(LS.deviceToken);
  const resp = await fetch(`${serverUrl()}/api/v1${path}`, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      'x-device-id': id ?? '',
      'x-device-token': token ?? '',
      ...(init?.headers ?? {}),
    },
  });
  const body = (await resp.json()) as {
    success: boolean;
    data?: T;
    error?: { message: string };
  };
  if (!body.success) {
    throw new Error(body.error?.message ?? `request failed (${resp.status})`);
  }
  return body.data as T;
}

// ---------------------------------------------------------------------------
// Menu & orders
// ---------------------------------------------------------------------------

export interface MenuCategory {
  id: string;
  name: string;
  color: string | null;
  is_active: boolean;
}

export interface MenuItem {
  id: string;
  category_id: string | null;
  name: string;
  description: string | null;
  price: string;
  image_path: string | null;
  is_active: boolean;
}

export interface MenuModifier {
  id: string;
  name: string;
  price: string;
  is_active: boolean;
}

export interface MenuBundle {
  categories: MenuCategory[];
  products: MenuItem[];
  modifiers: MenuModifier[];
  product_modifiers: { product_id: string; modifier_id: string }[];
}

export function loadMenu(): Promise<MenuBundle> {
  return deviceFetch<MenuBundle>('/device/menu');
}

export interface DeviceOrderResult {
  id: string;
  order_number: number;
  order_source: string;
  status: string;
  total: string;
  currency: string;
}

export interface DeviceOrderLine {
  product_name: string;
  quantity: number;
  line_total: string;
  modifiers?: { name: string; price: string }[];
}

export interface DeviceOrderStatus {
  id: string;
  status: string;
  order_source: string;
}

export function createDeviceOrder(payload: {
  client_ref: string;
  order_type?: string;
  table_id?: string;
  items: {
    product_id: string;
    quantity: number;
    modifier_ids?: string[];
    notes?: string;
  }[];
  notes?: string;
}): Promise<DeviceOrderResult> {
  return deviceFetch<DeviceOrderResult>('/device/orders', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export function orderStatus(id: string): Promise<DeviceOrderStatus> {
  return deviceFetch<DeviceOrderStatus>(`/device/orders/${id}/status`);
}

export function orderDetails(id: string): Promise<{
  id: string;
  status: string;
  total: string;
  items: DeviceOrderLine[];
}> {
  return deviceFetch(`/device/orders/${id}`);
}
