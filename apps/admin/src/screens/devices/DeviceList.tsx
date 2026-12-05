/** The device console list: one row per device with its lifecycle actions. */
import { useTranslation } from 'react-i18next';
import { formatDateTime } from '@ros/i18n';
import type { Device } from '@ros/types';
import { Badge, Button, Card } from '@ros/ui';
import { statusTone } from './format';

export function DeviceList({
  devices,
  onAuthorize,
  onRevoke,
  onRename,
  onRotate,
  onDelete,
}: {
  devices: Device[];
  onAuthorize: (device: Device) => void;
  onRevoke: (device: Device) => void;
  onRename: (device: Device) => void;
  onRotate: (device: Device) => void;
  onDelete: (device: Device) => void;
}) {
  const { t, i18n } = useTranslation();

  return (
    <Card>
      {devices.map((d) => (
        // A named group per device: rows are not a table, and the name is what
        // the row actions act on.
        <div
          key={d.id}
          role="group"
          aria-label={d.name}
          className="ros-row ros-row--spread"
          style={{
            padding: '10px 0',
            borderBottom: '1px solid var(--ros-border)',
            gap: 10,
            flexWrap: 'wrap',
          }}
        >
          <div>
            <strong>{d.name}</strong>
            <div style={{ fontSize: 12, color: 'var(--ros-text-muted)' }}>
              {d.app_type}
              {d.last_seen_at ? ` · ${formatDateTime(d.last_seen_at, i18n.language)}` : ''}
            </div>
          </div>
          <div className="ros-row">
            <Badge tone={statusTone(d.status)}>{d.status}</Badge>
            {d.status === 'pending' && (
              <Button className="ros-btn--sm" variant="primary" onClick={() => onAuthorize(d)}>
                {t('devices.authorize')}
              </Button>
            )}
            {d.status === 'authorized' && (
              <Button className="ros-btn--sm ros-btn--danger" onClick={() => onRevoke(d)}>
                {t('devices.revoke')}
              </Button>
            )}
            <Button
              className="ros-btn--sm"
              aria-label={`${t('app.edit')} ${d.name}`}
              title={t('app.edit')}
              onClick={() => onRename(d)}
            >
              ✎
            </Button>
            <Button
              className="ros-btn--sm"
              aria-label={`${t('devices.rotate')} ${d.name}`}
              title={t('devices.rotate')}
              onClick={() => onRotate(d)}
            >
              ↻
            </Button>
            <Button
              className="ros-btn--sm ros-btn--danger"
              aria-label={`${t('app.delete')} ${d.name}`}
              title={t('app.delete')}
              onClick={() => onDelete(d)}
            >
              🗑
            </Button>
          </div>
        </div>
      ))}
      {devices.length === 0 && <div style={{ color: 'var(--ros-text-muted)' }}>—</div>}
    </Card>
  );
}
