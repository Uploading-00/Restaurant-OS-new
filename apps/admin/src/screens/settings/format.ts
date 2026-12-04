/** Small helpers shared by the settings cards. */
import { ApiClientError } from '@ros/api-client';

/** Human-readable size for the metrics/backup rows. */
export function formatBytes(bytes: number | undefined): string {
  if (!bytes || bytes < 1) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(value >= 100 || unit === 0 ? 0 : 1)} ${units[unit]}`;
}

/** The server's own message when it sent one; a translated fallback otherwise. */
export function errorText(e: unknown, fallback: string): string {
  return e instanceof ApiClientError ? e.message : fallback;
}
