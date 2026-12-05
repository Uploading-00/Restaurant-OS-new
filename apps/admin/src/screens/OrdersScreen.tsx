/**
 * Admin orders list (orders.view): paginated recent orders with status
 * badges, totals and a read-only detail dialog. Order editing lives in POS.
 *
 * This screen owns the state and the fetches; `orders/` only renders.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { Order } from '@ros/types';
import { Card, ErrorState, Spinner, useToast } from '@ros/ui';
import { OrderDetailDialog } from './orders/OrderDetailDialog';
import { OrderFilters } from './orders/OrderFilters';
import { OrdersTable } from './orders/OrdersTable';

/** Page size of the list request, not a display concern. */
const PAGE_SIZE = 30;

export function OrdersScreen() {
  const { t } = useTranslation();
  const toast = useToast();
  const [orders, setOrders] = useState<Order[]>([]);
  const [status, setStatus] = useState('');
  const [source, setSource] = useState('');
  const [page, setPage] = useState(1);
  const [total, setTotal] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [selected, setSelected] = useState<Order | null>(null);
  const [detailBusy, setDetailBusy] = useState<string | null>(null);
  // Responses can land out of order: a filter change fires a new request while
  // the previous one is still in flight, and the stale answer used to overwrite
  // the freshly filtered list. Only the newest request may write state.
  const latestRequest = useRef(0);

  const load = useCallback(async () => {
    const request = ++latestRequest.current;
    setLoading(true);
    setError(null);
    try {
      const params = new URLSearchParams({ page: String(page), page_size: String(PAGE_SIZE) });
      if (status) params.set('status', status);
      if (source) params.set('source', source);
      const res = await api.get<{ items: Order[]; total: number }>(`/orders?${params}`);
      if (request !== latestRequest.current) return;
      setOrders(res.items);
      setTotal(res.total ?? res.items.length);
    } catch (e) {
      if (request !== latestRequest.current) return;
      setError(e instanceof ApiClientError ? e.message : t('errors.network'));
    } finally {
      if (request === latestRequest.current) setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [status, source, page]);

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

  // A filter change returns to the first page; the pager alone moves it.
  const changeFilter = (changed: { status?: string; source?: string }) => {
    if (changed.status !== undefined) setStatus(changed.status);
    if (changed.source !== undefined) setSource(changed.source);
    setPage(1);
  };

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 18 }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>
          {t('dash.orders')}
        </h1>
        <OrderFilters status={status} source={source} onChange={changeFilter} />
      </div>

      <Card>
        {error ? (
          <ErrorState message={error} onRetry={() => void load()} />
        ) : loading ? (
          <Spinner />
        ) : (
          <OrdersTable
            orders={orders}
            page={page}
            pages={Math.max(1, Math.ceil(total / PAGE_SIZE))}
            total={total}
            detailBusy={detailBusy}
            onOpen={(order) => void openOrder(order)}
            onPage={setPage}
          />
        )}
      </Card>

      <OrderDetailDialog order={selected} onClose={() => setSelected(null)} />
    </div>
  );
}
