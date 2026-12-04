/** The cart: lines with quantity/note/void controls, then the totals block. */
import { useTranslation } from 'react-i18next';
import type { Order, OrderItem } from '@ros/types';
import { Button, Card, EmptyState } from '@ros/ui';

export function CartPanel({
  order,
  editable,
  busy,
  can,
  money,
  onChangeQty,
  onOpenNote,
  onVoidItem,
}: {
  order: Order;
  editable: boolean;
  busy: boolean;
  can: (permission: string) => boolean;
  money: (value: string) => string;
  onChangeQty: (itemId: string, delta: number) => void;
  onOpenNote: (item: OrderItem) => void;
  onVoidItem: (item: OrderItem) => void;
}) {
  const { t } = useTranslation();

  return (
    <Card style={{ maxHeight: 'calc(100vh - 210px)', overflowY: 'auto' }}>
      {order.items.length === 0 && <EmptyState message={t('order.empty')} />}
      {order.items.map((item) => (
        <div
          key={item.id}
          className="ros-row ros-row--spread"
          style={{ padding: '6px 0', borderBottom: '1px solid var(--ros-border)' }}
        >
          <div>
            <div style={{ fontWeight: 600 }}>{item.product_name}</div>
            <div style={{ color: 'var(--ros-text-muted)', fontSize: 12 }}>
              {money(item.unit_price)} × {item.quantity} = {money(item.line_total)}
            </div>
            {item.modifiers && item.modifiers.length > 0 && (
              <div style={{ color: 'var(--ros-primary)', fontSize: 11.5 }}>
                {item.modifiers.map((m) => `+ ${m.name} (${money(m.price)})`).join(' · ')}
              </div>
            )}
            {item.notes && (
              <div style={{ color: 'var(--ros-warning)', fontSize: 11.5 }}>✎ {item.notes}</div>
            )}
          </div>
          {editable && (
            <div className="ros-row">
              <Button size="sm" onClick={() => onChangeQty(item.id, -1)} disabled={busy}>−</Button>
              <strong style={{ minWidth: 22, textAlign: 'center' }}>{item.quantity}</strong>
              <Button size="sm" onClick={() => onChangeQty(item.id, +1)} disabled={busy}>+</Button>
              <Button
                size="sm"
                aria-label={`${t('order.notes')} ${item.product_name}`}
                title={t('order.notes')}
                onClick={() => onOpenNote(item)}
              >
                ✎
              </Button>
              {can('orders.edit') &&
                (item.status !== 'sent' || can('orders.void')) && (
                  <Button
                    size="sm"
                    className="ros-btn--danger"
                    aria-label={`${t('order.voidItem')} ${item.product_name}`}
                    title={t('order.voidItem')}
                    onClick={() => onVoidItem(item)}
                    disabled={busy}
                  >
                    🗑
                  </Button>
                )}
            </div>
          )}
        </div>
      ))}

      <div style={{ marginTop: 12, fontSize: 13 }}>
        <div className="ros-row ros-row--spread"><span>{t('order.subtotal')}</span><span>{money(order.subtotal)}</span></div>
        {parseFloat(order.discount_total) > 0 && (
          <div className="ros-row ros-row--spread" style={{ color: 'var(--ros-warning)' }}>
            <span>{t('order.discountTotal')}</span><span>− {money(order.discount_total)}</span>
          </div>
        )}
        {parseFloat(order.tax_total) > 0 && (
          <div className="ros-row ros-row--spread"><span>{t('order.tax')}</span><span>{money(order.tax_total)}</span></div>
        )}
        <div className="ros-row ros-row--spread" style={{ fontSize: 16, fontWeight: 700, marginTop: 6 }}>
          <span>{t('order.total')}</span><span>{money(order.total)}</span>
        </div>
        {parseFloat(order.paid_total) > 0 && (
          <>
            <div className="ros-row ros-row--spread" style={{ color: 'var(--ros-success)' }}>
              <span>{t('order.paid')}</span><span>{money(order.paid_total)}</span>
            </div>
            <div className="ros-row ros-row--spread">
              <span>{t('order.due')}</span><span>{money(order.due_total)}</span>
            </div>
          </>
        )}
      </div>
    </Card>
  );
}
