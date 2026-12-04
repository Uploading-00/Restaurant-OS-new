/** Order status → badge tone (the same mapping the floor and history use). */
import type { OrderStatus } from '@ros/types';
import type { BadgeTone } from '@ros/ui';

export const STATUS_TONE: Record<OrderStatus, BadgeTone> = {
  draft: 'default',
  held: 'warning',
  submitted: 'primary',
  completed: 'success',
  cancelled: 'danger',
};
