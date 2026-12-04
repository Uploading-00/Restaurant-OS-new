/** Stock ledger for one item: direction, quantity, ref type and warehouse. */
import { useTranslation } from 'react-i18next';
import type { InventoryItem, StockMovement, Warehouse } from '@ros/types';
import { Badge, Dialog, EmptyState } from '@ros/ui';

export function MovementsDialog({
  item,
  movements,
  warehouses,
  onClose,
}: {
  item: InventoryItem | null;
  movements: StockMovement[];
  warehouses: Warehouse[];
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const warehouseCode = (id: string) => warehouses.find((w) => w.id === id)?.code ?? '—';

  return (
    <Dialog
      open={Boolean(item)}
      onClose={onClose}
      title={`${t('inventory.movements')} — ${item?.name ?? ''}`}
      wide
    >
      <div style={{ maxHeight: 420, overflowY: 'auto' }}>
        {movements.map((m) => (
          <div
            key={m.id}
            className="ros-row ros-row--spread"
            style={{ padding: '8px 0', borderBottom: '1px solid var(--ros-border)' }}
          >
            <div className="ros-row" style={{ gap: 8 }}>
              <Badge
                tone={m.direction === 'in' ? 'success' : m.direction === 'out' ? 'danger' : 'warning'}
              >
                {t(`inventory.${m.direction}`)}
              </Badge>
              <span className="ros-num" style={{ fontWeight: 600 }}>
                {parseFloat(m.quantity).toLocaleString()}
              </span>
              <span className="ros-muted" style={{ fontSize: 12 }}>
                {t(`inventory.${m.ref_type}`)}
              </span>
              <span className="ros-muted" style={{ fontSize: 12 }}>
                {warehouseCode(m.warehouse_id)}
              </span>
            </div>
            <span className="ros-muted ros-num" style={{ fontSize: 12 }}>
              {new Date(m.created_at).toLocaleString()}
            </span>
          </div>
        ))}
        {movements.length === 0 && <EmptyState message={t('inventory.movements')} />}
      </div>
    </Dialog>
  );
}
