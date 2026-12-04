/** New inventory item: SKU, name, unit, reorder level, cost and opening qty. */
import { useTranslation } from 'react-i18next';
import type { Warehouse } from '@ros/types';
import { Button, Dialog, Field, Input, Select } from '@ros/ui';
import { UNITS, type InventoryUnit } from './units';
import { WarehouseField } from './WarehouseField';

export interface AddItemForm {
  sku: string;
  name: string;
  unit: InventoryUnit;
  reorder: string;
  cost: string;
  opening: string;
}

export function AddItemDialog({
  open,
  onClose,
  warehouses,
  warehouseId,
  onWarehouseChange,
  form,
  onChange,
  busy,
  onCreate,
}: {
  open: boolean;
  onClose: () => void;
  warehouses: Warehouse[];
  warehouseId: string;
  onWarehouseChange: (id: string) => void;
  form: AddItemForm;
  onChange: (patch: Partial<AddItemForm>) => void;
  busy: boolean;
  onCreate: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={t('inventory.addItem')}>
      <WarehouseField warehouses={warehouses} value={warehouseId} onChange={onWarehouseChange} />
      <Field label={t('inventory.sku')}>
        <Input value={form.sku} onChange={(e) => onChange({ sku: e.target.value })} placeholder="BEEF-01" />
      </Field>
      <Field label={t('inventory.name')}>
        <Input value={form.name} onChange={(e) => onChange({ name: e.target.value })} />
      </Field>
      <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
        <Field label={t('inventory.unit')}>
          <Select value={form.unit} onChange={(e) => onChange({ unit: e.target.value as InventoryUnit })}>
            {UNITS.map((u) => (
              <option key={u} value={u}>
                {t(`inventory.units.${u}`)}
              </option>
            ))}
          </Select>
        </Field>
        <Field label={t('inventory.costPerUnit')}>
          <Input
            type="number"
            step="0.0001"
            value={form.cost}
            onChange={(e) => onChange({ cost: e.target.value })}
          />
        </Field>
        <Field label={t('inventory.reorderLevel')}>
          <Input
            type="number"
            step="0.001"
            value={form.reorder}
            onChange={(e) => onChange({ reorder: e.target.value })}
          />
        </Field>
        <Field label={t('inventory.current')}>
          <Input
            type="number"
            step="0.001"
            value={form.opening}
            onChange={(e) => onChange({ opening: e.target.value })}
          />
        </Field>
      </div>
      <Button
        variant="primary"
        style={{ width: '100%' }}
        disabled={busy || !form.sku.trim() || !form.name.trim()}
        onClick={onCreate}
      >
        {t('app.create')}
      </Button>
    </Dialog>
  );
}
