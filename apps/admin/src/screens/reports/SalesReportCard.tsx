/** Daily/monthly sales totals and rows (server-computed). */
import { useTranslation } from 'react-i18next';
import type { SalesReport } from '@ros/types';
import { Card, EmptyState } from '@ros/ui';
import { METRICS_GRID, Metric } from './Metric';
import type { Money } from './format';

export function SalesReportCard({ data, money }: { data: SalesReport; money: Money }) {
  const { t } = useTranslation();
  return (
    <Card title={t('reportsCenter.sales')}>
      <div className="ros-grid" style={METRICS_GRID}>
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
  );
}
