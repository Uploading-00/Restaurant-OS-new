/** Shared constants and helpers for the devices screen and its parts. */

export const APP_TYPES = ['pos', 'kds', 'waiter', 'admin', 'reports', 'customer_display'] as const;

export type AppType = (typeof APP_TYPES)[number];

/** What the server hands out once: the device id and its pairing token. */
export interface DeviceCredentials {
  device_id: string;
  device_token: string;
}

/** pending never grants trust by itself; revoked is a hard stop. */
export const statusTone = (status: string): 'success' | 'warning' | 'danger' =>
  status === 'authorized' ? 'success' : status === 'pending' ? 'warning' : 'danger';
