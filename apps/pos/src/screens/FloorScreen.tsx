/**
 * Floor plan (POS): sections + tables with live status colors; open the
 * active order of an occupied table or start a new one (dine-in/takeaway).
 * Listens for tables.status.changed events via the global refresh signal.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { Order, TableSection, TableRow } from '@ros/types';
import { Badge, Button, Card, EmptyState, ErrorState, Spinner, useToast } from '@ros/ui';

interface Props {
  onOpenOrder: (order: Order) => void;
}

const STATUS_TONE: Record<string, 'success' | 'primary' | 'warning' | 'danger'> = {
  available: 'success',
  occupied: 'primary',
  reserved: 'warning',
  out_of_service: 'danger',
};

export function FloorScreen({ onOpenOrder }: Props) {
  const { t } = useTranslation();
  const toast = useToast();
  const [sections, setSections] = useState<TableSection[]>([]);
  const [tables, setTables] = useState<TableRow[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [takeawayBusy, setTakeawayBusy] = useState(false);
  const [openingTable, setOpeningTable] = useState<string | null>(null);
  const hasData = useRef(false);

  const load = useCallback(async () => {
    try {
      const [secs, tbls] = await Promise.all([
        api.get<{ items: TableSection[] }>('/table-sections'),
        api.get<{ items: TableRow[] }>('/tables'),
      ]);
      setSections(secs.items);
      setTables(tbls.items);
      hasData.current = true;
      setError(null);
    } catch (e) {
      // A failed background refresh must not replace the floor plan the
      // cashier is using; only a first load with no data shows the error page.
      const message = e instanceof ApiClientError ? e.message : t('errors.network');
      setError(message);
      if (hasData.current) toast(message, 'error');
    } finally {
      setLoading(false);
    }
  }, [t, toast]);

  useEffect(() => {
    void load();
    const onRefresh = () => void load();
    window.addEventListener('ros-refresh', onRefresh);
    return () => window.removeEventListener('ros-refresh', onRefresh);
  }, [load]);

  const openOrCreate = async (table: TableRow) => {
    if (openingTable) return;
    if (table.status === 'out_of_service') {
      toast(t('tables.out_of_service'), 'error');
      return;
    }
    if (
      table.status === 'reserved' &&
      !window.confirm(t('tables.openReserved', { name: table.name }))
    ) {
      return;
    }
    setOpeningTable(table.id);
    try {
      if (table.status === 'occupied' && table.current_order_id) {
        const order = await api.get<Order>(`/orders/${table.current_order_id}`);
        onOpenOrder(order);
        return;
      }
      const order = await api.post<Order>('/orders', {
        order_type: 'dine_in',
        table_id: table.id,
        // Capacity is an explicit default the cashier can adjust later; never
        // invent a guest count from it.
        guest_count: Math.max(1, table.seats),
      });
      onOpenOrder(order);
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
      // Conflicts mean someone else took the table: reload the floor.
      await load();
    } finally {
      setOpeningTable(null);
    }
  };

  const newTakeaway = async () => {
    setTakeawayBusy(true);
    try {
      const order = await api.post<Order>('/orders', { order_type: 'takeaway' });
      onOpenOrder(order);
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setTakeawayBusy(false);
    }
  };

  if (loading) return <Spinner />;
  if (error && tables.length === 0) {
    return <ErrorState message={error} onRetry={() => void load()} />;
  }

  return (
    <div style={{ padding: '20px 20px 64px' }}>
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14 }}>
        <h2 style={{ margin: 0 }}>{t('tables.title')}</h2>
        <Button variant="success" onClick={() => void newTakeaway()} disabled={takeawayBusy}>
          + {t('tables.newTakeaway')}
        </Button>
      </div>

      {sections
        .filter((s) => s.is_active || tables.some((tb) => tb.section_id === s.id))
        .map((section) => {
          const sectionTables = tables.filter((tb) => tb.section_id === section.id);
          return (
            <Card key={section.id} title={section.name} style={{ marginBottom: 16 }}>
              {sectionTables.length === 0 && <EmptyState message={t('app.none')} />}
              <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fill, minmax(150px, 1fr))' }}>
                {sectionTables.map((tb) => (
                  <button
                    key={tb.id}
                    className="ros-card"
                    style={{
                      cursor: 'pointer',
                      textAlign: 'start',
                      borderColor:
                        tb.status === 'occupied'
                          ? 'var(--ros-primary)'
                          : tb.status === 'out_of_service'
                            ? 'var(--ros-danger)'
                            : tb.status === 'reserved'
                              ? 'var(--ros-warning)'
                              : 'var(--ros-border)',
                    }}
                    onClick={() => void openOrCreate(tb)}
                    disabled={openingTable === tb.id}
                  >
                    <div className="ros-row ros-row--spread">
                      <strong style={{ fontSize: 16 }}>{tb.name}</strong>
                      <Badge tone={STATUS_TONE[tb.status] ?? 'default'}>{t(`tables.${tb.status}`)}</Badge>
                    </div>
                    <div style={{ color: 'var(--ros-text-muted)', fontSize: 12, marginTop: 6 }}>
                      {t('tables.seats', { count: tb.seats })}
                      {tb.status === 'occupied' && tb.current_order_id ? ' · #' + tb.current_order_id.slice(0, 4) : ''}
                    </div>
                  </button>
                ))}
              </div>
            </Card>
          );
        })}

      {/* Tables without a section */}
      {tables.some((tb) => !tb.section_id) && (
        <Card title={t('tables.noSection')}>
          <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fill, minmax(150px, 1fr))' }}>
            {tables
              .filter((tb) => !tb.section_id)
              .map((tb) => (
                <button key={tb.id} className="ros-card" style={{ cursor: 'pointer', textAlign: 'start' }} onClick={() => void openOrCreate(tb)}>
                  <div className="ros-row ros-row--spread">
                    <strong>{tb.name}</strong>
                    <Badge tone={STATUS_TONE[tb.status] ?? 'default'}>{t(`tables.${tb.status}`)}</Badge>
                  </div>
                </button>
              ))}
          </div>
        </Card>
      )}
    </div>
  );
}
