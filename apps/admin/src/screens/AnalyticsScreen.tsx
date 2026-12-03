/**
 * Analytics view: deeper look at the same server-computed report —
 * revenue trend, completion gauge, category mix and recent invoices.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import { formatDateTime, formatMoney, formatNumber } from '@ros/i18n';
import type { InvoiceSummary, ReportsOverview } from '@ros/types';
import { Badge, BarChart, Card, DataTable, EmptyState, ErrorState, GaugeArc, Spinner } from '@ros/ui';

function monthLabel(ym: string, lang: string): string {
  try {
    return new Date(`${ym}-01T00:00:00Z`).toLocaleDateString(lang === 'ar' ? 'ar-SA-u-ca-gregory' : lang, { month: 'long' });
  } catch {
    return ym;
  }
}

export function AnalyticsScreen() {
  const { t, i18n } = useTranslation();
  const lang = i18n.language;
  const [data, setData] = useState<ReportsOverview | null>(null);
  const [invoices, setInvoices] = useState<InvoiceSummary[]>([]);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setError(null);
    try {
      const [report, inv] = await Promise.all([
        api.get<ReportsOverview>('/reports/overview'),
        api.get<{ items: InvoiceSummary[] }>('/invoices?page_size=8'),
      ]);
      setData(report);
      setInvoices(inv.items);
    } catch (e) {
      setError(e instanceof ApiClientError ? e.message : t('errors.network'));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lang]);

  useEffect(() => {
    void load();
  }, [load]);

  if (error) return <ErrorState message={error} onRetry={() => void load()} />;
  if (!data) return <Spinner />;

  const chart = data.monthly.map((m) => ({ label: monthLabel(m.month, lang), value: parseFloat(m.revenue) || 0 }));

  return (
    <div className="ros-anim-in">
      <h1 className="ros-page-title" style={{ marginBottom: 18 }}>{t('dash.analytics')}</h1>

      <div className="ros-mid-grid">
        <Card title={t('dash.performance')}>
          <BarChart data={chart} height={260} dimLast={1} format={(v) => formatMoney(v, data.currency, lang)} />
        </Card>
        <Card title={t('dash.conversion')}>
          <div style={{ display: 'flex', justifyContent: 'center' }}>
            <GaugeArc
              percent={data.completion.percent ?? 0}
              label={t('dash.thisMonth')}
              stats={[
                { label: t('dash.completed'), value: formatNumber(data.completion.completed, lang) },
                { label: t('dash.attempted'), value: formatNumber(data.completion.total, lang) },
              ]}
            />
          </div>
        </Card>
      </div>

      <div className="ros-bottom-grid">
        <Card title={t('dash.salesByCategory')}>
          {data.by_category.length === 0 ? (
            <EmptyState message="—" />
          ) : (
            <DataTable
              rows={data.by_category}
              rowKey={(c) => c.name}
              columns={[
                { key: 'name', header: t('dash.category'), render: (c) => <strong>{c.name}</strong> },
                { key: 'rev', header: t('dash.revenue'), render: (c) => <span className="ros-num">{formatMoney(c.revenue, data.currency, lang)}</span> },
              ]}
            />
          )}
        </Card>

        <Card title={t('dash.topItems')}>
          {data.top_items.length === 0 ? (
            <EmptyState message="—" />
          ) : (
            <DataTable
              rows={data.top_items}
              rowKey={(i) => i.name}
              columns={[
                { key: 'name', header: t('dash.item'), render: (i) => <strong>{i.name}</strong> },
                { key: 'qty', header: t('dash.qty'), render: (i) => <span className="ros-num">{formatNumber(i.quantity, lang)}</span> },
                { key: 'rev', header: t('dash.revenue'), render: (i) => <span className="ros-num">{formatMoney(i.revenue, data.currency, lang)}</span> },
              ]}
            />
          )}
        </Card>
      </div>

      <Card title={t('dash.recentInvoices')} style={{ marginTop: 16 }}>
        {invoices.length === 0 ? (
          <EmptyState message="—" />
        ) : (
          <DataTable
            rows={invoices}
            rowKey={(i) => i.id}
            columns={[
              { key: 'num', header: t('dash.invoice'), render: (i) => <strong className="ros-num">{i.invoice_number}</strong> },
              { key: 'date', header: t('dash.issued'), render: (i) => <span className="ros-muted">{formatDateTime(i.issue_date, lang)}</span> },
              {
                key: 'status',
                header: t('dash.status'),
                render: (i) =>
                  i.status === 'issued' ? <Badge tone="success">{i.status}</Badge> : <Badge tone="danger">{i.status}</Badge>,
              },
              { key: 'total', header: t('dash.total'), render: (i) => <span className="ros-num">{formatMoney(i.total, i.currency, lang)}</span> },
            ]}
          />
        )}
      </Card>
    </div>
  );
}
