/** Shared constants and helpers for the devices screen and its parts. */
import type { DeviceAppType } from '@ros/types';

/**
 * The device kinds the server's CHECK constraint accepts — typed by the
 * generated union so this list can never drift from the server (qr/kiosk
 * were missing here once, and the register dialog could not provision them).
 */
export const APP_TYPES: readonly DeviceAppType[] = [
  'pos',
  'kds',
  'waiter',
  'admin',
  'reports',
  'customer_display',
  'qr',
  'kiosk',
];

export type AppType = DeviceAppType;

/** What the server hands out once: the device id and its pairing token. */
export interface DeviceCredentials {
  device_id: string;
  device_token: string;
}

/** pending never grants trust by itself; revoked is a hard stop. */
export const statusTone = (status: string): 'success' | 'warning' | 'danger' =>
  status === 'authorized' ? 'success' : status === 'pending' ? 'warning' : 'danger';
