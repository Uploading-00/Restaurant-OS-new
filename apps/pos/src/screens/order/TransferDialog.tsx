/** Move the order to another free table. */
import { useTranslation } from 'react-i18next';
import type { TableRow } from '@ros/types';
import { Button, Dialog, Field, Select } from '@ros/ui';

export function TransferDialog({
  open,
  onClose,
  tables,
  currentTableId,
  target,
  onTarget,
  onConfirm,
}: {
  open: boolean;
  onClose: () => void;
  tables: TableRow[];
  currentTableId: string | null;
  target: string;
  onTarget: (id: string) => void;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onClose={onClose} title={t('order.transfer')}>
      <Field label={t('nav.tables')}>
        <Select value={target} onChange={(e) => onTarget(e.target.value)}>
          <option value="">—</option>
          {tables
            .filter(
              (tb) =>
                tb.id !== currentTableId &&
                tb.status !== 'occupied' &&
                tb.status !== 'out_of_service',
            )
            .map((tb) => (
              <option key={tb.id} value={tb.id}>{tb.name}</option>
            ))}
        </Select>
      </Field>
      <Button variant="primary" style={{ width: '100%' }} disabled={!target} onClick={onConfirm}>
        {t('order.transfer')}
      </Button>
    </Dialog>
  );
}
