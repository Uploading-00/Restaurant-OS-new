/**
 * Reports center (Phase 8, reports.view / reports.export): sales, products,
 * hourly, inventory, purchases and financial reports over a local-date range.
 * Every figure is server-computed; exports are server-generated files
 * (CSV with UTF-8 BOM, and real XLSX).
 *
 * This screen owns the selected report, the range, the load/export calls and
 * the toast; the controls and the six report cards in `./reports/` are
 * presentational and take typed props.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Download, FileSpreadsheet } from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import { formatMoney } from '@ros/i18n';
import type { ReportKey, ReportPayload } from '@ros/types';
import { Button, ErrorState, Spinner, useToast } from '@ros/ui';
import { ReportPicker } from './reports/ReportPicker';
import { ReportView } from './reports/ReportView';
import { localIso } from './reports/format';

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

      <ReportPicker
        report={report}
        onReport={setReport}
        from={from}
        onFrom={setFrom}
        to={to}
        onTo={setTo}
        loading={loading}
        onRefresh={() => void load()}
      />

      <div style={{ marginTop: 16 }}>
        {loading && <Spinner />}
        {!loading && error && <ErrorState message={error} onRetry={() => void load()} />}
        {!loading && !error && data && <ReportView data={data} money={money} />}
      </div>
    </div>
  );
}
