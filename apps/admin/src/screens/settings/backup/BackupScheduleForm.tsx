/**
 * Backup schedule + retention form (one section of the backup card).
 *
 * Purely presentational: the card owns the state and the PUT, this only
 * renders the four inputs and the save button.
 */
import { useTranslation } from 'react-i18next';
import type { BackupSchedule } from '@ros/types';
import { Button, Input, Select } from '@ros/ui';

export function BackupScheduleForm({
  schedule,
  enabled,
  intervalHours,
  retentionCount,
  retentionDays,
  busy,
  onToggle,
  onIntervalChange,
  onRetentionCountChange,
  onRetentionDaysChange,
  onSave,
}: {
  schedule: BackupSchedule;
  enabled: boolean;
  intervalHours: string;
  retentionCount: string;
  retentionDays: string;
  busy: boolean;
  onToggle: (enabled: boolean) => void;
  onIntervalChange: (value: string) => void;
  onRetentionCountChange: (value: string) => void;
  onRetentionDaysChange: (value: string) => void;
  onSave: () => void;
}) {
  const { t } = useTranslation();

  return (
    <div
      style={{
        border: '1px solid var(--ros-border)',
        borderRadius: 12,
        padding: 12,
        marginBottom: 14,
        display: 'grid',
        gap: 10,
      }}
    >
      <strong style={{ fontSize: 13 }}>{t('backup.schedule')}</strong>
      <div className="ros-row" style={{ gap: 10, flexWrap: 'wrap', alignItems: 'flex-end' }}>
        <label className="ros-field" style={{ minWidth: 150 }}>
          <span className="ros-label">{t('backup.scheduleEnabled')}</span>
          <Select value={enabled ? 'yes' : 'no'} onChange={(e) => onToggle(e.target.value === 'yes')}>
            <option value="no">{t('backup.off')}</option>
            <option value="yes">{t('backup.on')}</option>
          </Select>
        </label>
        <label className="ros-field" style={{ maxWidth: 130 }}>
          <span className="ros-label">{t('backup.intervalHours')}</span>
          <Input
            inputMode="numeric"
            value={intervalHours}
            onChange={(e) => onIntervalChange(e.target.value)}
          />
        </label>
        <label className="ros-field" style={{ maxWidth: 130 }}>
          <span className="ros-label">{t('backup.retentionCount')}</span>
          <Input
            inputMode="numeric"
            value={retentionCount}
            onChange={(e) => onRetentionCountChange(e.target.value)}
          />
        </label>
        <label className="ros-field" style={{ maxWidth: 130 }}>
          <span className="ros-label">{t('backup.retentionDays')}</span>
          <Input
            inputMode="numeric"
            value={retentionDays}
            onChange={(e) => onRetentionDaysChange(e.target.value)}
          />
        </label>
        <Button disabled={busy} onClick={onSave}>
          {t('app.save')}
        </Button>
      </div>
      <div className="ros-muted" style={{ fontSize: 12 }}>
        {t('backup.lastRun')}:{' '}
        {schedule.last_run_at ? new Date(schedule.last_run_at).toLocaleString() : t('backup.never')}
        {schedule.last_run_status ? ` (${schedule.last_run_status})` : ''}
        {' · '}
        {t('backup.nextRun')}:{' '}
        {schedule.next_run_at ? new Date(schedule.next_run_at).toLocaleString() : '—'}
      </div>
    </div>
  );
}
