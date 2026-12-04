/** Order status → badge tone (the same mapping the floor and history use). */
import type { Order, OrderStatus } from '@ros/types';
import type { BadgeTone } from '@ros/ui';

export const STATUS_TONE: Record<OrderStatus, BadgeTone> = {
  draft: 'default',
  held: 'warning',
  submitted: 'primary',
  completed: 'success',
  cancelled: 'danger',
};

/** The order still accepts line, discount and action edits. */
export function isEditable(order: Pick<Order, 'status'>): boolean {
  return order.status === 'draft' || order.status === 'held' || order.status === 'submitted';
}
