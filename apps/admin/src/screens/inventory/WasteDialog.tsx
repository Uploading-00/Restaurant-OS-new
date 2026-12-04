/** Record waste in a chosen warehouse. */
import { useTranslation } from 'react-i18next';
import type { InventoryItem, Warehouse } from '@ros/types';
import { Button, Dialog, Field, Input } from '@ros/ui';
import { WarehouseField } from './WarehouseField';

export function WasteDialog({
  target,
  onClose,
  warehouses,
  warehouseId,
  onWarehouseChange,
  wasteQty,
  onWasteQtyChange,
  note,
  onNoteChange,
  busy,
  onConfirm,
}: {
  target: InventoryItem | null;
  onClose: () => void;
  warehouses: Warehouse[];
  warehouseId: string;
  onWarehouseChange: (id: string) => void;
  wasteQty: string;
  onWasteQtyChange: (value: string) => void;
  note: string;
  onNoteChange: (value: string) => void;
  busy: boolean;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog
      open={Boolean(target)}
      onClose={onClose}
      title={`${t('inventory.waste')} — ${target?.name ?? ''}`}
    >
      <WarehouseField warehouses={warehouses} value={warehouseId} onChange={onWarehouseChange} />
      <Field label={t('inventory.wasteQty')}>
        <Input
          type="number"
          step="0.001"
          value={wasteQty}
          onChange={(e) => onWasteQtyChange(e.target.value)}
        />
      </Field>
      <Field label={t('inventory.note')}>
        <Input value={note} onChange={(e) => onNoteChange(e.target.value)} />
      </Field>
      <Button variant="danger" style={{ width: '100%' }} disabled={busy || !wasteQty} onClick={onConfirm}>
        {t('app.confirm')}
      </Button>
    </Dialog>
  );
}
