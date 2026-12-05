/** The read-only order detail: header state, lines and the money breakdown. */
import { useTranslation } from 'react-i18next';
import { formatDateTime, formatMoney } from '@ros/i18n';
import type { Order } from '@ros/types';
import { Badge, DataTable, Dialog } from '@ros/ui';
import { STATUS_TONE } from './format';

export function OrderDetailDialog({ order, onClose }: { order: Order | null; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language;

  return (
    <Dialog
      open={Boolean(order)}
      onClose={onClose}
      title={t('order.title', { number: order?.order_number ?? '' })}
      wide
    >
      {order && (
        <div>
          <div className="ros-row ros-row--spread" style={{ marginBottom: 10 }}>
            <Badge tone={STATUS_TONE[order.status] ?? 'default'}>{t(`order.${order.status}`)}</Badge>
            <span className="ros-muted" style={{ fontSize: 12 }}>
              {formatDateTime(order.created_at, lang)}
            </span>
          </div>
          <DataTable
            rows={order.items}
            rowKey={(it) => it.id}
            emptyMessage={t('order.empty')}
            columns={[
              { key: 'name', header: t('products.name'), render: (it) => it.product_name },
              { key: 'qty', header: t('order.quantity'), render: (it) => it.quantity },
              {
                key: 'unit',
                header: t('products.price'),
                render: (it) => formatMoney(it.unit_price, order.currency, lang),
              },
              {
                key: 'total',
                header: t('order.total'),
                render: (it) => formatMoney(it.line_total, order.currency, lang),
              },
              { key: 'notes', header: t('order.notes'), render: (it) => it.notes ?? '—' },
            ]}
          />
          <div style={{ marginTop: 12, fontSize: 13 }}>
            {[
              [t('order.subtotal'), order.subtotal],
              [t('order.discountTotal'), order.discount_total],
              [t('order.tax'), order.tax_total],
              [t('order.total'), order.total],
              [t('order.paid'), order.paid_total],
              [t('order.due'), order.due_total],
            ].map(([label, value]) => (
              <div key={label} className="ros-row ros-row--spread">
                <span>{label}</span>
                <span className="ros-num">{formatMoney(String(value), order.currency, lang)}</span>
              </div>
            ))}
          </div>
        </div>
      )}
    </Dialog>
  );
}
