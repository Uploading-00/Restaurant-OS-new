/**
 * Stock by warehouse for one item. The global total is the item's
 * `current_qty`; the rows break it down per warehouse (D-23).
 */
import { useTranslation } from 'react-i18next';
import type { InventoryItem, ItemStock } from '@ros/types';
import { Badge, Dialog, Spinner } from '@ros/ui';

export function StockDialog({
  item,
  stock,
  onClose,
}: {
  item: InventoryItem | null;
  stock: ItemStock | null;
  onClose: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog
      open={Boolean(item)}
      onClose={onClose}
      title={`${t('inventory.stockByWarehouse')} — ${item?.name ?? ''}`}
      wide
    >
      {!stock ? (
        <Spinner />
      ) : (
        <>
          {stock.warehouses.map((w) => (
            <div
              key={w.warehouse_id}
              className="ros-row ros-row--spread"
              style={{ padding: '8px 0', borderBottom: '1px solid var(--ros-border)' }}
            >
              <span style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                {w.code} · {w.name}
                {w.is_default && <Badge>{t('warehouses.defaultWarehouse')}</Badge>}
              </span>
              <span className="ros-num" style={{ fontWeight: 700 }}>
                {parseFloat(w.quantity).toLocaleString()}{' '}
                {item ? t(`inventory.units.${item.unit}`) : ''}
              </span>
            </div>
          ))}
          <div className="ros-row ros-row--spread" style={{ paddingTop: 10, fontWeight: 700 }}>
            <span>{t('inventory.globalTotal')}</span>
            <span className="ros-num">
              {parseFloat(stock.total).toLocaleString()}{' '}
              {item ? t(`inventory.units.${item.unit}`) : ''}
            </span>
          </div>
        </>
      )}
    </Dialog>
  );
}
