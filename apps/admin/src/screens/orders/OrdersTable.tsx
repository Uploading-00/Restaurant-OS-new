/** The orders table and its pager. */
import { useTranslation } from 'react-i18next';
import { formatDateTime, formatMoney } from '@ros/i18n';
import type { Order } from '@ros/types';
import { Badge, Button, DataTable } from '@ros/ui';
import { STATUS_TONE } from './format';

export function OrdersTable({
  orders,
  page,
  pages,
  total,
  detailBusy,
  onOpen,
  onPage,
}: {
  orders: Order[];
  page: number;
  pages: number;
  total: number;
  detailBusy: string | null;
  onOpen: (order: Order) => void;
  onPage: (page: number) => void;
}) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language;

  return (
    <>
      <DataTable
        rows={orders}
        rowKey={(o) => o.id}
        emptyMessage={t('order.empty')}
        columns={[
          {
            key: 'num',
            header: '#',
            render: (o) => <strong className="ros-num">{o.order_number}</strong>,
          },
          {
            key: 'status',
            header: t('app.status'),
            render: (o) => (
              <Badge tone={STATUS_TONE[o.status] ?? 'default'}>{t(`order.${o.status}`)}</Badge>
            ),
          },
          {
            key: 'type',
            header: t('order.type'),
            render: (o) => (
              <span className="ros-muted">
                {t(`tables.${o.order_type === 'dine_in' ? 'dineIn' : 'takeaway'}`)}
              </span>
            ),
          },
          {
            key: 'channel',
            header: t('order.channel'),
            render: (o) => <span className="ros-muted">{t(`order.src_${o.order_source}`)}</span>,
          },
          {
            key: 'created',
            header: t('dash.issued'),
            render: (o) => <span className="ros-muted">{formatDateTime(o.created_at, lang)}</span>,
          },
          {
            key: 'total',
            header: t('dash.total'),
            render: (o) => <span className="ros-num">{formatMoney(o.total, o.currency, lang)}</span>,
          },
          {
            key: 'open',
            header: '',
            render: (o) => (
              <Button
                className="ros-btn--sm"
                disabled={detailBusy === o.id}
                aria-label={t('order.title', { number: o.order_number })}
                onClick={() => onOpen(o)}
              >
                →
              </Button>
            ),
          },
        ]}
      />
      <div className="ros-row ros-row--spread" style={{ marginTop: 12 }}>
        <Button className="ros-btn--sm" disabled={page <= 1} onClick={() => onPage(page - 1)}>
          ←
        </Button>
        <span style={{ color: 'var(--ros-text-muted)', fontSize: 13 }}>
          {page} / {pages} · {total}
        </span>
        <Button
          className="ros-btn--sm"
          disabled={page >= pages}
          onClick={() => onPage(page + 1)}
        >
          →
        </Button>
      </div>
    </>
  );
}
