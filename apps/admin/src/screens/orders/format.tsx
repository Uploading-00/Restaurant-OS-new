/** Shared display pieces of the admin orders list: status tone, badge and filter options. */
import { useTranslation } from 'react-i18next';
import { Badge } from '@ros/ui';

/** An unmapped status must not disappear: it falls back to the neutral tone. */
const STATUS_TONE: Record<string, 'success' | 'warning' | 'primary' | 'danger' | 'default'> = {
  completed: 'success',
  submitted: 'primary',
  draft: 'default',
  held: 'warning',
  cancelled: 'danger',
};

export const STATUSES = ['draft', 'held', 'submitted', 'completed', 'cancelled'] as const;

export const SOURCES = ['pos', 'qr', 'kiosk', 'waiter', 'delivery'] as const;

/** The list and the detail render the same status, so they share one badge. */
export function OrderStatusBadge({ status }: { status: string }) {
  const { t } = useTranslation();

  return <Badge tone={STATUS_TONE[status] ?? 'default'}>{t(`order.${status}`)}</Badge>;
}
