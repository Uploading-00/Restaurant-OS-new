/**
 * Order history (POS): recent orders with status filter; completed orders
 * open read-only in the editor. Permission-gated server-side (orders.view).
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { Order, OrderListItem, OrderStatus } from '@ros/types';
import { Badge, Button, Card, DataTable, ErrorState, Spinner, useToast } from '@ros/ui';
import { formatDateTime, formatMoney } from '@ros/i18n';

const STATUS_TONE: Record<OrderStatus, 'default' | 'warning' | 'primary' | 'success' | 'danger'> = {
  draft: 'default',
  held: 'warning',
  submitted: 'primary',
  completed: 'success',
  cancelled: 'danger',
};

export function HistoryScreen({ onOpenOrder }: { onOpenOrder: (order: Order) => void }) {
  const { t, i18n } = useTranslation();
  const toast = useToast();
  const [orders, setOrders] = useState<OrderListItem[]>([]);
  const [status, setStatus] = useState<OrderStatus | ''>('');
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [page, setPage] = useState(1);
  const [total, setTotal] = useState(0);
  const pageSize = 50;

  const load = useCallback(
    async (filter: OrderStatus | '', pageNumber: number) => {
      setLoading(true);
      try {
        const params = new URLSearchParams({ page: String(pageNumber), page_size: String(pageSize) });
        if (filter) params.set('status', filter);
        const data = await api.get<{ items: OrderListItem[]; total: number }>(`/orders?${params}`);
        setOrders(data.items);
        setTotal(data.total ?? data.items.length);
        setError(null);
      } catch (e) {
        setError(e instanceof ApiClientError ? e.message : t('errors.network'));
      } finally {
        setLoading(false);
      }
    },
    [t],
  );

  useEffect(() => {
    void load(status, page);
  }, [status, page, load]);

  // Keep the list current while it stays open (a payment may land elsewhere).
  useEffect(() => {
    const onRefresh = () => void load(status, page);
    window.addEventListener('ros-refresh', onRefresh);
    return () => window.removeEventListener('ros-refresh', onRefresh);
  }, [load, status, page]);

  // Each row uses its own currency; the history never assumes the riyal.
  const money = (v: string, currency: string) => formatMoney(v, currency, i18n.language);
  const pages = Math.max(1, Math.ceil(total / pageSize));

  return (
    <div style={{ padding: '20px 20px 64px' }}>
      <h2 style={{ marginTop: 0 }}>{t('nav.history')}</h2>
      <div className="ros-row" style={{ flexWrap: 'wrap', marginBottom: 12 }}>
        {(['', 'draft', 'held', 'submitted', 'completed', 'cancelled'] as const).map((s) => (
          <button
            key={s || 'all'}
            className={`ros-btn ros-btn--sm ${status === s ? 'ros-btn--primary' : ''}`}
            onClick={() => {
              setStatus(s);
              setPage(1);
            }}
          >
            {s === '' ? t('app.all') : t(`order.${s}`)}
          </button>
        ))}
      </div>

      <Card>
        {loading ? (
          <Spinner />
        ) : error ? (
          <ErrorState message={error} onRetry={() => void load(status, page)} />
        ) : (
          <DataTable
            rows={orders}
            rowKey={(o) => o.id}
            emptyMessage={t('order.empty')}
            columns={[
              { key: 'num', header: '#', render: (o) => o.order_number },
              {
                key: 'type',
                header: t('tables.title'),
                render: (o) => (o.order_type === 'dine_in' ? '🪑' : '🥡'),
              },
              {
                key: 'status',
                header: t('app.status'),
                render: (o) => <Badge tone={STATUS_TONE[o.status]}>{t(`order.${o.status}`)}</Badge>,
              },
              { key: 'total', header: t('order.total'), render: (o) => money(o.total, o.currency) },
              { key: 'paid', header: t('order.paid'), render: (o) => money(o.paid_total, o.currency) },
              { key: 'due', header: t('order.due'), render: (o) => money(o.due_total, o.currency) },
              { key: 'date', header: t('audit.time'), render: (o) => formatDateTime(o.created_at, i18n.language) },
              {
                key: 'open',
                header: '',
                render: (o) => (
                  <button
                    className="ros-btn ros-btn--sm"
                    aria-label={`${t('order.title', { number: o.order_number })}`}
                    onClick={async () => {
                      try {
                        // Completed/cancelled orders open read-only so a
                        // receipt can always be reviewed or reprinted.
                        const order = await api.get<Order>(`/orders/${o.id}`);
                        onOpenOrder(order);
                      } catch (e) {
                        toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
                      }
                    }}
                  >
                    →
                  </button>
                ),
              },
            ]}
          />
        )}

        {!loading && !error && pages > 1 && (
          <div className="ros-row" style={{ justifyContent: 'center', gap: 10, marginTop: 12 }}>
            <Button className="ros-btn--sm" disabled={page <= 1} onClick={() => setPage((p) => p - 1)}>
              {'<'}
            </Button>
            <span className="ros-num" style={{ fontSize: 12 }}>
              {page} / {pages}
            </span>
            <Button className="ros-btn--sm" disabled={page >= pages} onClick={() => setPage((p) => p + 1)}>
              {'>'}
            </Button>
          </div>
        )}
      </Card>
    </div>
  );
}
