/** Report selector, date range and refresh — the controls card above the data. */
import { useTranslation } from 'react-i18next';
import { RefreshCw } from 'lucide-react';
import type { ReportKey } from '@ros/types';
import { Button, Card, Input } from '@ros/ui';

/** Every report the screen offers, in the order the buttons appear. */
export const REPORTS: ReportKey[] = ['sales', 'products', 'hours', 'inventory', 'purchases', 'financial'];

export function ReportPicker({
  report,
  onReport,
  from,
  onFrom,
  to,
  onTo,
  loading,
  onRefresh,
}: {
  report: ReportKey;
  onReport: (key: ReportKey) => void;
  from: string;
  onFrom: (value: string) => void;
  to: string;
  onTo: (value: string) => void;
  loading: boolean;
  onRefresh: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Card>
      <div className="ros-row" style={{ gap: 6, flexWrap: 'wrap', marginBottom: 14 }}>
        {REPORTS.map((key) => (
          <Button
            key={key}
            variant={report === key ? 'primary' : 'default'}
            size="sm"
            onClick={() => onReport(key)}
          >
            {t(`reportsCenter.${key}`)}
          </Button>
        ))}
      </div>

      {report !== 'inventory' && (
        <div className="ros-row" style={{ gap: 10, flexWrap: 'wrap', alignItems: 'flex-end' }}>
          <label className="ros-field" style={{ maxWidth: 170 }}>
            <span className="ros-label">{t('reportsCenter.from')}</span>
            <Input type="date" value={from} onChange={(e) => onFrom(e.target.value)} />
          </label>
          <label className="ros-field" style={{ maxWidth: 170 }}>
            <span className="ros-label">{t('reportsCenter.to')}</span>
            <Input type="date" value={to} onChange={(e) => onTo(e.target.value)} />
          </label>
          <Button onClick={onRefresh} disabled={loading}>
            <RefreshCw size={14} style={{ marginInlineEnd: 6 }} />
            {t('reportsCenter.refresh')}
          </Button>
        </div>
      )}
    </Card>
  );
}
