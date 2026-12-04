/**
 * Extra backup destinations (USB / network folders): the configured list plus
 * the add form. Presentational — the card owns the state and the POST/DELETE.
 */
import { useTranslation } from 'react-i18next';
import { Plus, Trash2 } from 'lucide-react';
import type { BackupDestination } from '@ros/types';
import { Button, Input } from '@ros/ui';

export function BackupDestinations({
  destinations,
  label,
  path,
  busy,
  onLabelChange,
  onPathChange,
  onAdd,
  onRemove,
}: {
  destinations: BackupDestination[];
  label: string;
  path: string;
  busy: boolean;
  onLabelChange: (value: string) => void;
  onPathChange: (value: string) => void;
  onAdd: () => void;
  onRemove: (id: string) => void;
}) {
  const { t } = useTranslation();

  return (
    <div style={{ marginTop: 16 }}>
      <strong style={{ fontSize: 13 }}>{t('backup.destinations')}</strong>
      <p className="ros-muted" style={{ fontSize: 12, margin: '4px 0 8px' }}>
        {t('backup.destinationsNote')}
      </p>
      {destinations.map((d) => (
        <div
          key={d.id}
          className="ros-row ros-row--spread"
          style={{ padding: '7px 0', borderBottom: '1px solid var(--ros-border)' }}
        >
          <div>
            <strong style={{ fontSize: 12.5 }}>{d.label}</strong>
            <div className="ros-muted" style={{ fontSize: 11.5, direction: 'ltr' }}>
              {d.path}
            </div>
            {d.last_error && (
              <div style={{ color: 'var(--ros-danger)', fontSize: 11.5 }}>{d.last_error}</div>
            )}
          </div>
          <Button className="ros-btn--sm ros-btn--danger" onClick={() => onRemove(d.id)}>
            <Trash2 size={12} />
          </Button>
        </div>
      ))}
      <div className="ros-row" style={{ gap: 8, marginTop: 8, flexWrap: 'wrap', alignItems: 'flex-end' }}>
        <label className="ros-field" style={{ maxWidth: 150 }}>
          <span className="ros-label">{t('backup.destinationLabel')}</span>
          <Input value={label} onChange={(e) => onLabelChange(e.target.value)} placeholder="USB" />
        </label>
        <label className="ros-field" style={{ flex: 1, minWidth: 220 }}>
          <span className="ros-label">{t('backup.destinationPath')}</span>
          <Input
            value={path}
            onChange={(e) => onPathChange(e.target.value)}
            placeholder="/Volumes/BACKUP/restaurant-os"
            style={{ direction: 'ltr' }}
          />
        </label>
        <Button disabled={busy || !label.trim() || !path.trim()} onClick={onAdd}>
          <Plus size={13} style={{ marginInlineEnd: 5 }} />
          {t('backup.addDestination')}
        </Button>
      </div>
    </div>
  );
}
