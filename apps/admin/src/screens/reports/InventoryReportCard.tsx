/** Inventory valuation — a point-in-time report, so it takes no date range. */
import { useTranslation } from 'react-i18next';
import type { InventoryReport } from '@ros/types';
import { Badge, Card, EmptyState } from '@ros/ui';
import { METRICS_GRID, Metric } from './Metric';
import type { Money } from './format';

export function InventoryReportCard({ data, money }: { data: InventoryReport; money: Money }) {
  const { t } = useTranslation();
  return (
    <Card title={t('reportsCenter.inventory')}>
      <div className="ros-grid" style={METRICS_GRID}>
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
  );
}
