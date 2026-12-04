/** Recount an item in a chosen warehouse (the delta is posted as a movement). */
import { useTranslation } from 'react-i18next';
import type { InventoryItem, Warehouse } from '@ros/types';
import { Button, Dialog, Field, Input } from '@ros/ui';
import { WarehouseField } from './WarehouseField';

export function RecountDialog({
  target,
  onClose,
  warehouses,
  warehouseId,
  onWarehouseChange,
  countedQty,
  onCountedQtyChange,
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
  countedQty: string;
  onCountedQtyChange: (value: string) => void;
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
      title={`${t('inventory.adjust')} — ${target?.name ?? ''}`}
    >
      <WarehouseField warehouses={warehouses} value={warehouseId} onChange={onWarehouseChange} />
      <Field
        label={`${t('inventory.countedQty')} (${target ? t(`inventory.units.${target.unit}`) : ''})`}
      >
        <Input
          type="number"
          step="0.001"
          value={countedQty}
          onChange={(e) => onCountedQtyChange(e.target.value)}
        />
      </Field>
      <Field label={t('inventory.note')}>
        <Input value={note} onChange={(e) => onNoteChange(e.target.value)} />
      </Field>
      <Button
        variant="primary"
        style={{ width: '100%' }}
        disabled={busy || !countedQty}
        onClick={onConfirm}
      >
        {t('app.confirm')}
      </Button>
    </Dialog>
  );
}
