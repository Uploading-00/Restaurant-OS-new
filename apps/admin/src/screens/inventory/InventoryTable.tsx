/**
 * The inventory table: global balance per item, low-stock badge, and the five
 * row actions. Presentational — the screen owns data and actions.
 */
import { useTranslation } from 'react-i18next';
import type { InventoryItem } from '@ros/types';
import { Badge, Button, Card } from '@ros/ui';
import { isLow } from './units';

export function InventoryTable({
  items,
  hasMore,
  onAdjust,
  onWaste,
  onTransfer,
  onStock,
  onMovements,
  onLoadMore,
}: {
  items: InventoryItem[];
  hasMore: boolean;
  onAdjust: (item: InventoryItem) => void;
  onWaste: (item: InventoryItem) => void;
  onTransfer: (item: InventoryItem) => void;
  onStock: (item: InventoryItem) => void;
  onMovements: (item: InventoryItem) => void;
  onLoadMore: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Card>
      <div style={{ overflowX: 'auto' }}>
        <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 13.5 }}>
          <thead>
            <tr style={{ color: 'var(--ros-text-muted)', textAlign: 'start' }}>
              <th style={{ padding: '8px 10px' }}>{t('inventory.name')}</th>
              <th style={{ padding: '8px 10px' }}>{t('inventory.sku')}</th>
              <th style={{ padding: '8px 10px' }}>{t('inventory.current')}</th>
              <th style={{ padding: '8px 10px' }}>{t('inventory.reorderLevel')}</th>
              <th style={{ padding: '8px 10px' }}>{t('inventory.costPerUnit')}</th>
              <th style={{ padding: '8px 10px' }} />
            </tr>
          </thead>
          <tbody>
            {items.map((i) => (
              <tr key={i.id} style={{ borderTop: '1px solid var(--ros-border)' }}>
                <td style={{ padding: '10px' }}>
                  <strong>{i.name}</strong>
                  {isLow(i) && <Badge tone="danger">{t('inventory.lowStock')}</Badge>}
                </td>
                <td style={{ padding: '10px', color: 'var(--ros-text-muted)' }}>{i.sku}</td>
                <td className="ros-num" style={{ padding: '10px', fontWeight: 700 }}>
                  {parseFloat(i.current_qty).toLocaleString()} {t(`inventory.units.${i.unit}`)}
                </td>
                <td className="ros-num" style={{ padding: '10px', color: 'var(--ros-text-muted)' }}>
                  {parseFloat(i.reorder_level).toLocaleString()}
                </td>
                <td className="ros-num" style={{ padding: '10px' }}>{i.cost_per_unit}</td>
                <td style={{ padding: '10px' }}>
                  <div className="ros-row" style={{ gap: 6, justifyContent: 'flex-end', flexWrap: 'wrap' }}>
                    <Button className="ros-btn--sm" onClick={() => onAdjust(i)}>
                      {t('inventory.adjust')}
                    </Button>
                    <Button className="ros-btn--sm" onClick={() => onWaste(i)}>
                      {t('inventory.waste')}
                    </Button>
                    <Button className="ros-btn--sm" onClick={() => onTransfer(i)}>
                      {t('inventory.transfer')}
                    </Button>
                    <Button className="ros-btn--sm" onClick={() => onStock(i)}>
                      {t('inventory.stockByWarehouse')}
                    </Button>
                    <Button className="ros-btn--sm" onClick={() => onMovements(i)}>
                      {t('inventory.movements')}
                    </Button>
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {hasMore && (
        <div style={{ display: 'grid', placeItems: 'center', padding: '10px 0 4px' }}>
          <Button onClick={onLoadMore}>{t('app.loadMore')}</Button>
        </div>
      )}
    </Card>
  );
}
