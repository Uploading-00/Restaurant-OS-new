/**
 * Minimal API helper for E2E seeding: talks to the same REST surface the apps
 * use (standard envelope), so fixtures are created through real endpoints
 * instead of raw SQL.
 */
import { E2E_API_URL } from './env';

interface Envelope<T> {
  success: boolean;
  data: T;
  error?: { code: string; message: string };
}

export async function api<T>(
  path: string,
  options: { method?: string; token?: string; body?: unknown } = {},
): Promise<T> {
  const { method = 'GET', token, body } = options;
  const res = await fetch(`${E2E_API_URL}/api/v1${path}`, {
    method,
    headers: {
      'Content-Type': 'application/json',
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const json = (await res.json()) as Envelope<T>;
  if (!res.ok || !json.success) {
    throw new Error(
      `${method} ${path} → ${res.status} ${json.error?.code ?? ''} ${json.error?.message ?? ''}`,
    );
  }
  return json.data;
}

export interface RegisteredDevice {
  device_id: string;
  device_token: string;
  status: string;
}

export interface LoginData {
  access_token: string;
  refresh_token: string;
  expires_in?: number;
  device_id?: string;
  device_token?: string;
}

export interface StorageState {
  cookies: unknown[];
  origins: { origin: string; localStorage: { name: string; value: string }[] }[];
}

/** Playwright storage state carrying the API client's localStorage keys. */
export function storageStateFor(
  origin: string,
  values: Record<string, string | number | undefined>,
): StorageState {
  return {
    cookies: [],
    origins: [
      {
        origin,
        localStorage: Object.entries(values)
          .filter(([, value]) => value !== undefined)
          .map(([name, value]) => ({ name, value: String(value) })),
      },
    ],
  };
}
