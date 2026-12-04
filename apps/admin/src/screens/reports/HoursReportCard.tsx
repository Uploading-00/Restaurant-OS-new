/** Sales by hour of day — no totals block, the server sends rows only. */
import { useTranslation } from 'react-i18next';
import type { HoursReport } from '@ros/types';
import { Card, EmptyState } from '@ros/ui';
import type { Money } from './format';

export function HoursReportCard({ data, money }: { data: HoursReport; money: Money }) {
  const { t } = useTranslation();
  return (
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
  );
}
