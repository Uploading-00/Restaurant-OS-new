/** Split: pick how many units of each line move to the new order. */
import { useTranslation } from 'react-i18next';
import type { Order } from '@ros/types';
import { Input } from '@ros/ui';
import { FormDialog, type Shell } from './FormDialog';

export function SplitDialog({
  open,
  onClose,
  order,
  splitQty,
  onSplitQty,
  onConfirm,
}: Shell & {
  order: Order;
  splitQty: Record<string, number>;
  onSplitQty: (qty: Record<string, number>) => void;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();

  return (
    <FormDialog
      open={open}
      onClose={onClose}
      title={t('order.split')}
      submitLabel={t('order.split')}
      onSubmit={onConfirm}
      wide
    >
      {order.items.map((item) => (
        <div key={item.id} className="ros-row ros-row--spread" style={{ marginBottom: 8 }}>
          <span>
            {item.product_name}{' '}
            <span style={{ color: 'var(--ros-text-muted)' }}>({item.quantity})</span>
          </span>
          <Input
            type="number"
            min={0}
            max={item.quantity}
            value={splitQty[item.id] ?? 0}
            onChange={(e) =>
              onSplitQty({
                ...splitQty,
                [item.id]: Math.min(item.quantity, Number(e.target.value)),
              })
            }
            style={{ width: 90 }}
          />
        </div>
      ))}
    </FormDialog>
  );
}
