/**
 * Lifecycle actions for the open order. Which buttons exist depends on the
 * status and on permissions; the server enforces both regardless.
 */
import { useTranslation } from 'react-i18next';
import type { Order } from '@ros/types';
import { Button, Card } from '@ros/ui';

export function OrderActions({
  order,
  busy,
  can,
  money,
  onTransition,
  onCheckout,
  onDiscount,
  onSplit,
  onTransfer,
  onMerge,
  onCancel,
}: {
  order: Order;
  busy: boolean;
  can: (permission: string) => boolean;
  money: (value: string) => string;
  onTransition: (action: 'submit' | 'hold' | 'resume' | 'complete') => void;
  onCheckout: () => void;
  onDiscount: () => void;
  onSplit: () => void;
  onTransfer: () => void;
  onMerge: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const editable =
    order.status === 'draft' || order.status === 'held' || order.status === 'submitted';

  return (
    <Card style={{ marginTop: 12 }}>
      <div className="ros-grid" style={{ gridTemplateColumns: '1fr 1fr' }}>
        {order.status === 'held' ? (
          <Button variant="primary" onClick={() => onTransition('resume')}>{t('order.resume')}</Button>
        ) : (
          order.status === 'draft' && (
            <Button onClick={() => onTransition('hold')} disabled={busy}>{t('order.hold')}</Button>
          )
        )}
        {(order.status === 'draft' || order.status === 'held') && (
          <Button
            variant="primary"
            onClick={() => onTransition('submit')}
            disabled={busy || order.items.length === 0}
          >
            {t('order.submit')} →
          </Button>
        )}
        {order.status === 'submitted' && (
          <Button variant="success" style={{ gridColumn: '1 / -1' }} onClick={onCheckout}>
            💳 {t('order.checkout')} · {money(order.due_total)}
          </Button>
        )}
        {editable && (
          <>
            {can('orders.discount') && (
              <Button onClick={onDiscount}>{t('order.discount')}</Button>
            )}
            {can('orders.edit') && (
              <>
                <Button onClick={onSplit}>{t('order.split')}</Button>
                <Button onClick={onTransfer} disabled={!order.table_id}>{t('order.transfer')}</Button>
                <Button onClick={onMerge}>{t('order.merge')}</Button>
              </>
            )}
            {can('orders.cancel') && (
              <Button variant="danger" style={{ gridColumn: '1 / -1' }} onClick={onCancel}>
                {t('order.cancelOrder')}
              </Button>
            )}
          </>
        )}
      </div>
    </Card>
  );
}
