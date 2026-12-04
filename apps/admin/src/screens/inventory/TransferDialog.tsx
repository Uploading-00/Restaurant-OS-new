/**
 * Inter-warehouse transfer: writes two movements with one ref, and the server
 * refuses shipping more than the source warehouse holds (D-23).
 */
import { useTranslation } from 'react-i18next';
import { ArrowRightLeft } from 'lucide-react';
import type { InventoryItem, Warehouse } from '@ros/types';
import { Button, Dialog, Field, Input, Select } from '@ros/ui';

export function TransferDialog({
  target,
  onClose,
  warehouses,
  fromWh,
  onFromChange,
  toWh,
  onToChange,
  qty,
  onQtyChange,
  note,
  onNoteChange,
  busy,
  onConfirm,
}: {
  target: InventoryItem | null;
  onClose: () => void;
  warehouses: Warehouse[];
  fromWh: string;
  onFromChange: (id: string) => void;
  toWh: string;
  onToChange: (id: string) => void;
  qty: string;
  onQtyChange: (value: string) => void;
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
      title={`${t('inventory.transferStock')} — ${target?.name ?? ''}`}
    >
      <Field label={t('inventory.fromWarehouse')}>
        <Select value={fromWh} onChange={(e) => onFromChange(e.target.value)}>
          {warehouses.map((w) => (
            <option key={w.id} value={w.id}>
              {w.code} · {w.name}
            </option>
          ))}
        </Select>
      </Field>
      <Field label={t('inventory.toWarehouse')}>
        <Select value={toWh} onChange={(e) => onToChange(e.target.value)}>
          <option value="">—</option>
          {warehouses
            .filter((w) => w.id !== fromWh)
            .map((w) => (
              <option key={w.id} value={w.id}>
                {w.code} · {w.name}
              </option>
            ))}
        </Select>
      </Field>
      <Field label={`${t('inventory.transferQty')} (${target ? t(`inventory.units.${target.unit}`) : ''})`}>
        <Input type="number" step="0.001" value={qty} onChange={(e) => onQtyChange(e.target.value)} />
      </Field>
      <Field label={t('inventory.note')}>
        <Input value={note} onChange={(e) => onNoteChange(e.target.value)} />
      </Field>
      <Button
        variant="primary"
        style={{ width: '100%' }}
        disabled={busy || !fromWh || !toWh || !qty || parseFloat(qty) <= 0}
        onClick={onConfirm}
      >
        <ArrowRightLeft size={14} style={{ marginInlineEnd: 6 }} />
        {t('app.confirm')}
      </Button>
    </Dialog>
  );
}
