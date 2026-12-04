/** Best-selling products over the range. */
import { useTranslation } from 'react-i18next';
import type { ProductsReport } from '@ros/types';
import { Card, EmptyState } from '@ros/ui';
import { METRICS_GRID, Metric } from './Metric';
import type { Money } from './format';

export function ProductsReportCard({ data, money }: { data: ProductsReport; money: Money }) {
  const { t } = useTranslation();
  return (
    <Card title={t('reportsCenter.products')}>
      <div className="ros-grid" style={METRICS_GRID}>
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
  );
}
