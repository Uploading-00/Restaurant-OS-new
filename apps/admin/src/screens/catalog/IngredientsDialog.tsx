/** Ingredient links (Phase 5): what one sale of this product deducts. */
import type { Dispatch, SetStateAction } from 'react';
import { useTranslation } from 'react-i18next';
import type { InventoryItem, Product } from '@ros/types';
import { Button, Dialog, Input, Select } from '@ros/ui';

/** One link row: an inventory item and how much of it one sale uses. */
export type IngLink = { inventory_item_id: string; quantity: string };

export function IngredientsDialog({
  target,
  onClose,
  links,
  onLinks,
  items,
  busy,
  onSave,
}: {
  target: Product | null;
  onClose: () => void;
  links: IngLink[];
  onLinks: Dispatch<SetStateAction<IngLink[]>>;
  items: InventoryItem[];
  busy: boolean;
  onSave: () => void;
}) {
  const { t } = useTranslation();
  const patch = (idx: number, next: Partial<IngLink>) =>
    onLinks((ls) => ls.map((x, i) => (i === idx ? { ...x, ...next } : x)));

  return (
    <Dialog
      open={Boolean(target)}
      onClose={onClose}
      title={`${t('inventory.ingredients')} — ${target?.name ?? ''}`}
      wide
    >
      {links.length === 0 && (
        <p style={{ color: 'var(--ros-text-muted)', fontSize: 13 }}>{t('inventory.noIngredients')}</p>
      )}
      {links.map((l, idx) => (
        <div key={idx} className="ros-row" style={{ gap: 8, marginBottom: 8, flexWrap: 'wrap' }}>
          <Select
            value={l.inventory_item_id}
            onChange={(e) => patch(idx, { inventory_item_id: e.target.value })}
            style={{ flex: 2, minWidth: 180 }}
          >
            <option value="">—</option>
            {items.map((i) => (
              <option key={i.id} value={i.id}>{i.name}</option>
            ))}
          </Select>
          <Input
            type="number"
            step="0.001"
            placeholder={t('inventory.ingredientQty')}
            value={l.quantity}
            onChange={(e) => patch(idx, { quantity: e.target.value })}
            style={{ flex: 1, minWidth: 120 }}
          />
          <Button
            className="ros-btn--sm ros-btn--danger"
            onClick={() => onLinks((ls) => ls.filter((_, i) => i !== idx))}
          >
            ✕
          </Button>
        </div>
      ))}
      <div className="ros-row" style={{ gap: 8, margin: '10px 0 14px' }}>
        <Button
          onClick={() => onLinks((ls) => [...ls, { inventory_item_id: '', quantity: '1' }])}
        >
          + {t('inventory.ingredients')}
        </Button>
      </div>
      <Button variant="primary" style={{ width: '100%' }} disabled={busy} onClick={onSave}>
        {t('inventory.setIngredients')}
      </Button>
    </Dialog>
  );
}
