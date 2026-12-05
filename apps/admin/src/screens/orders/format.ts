/** Shared constants for the admin orders list and its parts. */

/** An unmapped status must not disappear: it falls back to the neutral tone. */
export const STATUS_TONE: Record<string, 'success' | 'warning' | 'primary' | 'danger' | 'default'> = {
  completed: 'success',
  submitted: 'primary',
  draft: 'default',
  held: 'warning',
  cancelled: 'danger',
};

export const STATUSES = ['draft', 'held', 'submitted', 'completed', 'cancelled'] as const;

export const SOURCES = ['pos', 'qr', 'kiosk', 'waiter', 'delivery'] as const;

export const PAGE_SIZE = 30;
