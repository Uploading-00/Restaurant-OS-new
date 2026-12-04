/** New purchase order: supplier, note and the line editor (item/qty/cost). */
import { useTranslation } from 'react-i18next';
import type { InventoryItem, Supplier } from '@ros/types';
import { Button, Dialog, Field, Input, Select } from '@ros/ui';
import type { PoLineDraft } from './types';

export function CreatePurchaseOrderDialog({
  open,
  onClose,
  suppliers,
  items,
  supplierId,
  onSupplierIdChange,
  notes,
  onNotesChange,
  lines,
  onLinesChange,
  busy,
  onCreate,
}: {
  open: boolean;
  onClose: () => void;
  suppliers: Supplier[];
  items: InventoryItem[];
  supplierId: string;
  onSupplierIdChange: (id: string) => void;
  notes: string;
  onNotesChange: (value: string) => void;
  lines: PoLineDraft[];
  onLinesChange: (lines: PoLineDraft[]) => void;
  busy: boolean;
  onCreate: () => void;
}) {
  const { t } = useTranslation();
  const patch = (idx: number, change: Partial<PoLineDraft>) =>
    onLinesChange(lines.map((line, i) => (i === idx ? { ...line, ...change } : line)));

  return (
    <Dialog open={open} onClose={onClose} title={t('purchasing.newPo')} wide>
      <Field label={t('purchasing.selectSupplier')}>
        <Select value={supplierId} onChange={(e) => onSupplierIdChange(e.target.value)}>
          <option value="">—</option>
          {suppliers.map((s) => (
            <option key={s.id} value={s.id}>{s.name}</option>
          ))}
        </Select>
      </Field>
      <Field label={t('inventory.note')}>
        <Input value={notes} onChange={(e) => onNotesChange(e.target.value)} />
      </Field>

      <div className="ros-kpi__label" style={{ margin: '10px 0 6px' }}>{t('purchasing.lines')}</div>
      {lines.map((line, idx) => (
        <div key={idx} className="ros-row" style={{ gap: 8, marginBottom: 8, flexWrap: 'wrap' }}>
          <Select
            value={line.inventory_item_id}
            onChange={(e) => patch(idx, { inventory_item_id: e.target.value })}
            style={{ flex: 2, minWidth: 160 }}
          >
            <option value="">—</option>
            {items.map((i) => (
              <option key={i.id} value={i.id}>{i.name}</option>
            ))}
          </Select>
          <Input
            type="number"
            step="0.001"
            placeholder={t('inventory.quantity')}
            value={line.quantity}
            onChange={(e) => patch(idx, { quantity: e.target.value })}
            style={{ flex: 1, minWidth: 100 }}
          />
          <Input
            type="number"
            step="0.0001"
            placeholder={t('inventory.costPerUnit')}
            value={line.unit_cost}
            onChange={(e) => patch(idx, { unit_cost: e.target.value })}
            style={{ flex: 1, minWidth: 110 }}
          />
          <Button
            className="ros-btn--sm ros-btn--danger"
            onClick={() => onLinesChange(lines.filter((_, i) => i !== idx))}
          >
            ✕
          </Button>
        </div>
      ))}
      <Button
        style={{ marginBottom: 12 }}
        onClick={() => onLinesChange([...lines, { inventory_item_id: '', quantity: '1', unit_cost: '0' }])}
      >
        + {t('purchasing.addItemLine')}
      </Button>

      <Button
        variant="primary"
        style={{ width: '100%' }}
        disabled={busy || !supplierId || lines.length === 0 || lines.some((l) => !l.inventory_item_id)}
        onClick={onCreate}
      >
        {t('app.create')}
      </Button>
    </Dialog>
  );
}
