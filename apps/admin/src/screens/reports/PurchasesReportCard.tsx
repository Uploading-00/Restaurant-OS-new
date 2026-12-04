/** Purchases by supplier over the range. */
import { useTranslation } from 'react-i18next';
import type { PurchasesReport } from '@ros/types';
import { Card, EmptyState } from '@ros/ui';
import { METRICS_GRID, Metric } from './Metric';
import type { Money } from './format';

export function PurchasesReportCard({ data, money }: { data: PurchasesReport; money: Money }) {
  const { t } = useTranslation();
  return (
    <Card title={t('reportsCenter.purchases')}>
      <div className="ros-grid" style={METRICS_GRID}>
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
  );
}
