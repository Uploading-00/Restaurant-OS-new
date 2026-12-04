/**
 * Financial reports (Phase 6, reports.view / reports.manage): live X
 * window, Z generation with confirmation, and the Z history. All totals
 * are server-computed; the UI formats only (financial integrity).
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { BadgeCheck, Printer, ScrollText } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import type { FinWindowReport, ZReport } from '@ros/types';
import { Button, Card, ConfirmDialog, EmptyState, ErrorState, Spinner, useToast } from '@ros/ui';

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

export function FinReportsScreen() {
  const { t, i18n } = useTranslation();
  const toast = useToast();
  const [x, setX] = useState<FinWindowReport | null>(null);
  const [history, setHistory] = useState<ZReport[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setError(null);
    try {
      const [xData, zData] = await Promise.all([
        api.get<FinWindowReport>('/reports/x'),
        api.get<{ items: ZReport[] }>('/reports/z?page_size=50'),
      ]);
      setX(xData);
      setHistory(zData.items);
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

  const closeDay = async () => {
    setBusy(true);
    try {
      const z = await api.post<FinWindowReport>('/reports/z', { print: true });
      toast(`${t('finrep.zReport')} #${z.z_number} ✓`, 'success');
      setConfirmOpen(false);
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  const fmt = (v: string) =>
    `${parseFloat(v).toLocaleString(i18n.language, { minimumFractionDigits: 2, maximumFractionDigits: 2 })} ${x?.currency ?? ''}`;

  if (loading) return <Spinner />;
  if (error) return <ErrorState message={error} onRetry={() => void load()} />;

  const methodEntries = Object.entries(x?.payments_by_method ?? {});

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14, flexWrap: 'wrap' }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>{t('finrep.title')}</h1>
        <Button variant="primary" disabled={busy} onClick={() => setConfirmOpen(true)}>
          <BadgeCheck size={15} style={{ marginInlineEnd: 6 }} />
          {t('finrep.generateZ')}
        </Button>
      </div>

      <div className="ros-kpi__label" style={{ marginBottom: 12 }}>{t('finrep.zNote')}</div>

      {/* X report — live window */}
      <Card title={t('finrep.xReport')} actions={<span className="ros-kpi__label">{t('finrep.xNote')}</span>}>
        {x && (
          <>
            <Row label={t('finrep.windowSince')} value={new Date(x.window_started_at).toLocaleString()} />
            <Row label={t('finrep.gross')} value={fmt(x.gross_sales)} />
            <Row label={t('finrep.discounts')} value={fmt(x.discount_total)} />
            <Row label={t('finrep.tax')} value={fmt(x.tax_total)} />
            <Row label={t('finrep.net')} value={fmt(x.net_sales)} strong />
            <Row label={t('finrep.refunds')} value={fmt(x.refunds_total)} />
            <Row label={t('finrep.cashExpected')} value={fmt(x.cash_expected)} strong />
            <Row label={t('finrep.ordersCount')} value={String(x.orders_count)} />
            <Row label={t('finrep.invoicesCount')} value={String(x.invoices_count)} />
            {methodEntries.length > 0 && (
              <>
                <div className="ros-kpi__label" style={{ marginTop: 10, marginBottom: 4 }}>
                  {t('finrep.byMethod')}
                </div>
                {methodEntries.map(([m, v]) => (
                  <Row key={m} label={m} value={fmt(v)} />
                ))}
              </>
            )}
          </>
        )}
      </Card>

      {/* Z history */}
      <Card title={t('finrep.history')}>
        {history.length === 0 ? (
          <EmptyState message={t('finrep.empty')} />
        ) : (
          <div style={{ overflowX: 'auto' }}>
            <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 13.5 }}>
              <thead>
                <tr style={{ color: 'var(--ros-text-muted)' }}>
                  <th style={{ padding: '8px 10px', textAlign: 'start' }}>{t('finrep.zNumber')}</th>
                  <th style={{ padding: '8px 10px', textAlign: 'start' }}>{t('finrep.businessDate')}</th>
                  <th style={{ padding: '8px 10px', textAlign: 'start' }}>{t('finrep.net')}</th>
                  <th style={{ padding: '8px 10px', textAlign: 'start' }}>{t('finrep.refunds')}</th>
                  <th style={{ padding: '8px 10px', textAlign: 'start' }}>{t('finrep.cashExpected')}</th>
                  <th style={{ padding: '8px 10px', textAlign: 'start' }}>{t('finrep.invoicesCount')}</th>
                  <th style={{ padding: '8px 10px', textAlign: 'start' }}>{t('finrep.windowClosed')}</th>
                </tr>
              </thead>
              <tbody>
                {history.map((z) => (
                  <tr key={z.id} style={{ borderTop: '1px solid var(--ros-border)' }}>
                    <td className="ros-num" style={{ padding: '10px', fontWeight: 700 }}>
                      <ScrollText size={13} style={{ marginInlineEnd: 6, verticalAlign: 'middle' }} />
                      Z-{String(z.z_number).padStart(4, '0')}
                    </td>
                    <td className="ros-num" style={{ padding: '10px' }}>{z.business_date}</td>
                    <td className="ros-num" style={{ padding: '10px' }}>{fmt(z.net_sales)}</td>
                    <td className="ros-num" style={{ padding: '10px' }}>{fmt(z.refunds_total)}</td>
                    <td className="ros-num" style={{ padding: '10px' }}>{fmt(z.cash_expected)}</td>
                    <td className="ros-num" style={{ padding: '10px' }}>{z.invoices_count}</td>
                    <td className="ros-num" style={{ padding: '10px', color: 'var(--ros-text-muted)' }}>
                      {new Date(z.window_closed_at).toLocaleString()}
                      <Printer size={12} style={{ marginInlineStart: 6, opacity: 0.6 }} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>

      <ConfirmDialog
        cancelLabel={t('app.cancel')}
        open={confirmOpen}
        title={t('finrep.generateZ')}
        message={t('finrep.confirmZ')}
        confirmLabel={t('finrep.generateZ')}
        onConfirm={() => void closeDay()}
        onCancel={() => setConfirmOpen(false)}
      />
    </div>
  );
}
