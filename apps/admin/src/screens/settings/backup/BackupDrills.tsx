/**
 * Restore-drill history and PITR readiness. Display only: the drill itself is
 * started from the archive row in the backup card, and PITR readiness is what
 * PostgreSQL reports (an unexercised install never looks green here).
 */
import { useTranslation } from 'react-i18next';
import type { PitrStatus, RestoreDrill } from '@ros/types';
import { Badge } from '@ros/ui';

export function BackupDrills({ drills, pitr }: { drills: RestoreDrill[]; pitr: PitrStatus | null }) {
  const { t } = useTranslation();

  return (
    <div style={{ marginTop: 16 }}>
      <strong style={{ fontSize: 13 }}>{t('backup.drills')}</strong>
      <p className="ros-muted" style={{ fontSize: 12, margin: '4px 0 8px' }}>
        {t('backup.drillsNote')}
      </p>
      {drills.length === 0 ? (
        <div className="ros-muted" style={{ fontSize: 12 }}>
          {t('backup.noDrills')}
        </div>
      ) : (
        drills.slice(0, 5).map((d) => (
          <div key={d.id} className="ros-row ros-row--spread" style={{ padding: '6px 0', fontSize: 12 }}>
            <div>
              <Badge tone={d.status === 'passed' ? 'success' : 'danger'}>{d.status}</Badge>{' '}
              <span className="ros-num">
                {d.tables_checked} {t('backup.tables')} · {d.rows_checked} {t('backup.rows')} ·{' '}
                {d.duration_ms} ms
              </span>
              {d.error && <div style={{ color: 'var(--ros-danger)' }}>{d.error}</div>}
            </div>
            <span className="ros-muted ros-num" style={{ fontSize: 11.5 }}>
              {new Date(d.created_at).toLocaleString()}
            </span>
          </div>
        ))
      )}
      {pitr && (
        <div style={{ marginTop: 10, fontSize: 12 }}>
          <Badge tone={pitr.pitr_ready ? 'success' : 'warning'}>
            {pitr.pitr_ready ? t('backup.pitrReady') : t('backup.pitrNotReady')}
          </Badge>{' '}
          <span className="ros-muted">
            {t('backup.archiveMode')}: {pitr.archive_mode} · {t('backup.passedDrills')}:{' '}
            {pitr.restore_drills.passed}
          </span>
          <div className="ros-muted" style={{ marginTop: 4, fontSize: 11.5 }}>
            {pitr.note}
          </div>
        </div>
      )}
    </div>
  );
}
