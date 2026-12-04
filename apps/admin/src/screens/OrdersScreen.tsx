/**
 * Admin orders list (orders.view): paginated recent orders with status
 * badges, totals and a read-only detail dialog. Order editing lives in POS.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import { formatDateTime, formatMoney } from '@ros/i18n';
import type { Order } from '@ros/types';
import { Badge, Button, Card, DataTable, Dialog, ErrorState, Select, Spinner, useToast } from '@ros/ui';

const STATUS_TONE: Record<string, 'success' | 'warning' | 'primary' | 'danger' | 'default'> = {
  completed: 'success',
  submitted: 'primary',
  draft: 'default',
  held: 'warning',
  cancelled: 'danger',
};

const PAGE_SIZE = 30;

export function OrdersScreen() {
  const { t, i18n } = useTranslation();
  const toast = useToast();
  const lang = i18n.language;
  const [orders, setOrders] = useState<Order[]>([]);
  const [status, setStatus] = useState('');
  const [source, setSource] = useState('');
  const [page, setPage] = useState(1);
  const [total, setTotal] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [selected, setSelected] = useState<Order | null>(null);
  const [detailBusy, setDetailBusy] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const params = new URLSearchParams({ page: String(page), page_size: String(PAGE_SIZE) });
      if (status) params.set('status', status);
      if (source) params.set('source', source);
      const res = await api.get<{ items: Order[]; total: number }>(`/orders?${params}`);
      setOrders(res.items);
      setTotal(res.total ?? res.items.length);
    } catch (e) {
      setError(e instanceof ApiClientError ? e.message : t('errors.network'));
    } finally {
      setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [status, source, page, lang]);

  useEffect(() => {
    void load();
  }, [load]);

  const openOrder = async (order: Order) => {
    setDetailBusy(order.id);
    try {
      setSelected(await api.get<Order>(`/orders/${order.id}`));
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setDetailBusy(null);
    }
  };

  const pages = Math.max(1, Math.ceil(total / PAGE_SIZE));

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 18 }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>{t('dash.orders')}</h1>
        <Select
          value={status}
          onChange={(e) => {
            setStatus(e.target.value);
            setPage(1);
          }}
          style={{ width: 180 }}
        >
          <option value="">{t('app.all')}</option>
          {(['draft', 'held', 'submitted', 'completed', 'cancelled'] as const).map((s) => (
            <option key={s} value={s}>{t(`order.${s}`)}</option>
          ))}
        </Select>
        <Select
          value={source}
          onChange={(e) => {
            setSource(e.target.value);
            setPage(1);
          }}
          aria-label={t('order.channel')}
          style={{ width: 160 }}
        >
          <option value="">{t('app.all')} — {t('order.channel')}</option>
          {(['pos', 'qr', 'kiosk', 'waiter', 'delivery'] as const).map((src) => (
            <option key={src} value={src}>{t(`order.src_${src}`)}</option>
          ))}
        </Select>
      </div>

      <Card>
        {error ? (
          <ErrorState message={error} onRetry={() => void load()} />
        ) : loading ? (
          <Spinner />
        ) : (
          <>
            <DataTable
              rows={orders}
              rowKey={(o) => o.id}
              emptyMessage={t('order.empty')}
              columns={[
                { key: 'num', header: '#', render: (o) => <strong className="ros-num">{o.order_number}</strong> },
                {
                  key: 'status',
                  header: t('app.status'),
                  render: (o) => <Badge tone={STATUS_TONE[o.status] ?? 'default'}>{t(`order.${o.status}`)}</Badge>,
                },
                { key: 'type', header: t('order.type'), render: (o) => <span className="ros-muted">{t(`tables.${o.order_type === 'dine_in' ? 'dineIn' : 'takeaway'}`)}</span> },
                { key: 'channel', header: t('order.channel'), render: (o) => <span className="ros-muted">{t(`order.src_${o.order_source}`)}</span> },
                { key: 'created', header: t('dash.issued'), render: (o) => <span className="ros-muted">{formatDateTime(o.created_at, lang)}</span> },
                { key: 'total', header: t('dash.total'), render: (o) => <span className="ros-num">{formatMoney(o.total, o.currency, lang)}</span> },
                {
                  key: 'open',
                  header: '',
                  render: (o) => (
                    <Button
                      className="ros-btn--sm"
                      disabled={detailBusy === o.id}
                      aria-label={`${t('order.title', { number: o.order_number })}`}
                      onClick={() => void openOrder(o)}
                    >
                      →
                    </Button>
                  ),
                },
              ]}
            />
            <div className="ros-row ros-row--spread" style={{ marginTop: 12 }}>
              <Button className="ros-btn--sm" disabled={page <= 1} onClick={() => setPage((p) => p - 1)}>
                ←
              </Button>
              <span style={{ color: 'var(--ros-text-muted)', fontSize: 13 }}>
                {page} / {pages} · {total}
              </span>
              <Button className="ros-btn--sm" disabled={page >= pages} onClick={() => setPage((p) => p + 1)}>
                →
              </Button>
            </div>
          </>
        )}
      </Card>

      <Dialog open={Boolean(selected)} onClose={() => setSelected(null)} title={`${t('order.title', { number: selected?.order_number ?? '' })}`} wide>
        {selected && (
          <div>
            <div className="ros-row ros-row--spread" style={{ marginBottom: 10 }}>
              <Badge tone={STATUS_TONE[selected.status] ?? 'default'}>{t(`order.${selected.status}`)}</Badge>
              <span className="ros-muted" style={{ fontSize: 12 }}>
                {formatDateTime(selected.created_at, lang)}
              </span>
            </div>
            <DataTable
              rows={selected.items}
              rowKey={(it) => it.id}
              emptyMessage={t('order.empty')}
              columns={[
                { key: 'name', header: t('products.name'), render: (it) => it.product_name },
                { key: 'qty', header: t('order.quantity'), render: (it) => it.quantity },
                { key: 'unit', header: t('products.price'), render: (it) => formatMoney(it.unit_price, selected.currency, lang) },
                { key: 'total', header: t('order.total'), render: (it) => formatMoney(it.line_total, selected.currency, lang) },
                { key: 'notes', header: t('order.notes'), render: (it) => it.notes ?? '—' },
              ]}
            />
            <div style={{ marginTop: 12, fontSize: 13 }}>
              {[
                [t('order.subtotal'), selected.subtotal],
                [t('order.discountTotal'), selected.discount_total],
                [t('order.tax'), selected.tax_total],
                [t('order.total'), selected.total],
                [t('order.paid'), selected.paid_total],
                [t('order.due'), selected.due_total],
              ].map(([label, value]) => (
                <div key={label} className="ros-row ros-row--spread">
                  <span>{label}</span>
                  <span className="ros-num">{formatMoney(String(value), selected.currency, lang)}</span>
                </div>
              ))}
            </div>
          </div>
        )}
      </Dialog>
    </div>
  );
}
