/** Modifier pick list (Phase 3): what the POS offers when this product is ordered. */
import { useTranslation } from 'react-i18next';
import type { Modifier, Product } from '@ros/types';
import { Button, Dialog, Input } from '@ros/ui';
import type { Shell } from './types';

export function ModifiersDialog({
  target,
  onClose,
  list,
  selected,
  onSelected,
  newName,
  onNewName,
  newPrice,
  onNewPrice,
  busy,
  onCreate,
  onSave,
}: Omit<Shell, 'open'> & {
  target: Product | null;
  list: Modifier[];
  selected: string[];
  onSelected: (ids: string[]) => void;
  newName: string;
  onNewName: (value: string) => void;
  newPrice: string;
  onNewPrice: (value: string) => void;
  busy: boolean;
  onCreate: () => void;
  onSave: () => void;
}) {
  const { t } = useTranslation();
  const active = list.filter((m) => m.is_active);

  return (
    <Dialog
      open={Boolean(target)}
      onClose={onClose}
      title={t('modifiers.forProduct', { name: target?.name ?? '' })}
      wide
    >
      <p style={{ color: 'var(--ros-text-muted)', fontSize: 13, marginTop: 0 }}>
        {t('modifiers.note')}
      </p>
      {active.length === 0 && (
        <p style={{ color: 'var(--ros-text-muted)', fontSize: 13 }}>{t('modifiers.empty')}</p>
      )}
      <div style={{ maxHeight: '34vh', overflowY: 'auto', marginBottom: 10 }}>
        {active.map((m) => (
          <label
            key={m.id}
            className="ros-row ros-row--spread"
            style={{ padding: '5px 0', borderBottom: '1px solid var(--ros-border)', fontSize: 13 }}
          >
            <span className="ros-row" style={{ gap: 8 }}>
              <input
                type="checkbox"
                checked={selected.includes(m.id)}
                onChange={(e) =>
                  onSelected(
                    e.target.checked ? [...selected, m.id] : selected.filter((id) => id !== m.id),
                  )
                }
              />
              {m.name}
            </span>
            <span className="ros-num">{m.price}</span>
          </label>
        ))}
      </div>

      {/* Create a new modifier inline */}
      <div className="ros-row" style={{ gap: 8, margin: '10px 0 14px', flexWrap: 'wrap' }}>
        <Input
          placeholder={t('modifiers.name')}
          value={newName}
          onChange={(e) => onNewName(e.target.value)}
          style={{ flex: 2, minWidth: 160 }}
        />
        <Input
          inputMode="decimal"
          placeholder={t('modifiers.price')}
          value={newPrice}
          onChange={(e) => onNewPrice(e.target.value)}
          style={{ flex: 1, minWidth: 100 }}
        />
        <Button disabled={busy || !newName.trim() || !newPrice} onClick={onCreate}>
          + {t('modifiers.add')}
        </Button>
      </div>

      <Button variant="primary" style={{ width: '100%' }} disabled={busy} onClick={onSave}>
        {t('app.save')}
      </Button>
    </Dialog>
  );
}
