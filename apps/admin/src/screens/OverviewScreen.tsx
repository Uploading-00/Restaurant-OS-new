/**
 * Overview dashboard (Showake identity): KPI row, revenue performance bar
 * chart and order-completion gauge. Every number is server-computed from
 * /reports/overview — the UI only formats (financial integrity: no
 * client-side accounting).
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Banknote, Package, ShoppingBag, Users } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import { formatMoney, formatNumber } from '@ros/i18n';
import type { ReportsOverview } from '@ros/types';
import { BarChart, Card, EmptyState, ErrorState, GaugeArc, KpiCard, Spinner } from '@ros/ui';

function monthLabel(ym: string, lang: string): string {
  try {
    return new Date(`${ym}-01T00:00:00Z`).toLocaleDateString(lang === 'ar' ? 'ar-SA-u-ca-gregory' : lang, { month: 'long' });
  } catch {
    return ym;
  }
}

export function OverviewScreen() {
  const { t, i18n } = useTranslation();
  const lang = i18n.language;
  const [data, setData] = useState<ReportsOverview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setData(await api.get<ReportsOverview>('/reports/overview'));
    } catch (e) {
      setError(e instanceof ApiClientError ? e.message : t('errors.network'));
    } finally {
      setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lang]);

  useEffect(() => {
    void load();
  }, [load]);

  if (loading && !data) return <Spinner />;
  if (error) return <ErrorState message={error} onRetry={() => void load()} />;
  if (!data) return <EmptyState message={t('dash.noData')} />;

  const { kpis, monthly, completion } = data;
  const chart = monthly.map((m) => ({ label: monthLabel(m.month, lang), value: parseFloat(m.revenue) || 0 }));
  const hasAnyData = chart.some((c) => c.value > 0) || completion.total > 0;

  return (
    <div className="ros-anim-in">
      <div style={{ display: 'flex', alignItems: 'baseline', gap: 12, marginBottom: 18 }}>
        <h1 className="ros-page-title">{t('dash.overview')}</h1>
        <span className="ros-kpi__label">{t('dash.vsLastMonth')}</span>
      </div>

      {/* KPI row — 4 equal cards */}
      <div className="ros-kpi-grid">
        <KpiCard
          delay={0}
          label={t('dash.totalRevenue')}
          value={formatMoney(kpis.revenue_month, data.currency, lang)}
          sub={t('dash.thisMonth')}
          trend={kpis.revenue_trend_pct ?? undefined}
          trendDir={kpis.revenue_trend_pct == null ? 'flat' : kpis.revenue_trend_pct >= 0 ? 'up' : 'down'}
          icon={<Banknote size={20} />}
        />
        <KpiCard
          delay={0.05}
          label={t('dash.totalOrders')}
          value={formatNumber(kpis.orders_month, lang)}
          sub={t('dash.thisMonth')}
          trend={kpis.orders_trend_pct ?? undefined}
          trendDir={kpis.orders_trend_pct == null ? 'flat' : kpis.orders_trend_pct >= 0 ? 'up' : 'down'}
          icon={<ShoppingBag size={20} />}
        />
        <KpiCard delay={0.1} label={t('dash.totalProducts')} value={formatNumber(kpis.products, lang)} icon={<Package size={20} />} />
        <KpiCard delay={0.15} label={t('dash.teamMembers')} value={formatNumber(kpis.team, lang)} icon={<Users size={20} />} />
      </div>

      {!hasAnyData && <EmptyState message={t('dash.noData')} />}

      {/* Middle: wide performance chart + completion gauge */}
      <div className="ros-mid-grid">
        <Card
          title={t('dash.performance')}
          actions={<span className="ros-kpi__label">{t('dash.partialNote')}</span>}
        >
          <BarChart data={chart} height={230} dimLast={1} format={(v) => formatMoney(v, data.currency, lang)} />
        </Card>

        <Card title={t('dash.conversion')}>
          <div style={{ display: 'flex', justifyContent: 'center' }}>
            <GaugeArc
              percent={completion.percent ?? 0}
              label={t('dash.thisMonth')}
              stats={[
                { label: t('dash.completed'), value: formatNumber(completion.completed, lang) },
                { label: t('dash.attempted'), value: formatNumber(completion.total, lang) },
              ]}
            />
          </div>
        </Card>
      </div>

      {/* Bottom: category sales + top items */}
      <div className="ros-bottom-grid">
        <Card title={t('dash.salesByCategory')}>
          {data.by_category.length === 0 ? (
            <EmptyState message="—" />
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              {data.by_category.map((c) => {
                const max = Math.max(...data.by_category.map((x) => parseFloat(x.revenue) || 0), 1);
                const pct = ((parseFloat(c.revenue) || 0) / max) * 100;
                return (
                  <div key={c.name}>
                    <div className="ros-row ros-row--spread" style={{ marginBottom: 5 }}>
                      <span style={{ fontWeight: 600, fontSize: 13 }}>{c.name}</span>
                      <span className="ros-num ros-muted">{formatMoney(c.revenue, data.currency, lang)}</span>
                    </div>
                    <div style={{ height: 7, borderRadius: 99, background: 'var(--ros-border)', overflow: 'hidden' }}>
                      <div style={{ width: `${pct}%`, height: '100%', borderRadius: 99, background: 'linear-gradient(90deg, var(--ros-accent), #fbbf24)', transition: 'width .6s cubic-bezier(0.22,1,0.36,1)' }} />
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </Card>

        <Card title={t('dash.topItems')}>
          {data.top_items.length === 0 ? (
            <EmptyState message="—" />
          ) : (
            <table className="ros-table">
              <thead>
                <tr>
                  <th>{t('dash.item')}</th>
                  <th>{t('dash.qty')}</th>
                  <th>{t('dash.revenue')}</th>
                </tr>
              </thead>
              <tbody>
                {data.top_items.map((it) => (
                  <tr key={it.name}>
                    <td style={{ fontWeight: 600 }}>{it.name}</td>
                    <td className="ros-num">{formatNumber(it.quantity, lang)}</td>
                    <td className="ros-num">{formatMoney(it.revenue, data.currency, lang)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </Card>
      </div>
    </div>
  );
}
