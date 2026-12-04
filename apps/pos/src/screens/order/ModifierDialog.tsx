/** Modifier picker: shown before an item with modifiers reaches the cart. */
import { useTranslation } from 'react-i18next';
import type { Modifier, Product } from '@ros/types';
import { Button, Dialog } from '@ros/ui';

export function ModifierDialog({
  product,
  options,
  picked,
  onToggle,
  onClose,
  money,
  busy,
  onConfirm,
}: {
  product: Product | null;
  options: Modifier[];
  picked: Record<string, boolean>;
  onToggle: (id: string, checked: boolean) => void;
  onClose: () => void;
  money: (value: string) => string;
  busy: boolean;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();

  return (
    <Dialog open={product !== null} onClose={onClose} title={product?.name ?? ''}>
      {options.map((m) => (
        <label
          key={m.id}
          className="ros-row ros-row--spread"
          style={{ padding: '8px 0', borderBottom: '1px solid var(--ros-border)', fontSize: 15 }}
        >
          <span className="ros-row" style={{ gap: 10 }}>
            <input
              type="checkbox"
              checked={Boolean(picked[m.id])}
              onChange={(e) => onToggle(m.id, e.target.checked)}
            />
            {m.name}
          </span>
          <span className="ros-num" style={{ color: 'var(--ros-primary)' }}>
            +{money(m.price)}
          </span>
        </label>
      ))}
      <Button
        variant="primary"
        style={{ width: '100%', marginTop: 14 }}
        disabled={busy || !product}
        onClick={onConfirm}
      >
        {t('order.addItem')}
      </Button>
    </Dialog>
  );
}
