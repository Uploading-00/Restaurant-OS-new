/** The warehouse picker used by the add and recount dialogs. */
import { useTranslation } from 'react-i18next';
import type { Warehouse } from '@ros/types';
import { Field, Select } from '@ros/ui';

export function WarehouseField({
  warehouses,
  value,
  onChange,
}: {
  warehouses: Warehouse[];
  value: string;
  onChange: (id: string) => void;
}) {
  const { t } = useTranslation();

  return (
    <Field label={t('inventory.warehouse')}>
      <Select value={value} onChange={(e) => onChange(e.target.value)}>
        {warehouses.map((w) => (
          <option key={w.id} value={w.id}>
            {w.code} · {w.name}
          </option>
        ))}
      </Select>
    </Field>
  );
}
