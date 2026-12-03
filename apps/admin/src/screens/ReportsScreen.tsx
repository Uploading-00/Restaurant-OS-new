/**
 * Reports center (Phase 8, reports.view / reports.export): sales, products,
 * hourly, inventory, purchases and financial reports over a local-date range.
 * Every figure is server-computed; exports are server-generated files
 * (CSV with UTF-8 BOM, and real XLSX).
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Download, FileSpreadsheet, RefreshCw } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import { formatMoney } from '@ros/i18n';
import type { ReportKey, ReportPayload } from '@ros/types';
import {
  Badge,
  Button,
  Card,
  EmptyState,
  ErrorState,
  Input,
  Spinner,
  useToast,
} from '@ros/ui';

const REPORTS: ReportKey[] = ['sales', 'products', 'hours', 'inventory', 'purchases', 'financial'];

/** Local calendar date as YYYY-MM-DD (never shifted by the UTC offset). */
function localIso(date: Date): string {
  const shifted = new Date(date.getTime() - date.getTimezoneOffset() * 60_000);
  return shifted.toISOString().slice(0, 10);
}

export function ReportsScreen() {
  const { t, i18n } = useTranslation();
  const toast = useToast();
  const today = new Date();
  const [report, setReport] = useState<ReportKey>('sales');
  const [from, setFrom] = useState(localIso(new Date(today.getFullYear(), today.getMonth(), 1)));
  const [to, setTo] = useState(localIso(today));
  const [data, setData] = useState<ReportPayload | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [exporting, setExporting] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const path =
        report === 'inventory'
          ? '/reports/inventory'
          : `/reports/${report}?from=${from}&to=${to}`;
      setData(await api.get<ReportPayload>(path));
    } catch (e) {
      setError(e instanceof ApiClientError ? e.message : t('errors.network'));
    } finally {
      setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [report, from, to]);

  useEffect(() => {
    void load();
  }, [load]);

  const download = async (format: 'csv' | 'xlsx') => {
    setExporting(format);
    try {
      const query = `report=${report}&format=${format}&from=${from}&to=${to}`;
      await api.download(`/reports/export?${query}`, `ros-${report}-${from}-${to}.${format}`);
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setExporting(null);
    }
  };

  /** Same locale-aware currency formatting as the rest of the app (spec 15.2). */
  const money = (value: string) => {
    const n = Number.parseFloat(value);
    if (!Number.isFinite(n)) return value;
    return formatMoney(n, data?.currency ?? 'SAR', i18n.language);
  };

  return (
    <div className="ros-anim-in">
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14, flexWrap: 'wrap' }}>
        <h1 className="ros-page-title" style={{ margin: 0 }}>{t('reportsCenter.title')}</h1>
        <div className="ros-row" style={{ gap: 8 }}>
          <Button disabled={!!exporting} onClick={() => void download('csv')}>
            <Download size={15} style={{ marginInlineEnd: 6 }} />
            {t('reportsCenter.exportCsv')}
          </Button>
          <Button disabled={!!exporting} onClick={() => void download('xlsx')}>
            <FileSpreadsheet size={15} style={{ marginInlineEnd: 6 }} />
            {t('reportsCenter.exportXlsx')}
          </Button>
        </div>
      </div>
      <div className="ros-kpi__label" style={{ marginBottom: 12 }}>{t('reportsCenter.note')}</div>

      <Card>
        <div className="ros-row" style={{ gap: 6, flexWrap: 'wrap', marginBottom: 14 }}>
          {REPORTS.map((key) => (
            <Button
              key={key}
              variant={report === key ? 'primary' : 'default'}
              size="sm"
              onClick={() => setReport(key)}
            >
              {t(`reportsCenter.${key}`)}
            </Button>
          ))}
        </div>

        {report !== 'inventory' && (
          <div className="ros-row" style={{ gap: 10, flexWrap: 'wrap', alignItems: 'flex-end' }}>
            <label className="ros-field" style={{ maxWidth: 170 }}>
              <span className="ros-label">{t('reportsCenter.from')}</span>
              <Input type="date" value={from} onChange={(e) => setFrom(e.target.value)} />
            </label>
            <label className="ros-field" style={{ maxWidth: 170 }}>
              <span className="ros-label">{t('reportsCenter.to')}</span>
              <Input type="date" value={to} onChange={(e) => setTo(e.target.value)} />
            </label>
            <Button onClick={() => void load()} disabled={loading}>
              <RefreshCw size={14} style={{ marginInlineEnd: 6 }} />
              {t('reportsCenter.refresh')}
            </Button>
          </div>
        )}
      </Card>

      <div style={{ marginTop: 16 }}>
        {loading && <Spinner />}
        {!loading && error && <ErrorState message={error} onRetry={() => void load()} />}
        {!loading && !error && data && (
          <>
            {data.report === 'sales' && (
              <Card title={t('reportsCenter.sales')}>
                <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 10, marginBottom: 14 }}>
                  <Metric label={t('reportsCenter.gross')} value={money(data.totals.gross_sales)} />
                  <Metric label={t('reportsCenter.net')} value={money(data.totals.net_sales)} />
                  <Metric label={t('reportsCenter.refunds')} value={money(data.totals.refunds_total)} />
                  <Metric label={t('reportsCenter.orders')} value={String(data.totals.orders_count)} />
                </div>
                {data.rows.length === 0 ? (
                  <EmptyState message={t('reportsCenter.empty')} />
                ) : (
                  <div style={{ overflowX: 'auto' }}>
                    <table className="ros-table">
                      <thead>
                        <tr>
                          <th>{t('reportsCenter.period')}</th>
                          <th>{t('reportsCenter.orders')}</th>
                          <th>{t('reportsCenter.gross')}</th>
                          <th>{t('reportsCenter.discounts')}</th>
                          <th>{t('reportsCenter.tax')}</th>
                          <th>{t('reportsCenter.net')}</th>
                        </tr>
                      </thead>
                      <tbody>
                        {data.rows.map((row) => (
                          <tr key={row.period}>
                            <td className="ros-num">{row.period}</td>
                            <td className="ros-num">{row.orders_count}</td>
                            <td className="ros-num">{money(row.gross_sales)}</td>
                            <td className="ros-num">{money(row.discount_total)}</td>
                            <td className="ros-num">{money(row.tax_total)}</td>
                            <td className="ros-num">{money(row.net_sales)}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </Card>
            )}

            {data.report === 'products' && (
              <Card title={t('reportsCenter.products')}>
                <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 10, marginBottom: 14 }}>
                  <Metric label={t('reportsCenter.product')} value={String(data.totals.products)} />
                  <Metric label={t('reportsCenter.quantity')} value={String(data.totals.quantity)} />
                  <Metric label={t('reportsCenter.revenue')} value={money(data.totals.revenue)} />
                </div>
                {data.rows.length === 0 ? (
                  <EmptyState message={t('reportsCenter.empty')} />
                ) : (
                  <div style={{ overflowX: 'auto' }}>
                    <table className="ros-table">
                      <thead>
                        <tr>
                          <th>{t('reportsCenter.product')}</th>
                          <th>{t('reportsCenter.quantity')}</th>
                          <th>{t('reportsCenter.revenue')}</th>
                          <th>{t('reportsCenter.orders')}</th>
                        </tr>
                      </thead>
                      <tbody>
                        {data.rows.map((row) => (
                          <tr key={row.name}>
                            <td>{row.name}</td>
                            <td className="ros-num">{row.quantity}</td>
                            <td className="ros-num">{money(row.revenue)}</td>
                            <td className="ros-num">{row.orders_count}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </Card>
            )}

            {data.report === 'hours' && (
              <Card title={t('reportsCenter.hours')}>
                {data.rows.length === 0 ? (
                  <EmptyState message={t('reportsCenter.empty')} />
                ) : (
                  <div style={{ overflowX: 'auto' }}>
                    <table className="ros-table">
                      <thead>
                        <tr>
                          <th>{t('reportsCenter.hour')}</th>
                          <th>{t('reportsCenter.orders')}</th>
                          <th>{t('reportsCenter.gross')}</th>
                        </tr>
                      </thead>
                      <tbody>
                        {data.rows.map((row) => (
                          <tr key={row.hour}>
                            <td className="ros-num">{row.label}</td>
                            <td className="ros-num">{row.orders_count}</td>
                            <td className="ros-num">{money(row.gross_sales)}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </Card>
            )}

            {data.report === 'inventory' && (
              <Card title={t('reportsCenter.inventory')}>
                <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 10, marginBottom: 14 }}>
                  <Metric label={t('reportsCenter.itemsCount')} value={String(data.items_count)} />
                  <Metric label={t('reportsCenter.lowCount')} value={String(data.low_count)} />
                  <Metric label={t('reportsCenter.stockValue')} value={money(data.stock_value)} />
                </div>
                {data.rows.length === 0 ? (
                  <EmptyState message={t('reportsCenter.empty')} />
                ) : (
                  <div style={{ overflowX: 'auto' }}>
                    <table className="ros-table">
                      <thead>
                        <tr>
                          <th>{t('reportsCenter.sku')}</th>
                          <th>{t('reportsCenter.item')}</th>
                          <th>{t('reportsCenter.onHand')}</th>
                          <th>{t('reportsCenter.reorderLevel')}</th>
                          <th>{t('reportsCenter.unitCost')}</th>
                          <th>{t('reportsCenter.stockValue')}</th>
                          <th>{t('reportsCenter.low')}</th>
                        </tr>
                      </thead>
                      <tbody>
                        {data.rows.map((row) => (
                          <tr key={row.sku}>
                            <td className="ros-num">{row.sku}</td>
                            <td>{row.name}</td>
                            <td className="ros-num">
                              {row.current_qty} {row.unit}
                            </td>
                            <td className="ros-num">{row.reorder_level}</td>
                            <td className="ros-num">{row.cost_per_unit}</td>
                            <td className="ros-num">{money(row.stock_value)}</td>
                            <td>
                              {row.low ? (
                                <Badge tone="warning">{t('reportsCenter.yes')}</Badge>
                              ) : (
                                <Badge tone="success">{t('reportsCenter.no')}</Badge>
                              )}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </Card>
            )}

            {data.report === 'purchases' && (
              <Card title={t('reportsCenter.purchases')}>
                <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 10, marginBottom: 14 }}>
                  <Metric label={t('reportsCenter.supplier')} value={String(data.totals.suppliers)} />
                  <Metric label={t('reportsCenter.purchaseOrders')} value={String(data.totals.orders_count)} />
                  <Metric label={t('reportsCenter.total')} value={money(data.totals.total)} />
                </div>
                {data.rows.length === 0 ? (
                  <EmptyState message={t('reportsCenter.empty')} />
                ) : (
                  <div style={{ overflowX: 'auto' }}>
                    <table className="ros-table">
                      <thead>
                        <tr>
                          <th>{t('reportsCenter.supplier')}</th>
                          <th>{t('reportsCenter.purchaseOrders')}</th>
                          <th>{t('reportsCenter.total')}</th>
                        </tr>
                      </thead>
                      <tbody>
                        {data.rows.map((row) => (
                          <tr key={row.supplier}>
                            <td>{row.supplier}</td>
                            <td className="ros-num">{row.orders_count}</td>
                            <td className="ros-num">{money(row.total)}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </Card>
            )}

            {data.report === 'financial' && (
              <Card title={t('reportsCenter.financial')}>
                <div className="ros-grid" style={{ gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 10, marginBottom: 14 }}>
                  <Metric label={t('reportsCenter.gross')} value={money(data.gross_sales)} />
                  <Metric label={t('reportsCenter.net')} value={money(data.net_sales)} />
                  <Metric label={t('reportsCenter.cashExpected')} value={money(data.cash_expected)} />
                  <Metric label={t('reportsCenter.invoices')} value={String(data.invoices_count)} />
                </div>
                <table className="ros-table">
                  <tbody>
                    <SummaryRow label={t('reportsCenter.gross')} value={money(data.gross_sales)} />
                    <SummaryRow label={t('reportsCenter.discounts')} value={money(data.discount_total)} />
                    <SummaryRow label={t('reportsCenter.tax')} value={money(data.tax_total)} />
                    <SummaryRow label={t('reportsCenter.net')} value={money(data.net_sales)} />
                    <SummaryRow label={t('reportsCenter.refunds')} value={money(data.refunds_total)} />
                    <SummaryRow label={t('reportsCenter.cashExpected')} value={money(data.cash_expected)} />
                    <SummaryRow label={t('reportsCenter.orders')} value={String(data.orders_count)} />
                    <SummaryRow label={t('reportsCenter.invoices')} value={String(data.invoices_count)} />
                    {Object.entries(data.payments_by_method).map(([method, value]) => (
                      <SummaryRow key={method} label={method} value={money(value)} />
                    ))}
                  </tbody>
                </table>
              </Card>
            )}
          </>
        )}
      </div>
    </div>
  );
}

function Metric({ label, value }: { label: string; value: string }) {
  return (
    <div className="ros-card" style={{ padding: 12 }}>
      <div className="ros-kpi__label">{label}</div>
      <div className="ros-num" style={{ fontSize: 18, fontWeight: 800, marginTop: 4 }}>{value}</div>
    </div>
  );
}

function SummaryRow({ label, value }: { label: string; value: string }) {
  return (
    <tr>
      <td>{label}</td>
      <td className="ros-num" style={{ fontWeight: 700 }}>{value}</td>
    </tr>
  );
}
