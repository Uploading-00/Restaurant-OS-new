/**
 * Shifts (Phase 7, shifts.view / shifts.manage): open a drawer session, watch
 * its live totals, close it with a cash count and read the variance history.
 * Server totals only; closing a shift never touches payments or the X/Z
 * window (D-14/D-15).
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Clock, LockKeyhole, UnlockKeyhole } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { Paged, Shift } from '@ros/types';
import {
  Badge,
  Button,
  Card,
  DataTable,
  Dialog,
  EmptyState,
  ErrorState,
  Field,
  Input,
  Spinner,
  useToast,
} from '@ros/ui';

function amount(value: string | null | undefined): string {
  if (value === null || value === undefined) return '—';
  const n = Number.parseFloat(value);
  if (!Number.isFinite(n)) return value;
  return n.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

function Row({ label, value, strong }: { label: string; value: string; strong?: boolean }) {
  return (
    <div className="ros-row ros-row--spread" style={{ padding: '9px 0' }}>
      <span style={{ color: 'var(--ros-text-muted)' }}>{label}</span>
      <span className="ros-num" style={{ fontWeight: strong ? 800 : 600, fontSize: strong ? 18 : 14.5 }}>
        {value}
      </span>
    </div>
  );
}

export function ShiftsScreen() {
  const { t } = useTranslation();
  const toast = useToast();
  const [current, setCurrent] = useState<Shift | null>(null);
  const [history, setHistory] = useState<Shift[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [openingFloat, setOpeningFloat] = useState('0');
  const [closeOpen, setCloseOpen] = useState(false);
  const [countedCash, setCountedCash] = useState('');
  const [closingNotes, setClosingNotes] = useState('');
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setError(null);
    try {
      const [currentData, historyData] = await Promise.all([
        api.get<{ shift: Shift | null }>('/shifts/current'),
        api.get<Paged<Shift>>('/shifts?page_size=25'),
      ]);
      setCurrent(currentData.shift);
      setHistory(historyData.items);
    } catch (e) {
      setError(e instanceof ApiClientError ? e.message : t('errors.network'));
    } finally {
      setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const openShift = async () => {
    setBusy(true);
    try {
      await api.post('/shifts/open', { opening_float: openingFloat || '0' });
      toast(t('shifts.openedToast'), 'success');
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const closeShift = async () => {
    if (!current) return;
    setBusy(true);
    try {
      await api.post(`/shifts/${current.id}/close`, {
        counted_cash: countedCash || '0',
        notes: closingNotes || null,
      });
      toast(t('shifts.closedToast'), 'success');
      setCloseOpen(false);
      setCountedCash('');
      setClosingNotes('');
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  if (loading) return <Spinner />;
  if (error) return <ErrorState message={error} onRetry={() => void load()} />;

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14, flexWrap: 'wrap' }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>{t('shifts.title')}</h1>
        {current && (
          <Button variant="primary" onClick={() => setCloseOpen(true)}>
            <LockKeyhole size={15} style={{ marginInlineEnd: 6 }} />
            {t('shifts.close')}
          </Button>
        )}
      </div>
      <div className="ros-kpi__label" style={{ marginBottom: 12 }}>{t('shifts.note')}</div>

      {current ? (
        <Card
          title={t('shifts.current')}
          actions={
            <Badge tone="success">
              {t('shifts.number')}
              {current.shift_number}
            </Badge>
          }
        >
          <Row label={t('shifts.openedAt')} value={new Date(current.opened_at).toLocaleString()} />
          <Row label={t('shifts.openedBy')} value={current.opened_by_name} />
          <Row label={t('shifts.openingFloat')} value={amount(current.opening_float)} />
          {current.totals && (
            <>
              <div className="ros-kpi__label" style={{ marginTop: 10, marginBottom: 2 }}>
                {t('shifts.totals')}
              </div>
              <Row label={t('shifts.sales')} value={amount(current.totals.net_sales)} />
              <Row label={t('shifts.refunds')} value={amount(current.totals.refunds_total)} />
              <Row label={t('shifts.orders')} value={String(current.totals.orders_count)} />
              <Row label={t('shifts.expectedCash')} value={amount(current.totals.cash_expected)} strong />
            </>
          )}
        </Card>
      ) : (
        <Card title={t('shifts.none')}>
          <Field label={t('shifts.openingFloat')}>
            <Input
              type="number"
              min="0"
              step="0.01"
              value={openingFloat}
              onChange={(e) => setOpeningFloat(e.target.value)}
            />
          </Field>
          <div className="ros-row" style={{ justifyContent: 'flex-end', marginTop: 16 }}>
            <Button variant="primary" disabled={busy} onClick={() => void openShift()}>
              <UnlockKeyhole size={15} style={{ marginInlineEnd: 6 }} />
              {t('shifts.open')}
            </Button>
          </div>
        </Card>
      )}

      <Card title={t('shifts.history')} style={{ marginTop: 16 }}>
        {history.length === 0 ? (
          <EmptyState message={t('shifts.empty')} />
        ) : (
          <DataTable<Shift>
            rows={history}
            rowKey={(shift) => shift.id}
            columns={[
              {
                key: 'number',
                header: t('shifts.number'),
                render: (shift) => (
                  <span className="ros-num" style={{ fontWeight: 700 }}>
                    <Clock size={13} style={{ marginInlineEnd: 6, verticalAlign: 'middle' }} />
                    {shift.shift_number}
                  </span>
                ),
              },
              {
                key: 'opened',
                header: t('shifts.openedAt'),
                render: (shift) => <span className="ros-num">{new Date(shift.opened_at).toLocaleString()}</span>,
              },
              {
                key: 'closed',
                header: t('shifts.closedAt'),
                render: (shift) =>
                  shift.closed_at ? (
                    <span className="ros-num">{new Date(shift.closed_at).toLocaleString()}</span>
                  ) : (
                    <Badge tone="success">{t('shifts.openStatus')}</Badge>
                  ),
              },
              {
                key: 'collected',
                header: t('shifts.collected'),
                render: (shift) => (
                  <span className="ros-num">{amount(shift.collected_total ?? shift.totals?.net_sales)}</span>
                ),
              },
              {
                key: 'expected',
                header: t('shifts.expectedCash'),
                render: (shift) => <span className="ros-num">{amount(shift.expected_cash)}</span>,
              },
              {
                key: 'counted',
                header: t('shifts.countedCash'),
                render: (shift) => <span className="ros-num">{amount(shift.counted_cash)}</span>,
              },
              {
                key: 'variance',
                header: t('shifts.variance'),
                render: (shift) => {
                  const n = shift.variance === null ? 0 : Number.parseFloat(shift.variance);
                  return (
                    <span className="ros-num" style={{ color: n === 0 ? 'var(--ros-success)' : 'var(--ros-danger)' }}>
                      {amount(shift.variance)}
                    </span>
                  );
                },
              },
            ]}
          />
        )}
      </Card>

      <Dialog open={closeOpen} onClose={() => setCloseOpen(false)} title={t('shifts.close')}>
        {current?.totals && (
          <p style={{ color: 'var(--ros-text-muted)', marginTop: 0 }}>
            {t('shifts.expectedCash')}: <b className="ros-num">{amount(current.totals.cash_expected)}</b>
          </p>
        )}
        <Field label={t('shifts.countedCash')}>
          <Input
            type="number"
            min="0"
            step="0.01"
            value={countedCash}
            onChange={(e) => setCountedCash(e.target.value)}
            autoFocus
          />
        </Field>
        <Field label={t('shifts.closingNotes')}>
          <Input value={closingNotes} onChange={(e) => setClosingNotes(e.target.value)} />
        </Field>
        <div className="ros-row" style={{ justifyContent: 'flex-end', marginTop: 16 }}>
          <Button onClick={() => setCloseOpen(false)}>✕</Button>
          <Button variant="primary" disabled={busy} onClick={() => void closeShift()}>
            {t('shifts.close')}
          </Button>
        </div>
      </Dialog>
    </div>
  );
}
