/**
 * Backup lifecycle: create/download/delete archives, configure the schedule
 * and retention, copy to extra destinations, and prove an archive restores.
 *
 * The card owns the state and the writes; the schedule form, the destinations
 * list and the drill history are presentational sections of their own.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  ArchiveRestore,
  DatabaseBackup,
  Download,
  HardDrive,
  ShieldCheck,
  Trash2,
} from 'lucide-react';
import { api } from '@ros/api-client';
import type {
  BackupDestination,
  BackupRecord,
  BackupSchedule,
  PitrStatus,
  RestoreDrill,
} from '@ros/types';
import { Badge, Button, Card, ConfirmDialog, useToast } from '@ros/ui';
import { errorText } from '../format';
import { BackupDestinations } from './BackupDestinations';
import { BackupDrills } from './BackupDrills';
import { RestoreBackupDialog } from './RestoreBackupDialog';
import { BackupScheduleForm } from './BackupScheduleForm';

export function BackupCard() {
  const { t } = useTranslation();
  const toast = useToast();
  const [backups, setBackups] = useState<BackupRecord[]>([]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [schedule, setSchedule] = useState<BackupSchedule | null>(null);
  const [destinations, setDestinations] = useState<BackupDestination[]>([]);
  const [drills, setDrills] = useState<RestoreDrill[]>([]);
  const [pitr, setPitr] = useState<PitrStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [verifying, setVerifying] = useState<string | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<BackupRecord | null>(null);
  // Guided live restore (C1): reason-gated like an invoice cancellation.
  const [restoreTarget, setRestoreTarget] = useState<BackupRecord | null>(null);
  const [restoreReason, setRestoreReason] = useState('');
  const [restoring, setRestoring] = useState(false);
  // Schedule form
  const [enabled, setEnabled] = useState(false);
  const [intervalHours, setIntervalHours] = useState('24');
  const [retentionCount, setRetentionCount] = useState('14');
  const [retentionDays, setRetentionDays] = useState('0');
  // Destination form
  const [destLabel, setDestLabel] = useState('');
  const [destPath, setDestPath] = useState('');

  const load = useCallback(async () => {
    try {
      const [list, sched, dests, drillList, pitrStatus] = await Promise.all([
        api.get<{ items: BackupRecord[] }>('/system/backups?page_size=50'),
        api.get<BackupSchedule>('/system/backups/schedule'),
        api.get<{ items: BackupDestination[] }>('/system/backups/destinations'),
        api.get<{ items: RestoreDrill[] }>('/system/backups/drills'),
        api.get<PitrStatus>('/system/backups/pitr'),
      ]);
      setBackups(list.items);
      setSchedule(sched);
      setDestinations(dests.items);
      setDrills(drillList.items);
      setPitr(pitrStatus);
      setEnabled(sched.schedule_enabled);
      setIntervalHours(String(sched.interval_hours));
      setRetentionCount(String(sched.retention_count));
      setRetentionDays(String(sched.retention_days));
      setLoadError(null);
    } catch (e) {
      // "No backups" and "could not load backups" must never look the same.
      setLoadError(errorText(e, t('errors.network')));
    }
  }, [t]);

  useEffect(() => {
    void load();
  }, [load]);

  const create = async () => {
    setBusy(true);
    try {
      await api.post('/system/backups', { kind: 'manual' });
      toast(t('backup.created') + ' ✓', 'success');
      await load();
    } catch (e) {
      toast(errorText(e, t('errors.network')), 'error');
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!deleteTarget) return;
    setBusy(true);
    try {
      await api.delete(`/system/backups/${deleteTarget.id}`);
      setDeleteTarget(null);
      await load();
    } catch (e) {
      toast(errorText(e, t('errors.network')), 'error');
    } finally {
      setBusy(false);
    }
  };

  const saveSchedule = async () => {
    setBusy(true);
    try {
      await api.put('/system/backups/schedule', {
        schedule_enabled: enabled,
        interval_hours: Number(intervalHours),
        retention_count: Number(retentionCount),
        retention_days: Number(retentionDays),
      });
      toast(t('backup.scheduleSaved'), 'success');
      await load();
    } catch (e) {
      toast(errorText(e, t('errors.network')), 'error');
    } finally {
      setBusy(false);
    }
  };

  const addDestination = async () => {
    if (!destLabel.trim() || !destPath.trim()) return;
    setBusy(true);
    try {
      await api.post('/system/backups/destinations', {
        label: destLabel.trim(),
        path: destPath.trim(),
      });
      setDestLabel('');
      setDestPath('');
      toast(t('backup.destAdded'), 'success');
      await load();
    } catch (e) {
      toast(errorText(e, t('errors.network')), 'error');
    } finally {
      setBusy(false);
    }
  };

  const removeDestination = async (id: string) => {
    setBusy(true);
    try {
      await api.delete(`/system/backups/destinations/${id}`);
      await load();
    } catch (e) {
      toast(errorText(e, t('errors.network')), 'error');
    } finally {
      setBusy(false);
    }
  };

  const verifyRestore = async (backup: BackupRecord) => {
    setVerifying(backup.id);
    try {
      const drill = await api.post<RestoreDrill>(
        `/system/backups/${backup.id}/verify-restore`,
        { notes: 'Admin console drill' },
      );
      toast(
        drill.status === 'passed' ? t('backup.verifyPassed') : t('backup.verifyFailed'),
        drill.status === 'passed' ? 'success' : 'error',
      );
      await load();
    } catch (e) {
      // 409 = psql/createdb unavailable: surface the reason, do not pretend.
      toast(errorText(e, t('errors.network')), 'error');
    } finally {
      setVerifying(null);
    }
  };

  const restoreLive = async () => {
    if (!restoreTarget) return;
    setRestoring(true);
    try {
      const result = await api.post<{ restart_required: boolean }>(
        `/system/backups/${restoreTarget.id}/restore`,
        { reason: restoreReason.trim() },
      );
      setRestoreTarget(null);
      setRestoreReason('');
      toast(
        result.restart_required ? t('backup.restoreDone') : t('backup.created'),
        'success',
      );
      await load();
    } catch (e) {
      // Refusals (checksum mismatch, failed validation, swap rollback) all
      // arrive as errors whose text explains what happened.
      toast(errorText(e, t('errors.network')), 'error');
    } finally {
      setRestoring(false);
    }
  };

  return (
    <Card
      title={t('backup.title')}
      actions={
        <Button variant="primary" disabled={busy} onClick={() => void create()}>
          <DatabaseBackup size={14} style={{ marginInlineEnd: 6 }} />
          {t('backup.create')}
        </Button>
      }
      className="ros-anim-in"
    >
      <p style={{ color: 'var(--ros-text-muted)', fontSize: 12.5, marginTop: 0 }}>
        {t('backup.restoreNote')}
        {/* Operational alert: the newest archive failing is exactly what an
            operator must not miss (backups degrade silently otherwise). */}
        {backups.length > 0 && backups[0].status !== 'completed' && (
          <div
            role="alert"
            style={{
              margin: '10px 0 4px',
              padding: '10px 12px',
              borderRadius: 10,
              border: '1px solid var(--ros-danger)',
              background: 'var(--ros-danger-soft)',
              color: 'var(--ros-danger)',
              fontSize: 12.5,
            }}
          >
            ⚠ {t('backup.failedBanner')} — {backups[0].filename}
          </div>
        )}
      </p>

      {/* P9: destination copies are age-encrypted when the server was given a
          passphrase (ROS_BACKUP_COPY_PASSPHRASE). Losing it loses those
          archives — the warning ships with the badge on purpose. */}
      {schedule?.copy_encrypted && (
        <div
          style={{
            margin: '10px 0 4px',
            padding: '10px 12px',
            borderRadius: 10,
            border: '1px solid var(--ros-warning)',
            background: 'var(--ros-warning-soft)',
            fontSize: 12.5,
          }}
        >
          🔒 {t('backup.encryptionOn')} — {t('backup.encryptionWarning')}
        </div>
      )}

      {schedule && (
        <BackupScheduleForm
          schedule={schedule}
          enabled={enabled}
          intervalHours={intervalHours}
          retentionCount={retentionCount}
          retentionDays={retentionDays}
          busy={busy}
          onToggle={setEnabled}
          onIntervalChange={setIntervalHours}
          onRetentionCountChange={setRetentionCount}
          onRetentionDaysChange={setRetentionDays}
          onSave={() => void saveSchedule()}
        />
      )}

      {loadError && (
        <div style={{ color: 'var(--ros-danger)', fontSize: 12.5, marginBottom: 8 }}>{loadError}</div>
      )}

      {backups.length === 0 ? (
        <div style={{ color: 'var(--ros-text-muted)' }}>{loadError ? '—' : t('backup.empty')}</div>
      ) : (
        backups.map((b) => (
          <div
            key={b.id}
            className="ros-row ros-row--spread"
            style={{ padding: '9px 0', borderBottom: '1px solid var(--ros-border)', gap: 10, flexWrap: 'wrap' }}
          >
            <div style={{ minWidth: 200 }}>
              <strong style={{ fontSize: 13 }}>{b.filename}</strong>
              <div className="ros-muted ros-num" style={{ fontSize: 12 }}>
                {(b.size_bytes / 1024).toFixed(1)} KB · {b.duration_ms} ms ·{' '}
                {new Date(b.created_at).toLocaleString()}
                {b.created_by_name ? ` · ${b.created_by_name}` : ''}
              </div>
              {b.copies && b.copies.length > 0 && (
                <div className="ros-row" style={{ gap: 5, marginTop: 4, flexWrap: 'wrap' }}>
                  {b.copies.map((c) => (
                    <Badge key={c.destination_id} tone={c.status === 'copied' ? 'success' : 'danger'}>
                      <HardDrive size={11} style={{ marginInlineEnd: 4 }} />
                      {c.label}
                    </Badge>
                  ))}
                </div>
              )}
            </div>
            <div className="ros-row" style={{ gap: 6 }}>
              <Badge tone={b.status === 'completed' ? 'success' : 'danger'}>
                {b.status === 'completed' ? '✓' : '✕'}
              </Badge>
              {b.status === 'completed' && (
                <>
                  <Button
                    size="sm"
                    disabled={verifying === b.id}
                    onClick={() => void verifyRestore(b)}
                    title={t('backup.verify')}
                  >
                    <ShieldCheck size={13} style={{ marginInlineEnd: 4 }} />
                    {verifying === b.id ? t('backup.verifying') : t('backup.verify')}
                  </Button>
                  <Button
                    className="ros-btn--sm"
                    title={t('backup.restore')}
                    aria-label={t('backup.restore')}
                    onClick={() => {
                      setRestoreReason('');
                      setRestoreTarget(b);
                    }}
                  >
                    <ArchiveRestore size={13} />
                  </Button>
                  <Button
                    className="ros-btn--sm"
                    title={b.filename}
                    onClick={() => {
                      // A plain href has no Authorization header: use the
                      // authenticated download helper instead.
                      void api
                        .download(`/system/backups/${b.id}/download`, b.filename)
                        .catch((e) => toast(errorText(e, t('errors.network')), 'error'));
                    }}
                  >
                    <Download size={13} />
                  </Button>
                </>
              )}
              <Button className="ros-btn--sm ros-btn--danger" onClick={() => setDeleteTarget(b)}>
                <Trash2 size={13} />
              </Button>
            </div>
          </div>
        ))
      )}

      <BackupDestinations
        destinations={destinations}
        label={destLabel}
        path={destPath}
        busy={busy}
        onLabelChange={setDestLabel}
        onPathChange={setDestPath}
        onAdd={() => void addDestination()}
        onRemove={(id) => void removeDestination(id)}
      />

      <BackupDrills drills={drills} pitr={pitr} />

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title={t('backup.delete')}
        message={t('backup.confirmDelete')}
        danger
        confirmLabel={t('backup.delete')}
        onConfirm={() => void remove()}
        onCancel={() => setDeleteTarget(null)}
      />

      <RestoreBackupDialog
        target={restoreTarget}
        reason={restoreReason}
        busy={restoring}
        onReason={setRestoreReason}
        onConfirm={() => void restoreLive()}
        onClose={() => setRestoreTarget(null)}
      />
    </Card>
  );
}
