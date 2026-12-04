/**
 * Restaurant settings (system.configuration) and — Phase 9 — the operational
 * side of the system: backup schedule, retention, extra destinations, verified
 * restore drills, PITR readiness and live server metrics.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  DatabaseBackup,
  Download,
  HardDrive,
  Plus,
  ShieldCheck,
  Trash2,
  Warehouse as WarehouseIcon,
} from 'lucide-react';
import { api, ApiClientError } from '@ros/api-client';
import { setLanguage, type Language } from '@ros/i18n';
import type {
  BackupDestination,
  BackupRecord,
  BackupSchedule,
  PitrStatus,
  PrintJob,
  RestoreDrill,
  Warehouse,
} from '@ros/types';
import {
  Badge,
  Button,
  Card,
  ConfirmDialog,
  ErrorState,
  Field,
  Input,
  LanguageSwitcher,
  Select,
  useToast,
} from '@ros/ui';

interface Settings {
  restaurant_name: string;
  base_currency_code: string;
  timezone: string;
  tax_rate: string;
  tax_inclusive: boolean;
  locale: string;
}

interface Metrics {
  database_size_bytes?: number;
  database_connections?: number;
  active_sessions?: number;
  ws_connections?: number;
  uptime_secs?: number;
  database_latency_ms?: number;
  version?: string;
  users?: number;
  open_orders?: number;
  schema_version?: number;
  host?: {
    cpu_cores: number | null;
    cpu_percent: number | null;
    load_average: { one: number; five: number; fifteen: number } | null;
    memory_total_bytes: number | null;
    memory_available_bytes: number | null;
    memory_used_percent: number | null;
    disk: { mount: string; total_bytes: number; free_bytes: number; used_percent: number } | null;
    platform?: string;
  };
  devices?: { authorized: number; pending: number; stale: number };
  print_jobs?: { pending: number; failed: number };
  ledger?: { entries: number; locked_periods: number };
  backups?: {
    completed: number;
    last_at: string | null;
    total_bytes: number;
    schedule_enabled: boolean;
    interval_hours: number;
    next_run_at: string | null;
  };
}

function formatBytes(bytes: number | undefined): string {
  if (!bytes || bytes < 1) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(value >= 100 || unit === 0 ? 0 : 1)} ${units[unit]}`;
}

function errorText(e: unknown, fallback: string): string {
  return e instanceof ApiClientError ? e.message : fallback;
}

/**
 * Backup lifecycle: create/download/delete archives, configure the schedule and
 * retention, copy to extra destinations, and prove an archive restores.
 */
function BackupCard() {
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

      {schedule && (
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
              <Select value={enabled ? 'yes' : 'no'} onChange={(e) => setEnabled(e.target.value === 'yes')}>
                <option value="no">{t('backup.off')}</option>
                <option value="yes">{t('backup.on')}</option>
              </Select>
            </label>
            <label className="ros-field" style={{ maxWidth: 130 }}>
              <span className="ros-label">{t('backup.intervalHours')}</span>
              <Input inputMode="numeric" value={intervalHours} onChange={(e) => setIntervalHours(e.target.value)} />
            </label>
            <label className="ros-field" style={{ maxWidth: 130 }}>
              <span className="ros-label">{t('backup.retentionCount')}</span>
              <Input inputMode="numeric" value={retentionCount} onChange={(e) => setRetentionCount(e.target.value)} />
            </label>
            <label className="ros-field" style={{ maxWidth: 130 }}>
              <span className="ros-label">{t('backup.retentionDays')}</span>
              <Input inputMode="numeric" value={retentionDays} onChange={(e) => setRetentionDays(e.target.value)} />
            </label>
            <Button disabled={busy} onClick={() => void saveSchedule()}>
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
      )}

      {loadError && (
        <div style={{ color: 'var(--ros-danger)', fontSize: 12.5, marginBottom: 8 }}>
          {loadError}
        </div>
      )}

      {backups.length === 0 ? (
        <div style={{ color: 'var(--ros-text-muted)' }}>
          {loadError ? '—' : t('backup.empty')}
        </div>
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
              <div className="ros-muted" style={{ fontSize: 11.5, direction: 'ltr' }}>{d.path}</div>
              {d.last_error && <div style={{ color: 'var(--ros-danger)', fontSize: 11.5 }}>{d.last_error}</div>}
            </div>
            <Button className="ros-btn--sm ros-btn--danger" onClick={() => void removeDestination(d.id)}>
              <Trash2 size={12} />
            </Button>
          </div>
        ))}
        <div className="ros-row" style={{ gap: 8, marginTop: 8, flexWrap: 'wrap', alignItems: 'flex-end' }}>
          <label className="ros-field" style={{ maxWidth: 150 }}>
            <span className="ros-label">{t('backup.destinationLabel')}</span>
            <Input value={destLabel} onChange={(e) => setDestLabel(e.target.value)} placeholder="USB" />
          </label>
          <label className="ros-field" style={{ flex: 1, minWidth: 220 }}>
            <span className="ros-label">{t('backup.destinationPath')}</span>
            <Input
              value={destPath}
              onChange={(e) => setDestPath(e.target.value)}
              placeholder="/Volumes/BACKUP/restaurant-os"
              style={{ direction: 'ltr' }}
            />
          </label>
          <Button disabled={busy || !destLabel.trim() || !destPath.trim()} onClick={() => void addDestination()}>
            <Plus size={13} style={{ marginInlineEnd: 5 }} />
            {t('backup.addDestination')}
          </Button>
        </div>
      </div>

      <div style={{ marginTop: 16 }}>
        <strong style={{ fontSize: 13 }}>{t('backup.drills')}</strong>
        <p className="ros-muted" style={{ fontSize: 12, margin: '4px 0 8px' }}>
          {t('backup.drillsNote')}
        </p>
        {drills.length === 0 ? (
          <div className="ros-muted" style={{ fontSize: 12 }}>{t('backup.noDrills')}</div>
        ) : (
          drills.slice(0, 5).map((d) => (
            <div key={d.id} className="ros-row ros-row--spread" style={{ padding: '6px 0', fontSize: 12 }}>
              <div>
                <Badge tone={d.status === 'passed' ? 'success' : 'danger'}>{d.status}</Badge>{' '}
                <span className="ros-num">
                  {d.tables_checked} {t('backup.tables')} · {d.rows_checked} {t('backup.rows')} · {d.duration_ms} ms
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
            <div className="ros-muted" style={{ marginTop: 4, fontSize: 11.5 }}>{pitr.note}</div>
          </div>
        )}
      </div>

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title={t('backup.delete')}
        message={t('backup.confirmDelete')}
        danger
        confirmLabel={t('backup.delete')}
        onConfirm={() => void remove()}
        onCancel={() => setDeleteTarget(null)}
      />
    </Card>
  );
}

/** Live server numbers from /system/metrics — display only (never computed). */
function SystemStatusCard() {
  const { t } = useTranslation();
  const [metrics, setMetrics] = useState<Metrics | null>(null);

  useEffect(() => {
    let cancelled = false;
    api
      .get<Metrics>('/system/metrics')
      .then((m) => {
        if (!cancelled) setMetrics(m);
      })
      .catch(() => {
        /* metrics need users.view; hidden silently otherwise */
      });
    return () => {
      cancelled = true;
    };
  }, []);

  if (!metrics) return null;

  const row = (label: string, value: string | number) => (
    <div
      key={label}
      className="ros-row ros-row--spread"
      style={{ padding: '7px 0', borderBottom: '1px solid var(--ros-border)', fontSize: 12.5 }}
    >
      <span className="ros-muted">{label}</span>
      <strong className="ros-num">{value}</strong>
    </div>
  );

  return (
    <Card title={t('monitor.title')} className="ros-anim-in">
      {row(
        t('monitor.cpu'),
        metrics.host?.cpu_percent != null
          ? `${metrics.host.cpu_percent}% · ${metrics.host.cpu_cores ?? '—'} ${t('monitor.cores')}`
          : t('monitor.notAvailable'),
      )}
      {row(
        t('monitor.memory'),
        metrics.host?.memory_total_bytes != null
          ? `${formatBytes((metrics.host.memory_total_bytes ?? 0) - (metrics.host.memory_available_bytes ?? 0))} / ${formatBytes(metrics.host.memory_total_bytes)} · ${metrics.host.memory_used_percent ?? 0}%`
          : t('monitor.notAvailable'),
      )}
      {row(
        t('monitor.disk'),
        metrics.host?.disk
          ? `${formatBytes(metrics.host.disk.free_bytes)} ${t('monitor.free')} / ${formatBytes(metrics.host.disk.total_bytes)} · ${metrics.host.disk.used_percent}%`
          : t('monitor.notAvailable'),
      )}
      {row(
        t('monitor.devices'),
        `${metrics.devices?.authorized ?? 0} · ${t('monitor.pendingDevices')} ${metrics.devices?.pending ?? 0} · ${t('monitor.staleDevices')} ${metrics.devices?.stale ?? 0}`,
      )}
      {row(t('monitor.database'), `${formatBytes(metrics.database_size_bytes)} · v${metrics.schema_version ?? '—'}`)}
      {row(t('monitor.connections'), metrics.database_connections ?? 0)}
      {row(t('monitor.sessions'), metrics.active_sessions ?? 0)}
      {row(t('monitor.wsConnections'), metrics.ws_connections ?? 0)}
      {row(
        t('monitor.server'),
        `v${metrics.version ?? '—'} · ${Math.floor((metrics.uptime_secs ?? 0) / 3600)}h · ${metrics.database_latency_ms ?? 0}ms`,
      )}
      {row(t('monitor.openOrders'), metrics.open_orders ?? 0)}
      {row(
        t('monitor.printQueue'),
        `${metrics.print_jobs?.pending ?? 0} · ${t('monitor.failed')} ${metrics.print_jobs?.failed ?? 0}`,
      )}
      {row(t('monitor.backups'), `${metrics.backups?.completed ?? 0} · ${formatBytes(metrics.backups?.total_bytes)}`)}
      {row(t('monitor.ledger'), `${metrics.ledger?.entries ?? 0} · ${metrics.ledger?.locked_periods ?? 0} ${t('monitor.locked')}`)}
      {row(
        t('monitor.nextBackup'),
        metrics.backups?.next_run_at ? new Date(metrics.backups.next_run_at).toLocaleString() : t('backup.off'),
      )}
    </Card>
  );
}

/** Print spool with the two operator actions: retry and cancel. */
function PrintQueueCard() {
  const { t } = useTranslation();
  const toast = useToast();
  const [jobs, setJobs] = useState<PrintJob[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const data = await api.get<{ items: PrintJob[] }>('/print/jobs?page_size=10');
      setJobs(data.items);
      setError(null);
    } catch (e) {
      // Distinguish "cannot load" from "nothing queued".
      setError(e instanceof ApiClientError ? e.message : t('errors.network'));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const act = async (id: string, action: 'retry' | 'cancel') => {
    setBusyId(id);
    try {
      await api.post(`/print/jobs/${id}/${action}`, {});
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusyId(null);
    }
  };

  // A job can be retried once it stopped moving, and cancelled until it has
  // actually reached the printer.
  const canRetry = (status: string) =>
    ['failed', 'retrying', 'cancelled'].includes(status);
  const canCancel = (status: string) =>
    ['pending', 'failed', 'retrying'].includes(status);
  const statusLabel = (status: string) =>
    (
      {
        pending: t('printing.pending'),
        sent: t('printing.sent'),
        printed: t('printing.printed'),
        failed: t('printing.failed'),
        retrying: t('printing.retrying'),
        cancelled: t('printing.cancelled'),
      } as Record<string, string>
    )[status] ?? status;

  return (
    <Card title={t('printing.jobs')} className="ros-anim-in">
      {error ? (
        <p className="ros-muted" style={{ fontSize: 12.5 }}>{error}</p>
      ) : jobs.length === 0 ? (
        <p className="ros-muted" style={{ fontSize: 12.5 }}>{t('printing.empty')}</p>
      ) : (
        jobs.map((job) => (
          <div
            key={job.id}
            className="ros-row ros-row--spread"
            style={{ padding: '7px 0', borderBottom: '1px solid var(--ros-border)', fontSize: 12.5, gap: 8 }}
          >
            <span>
              {job.kind} · {statusLabel(job.status)} ·{' '}
              {new Date(job.created_at).toLocaleTimeString()}
            </span>
            <span style={{ display: 'flex', gap: 6 }}>
              {canRetry(job.status) && (
                <Button
                  size="sm"
                  disabled={busyId === job.id}
                  onClick={() => void act(job.id, 'retry')}
                >
                  {t('printing.retry')}
                </Button>
              )}
              {canCancel(job.status) && (
                <Button
                  size="sm"
                  variant="danger"
                  disabled={busyId === job.id}
                  onClick={() => void act(job.id, 'cancel')}
                >
                  {t('printing.cancel')}
                </Button>
              )}
            </span>
          </div>
        ))
      )}
    </Card>
  );
}

/**
 * Warehouses (migration 0012): the physical stores stock is tracked in.
 * `MAIN` is the single default; new warehouses are created here with
 * `inventory.manage` (the server enforces the permission and the unique code).
 */
function WarehouseCard() {
  const { t } = useTranslation();
  const toast = useToast();
  const [rows, setRows] = useState<Warehouse[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [code, setCode] = useState('');
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const data = await api.get<{ items: Warehouse[] }>('/warehouses');
      setRows(data.items);
      setError(null);
    } catch (e) {
      setError(e instanceof ApiClientError ? e.message : t('errors.network'));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const add = async () => {
    setBusy(true);
    try {
      await api.post<Warehouse>('/warehouses', { code: code.trim(), name: name.trim() });
      setCode('');
      setName('');
      toast(t('warehouses.added'), 'success');
      await load();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card title={t('warehouses.title')} className="ros-anim-in">
      {error ? (
        <p className="ros-muted" style={{ fontSize: 12.5 }}>{error}</p>
      ) : !rows ? null : rows.length === 0 ? (
        <p className="ros-muted" style={{ fontSize: 12.5 }}>{t('warehouses.empty')}</p>
      ) : (
        rows.map((w) => (
          <div
            key={w.id}
            className="ros-row ros-row--spread"
            style={{ padding: '7px 0', borderBottom: '1px solid var(--ros-border)', fontSize: 12.5, gap: 8 }}
          >
            <span style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <WarehouseIcon size={14} />
              {w.code} · {w.name}
              {w.is_default && ` · ${t('warehouses.defaultWarehouse')}`}
            </span>
            <Badge>
              {w.item_count} {t('warehouses.items')}
            </Badge>
          </div>
        ))
      )}
      <div
        style={{ display: 'grid', gridTemplateColumns: '1fr 2fr auto', gap: 8, marginTop: 12 }}
      >
        <Input
          placeholder={t('warehouses.code')}
          value={code}
          onChange={(e) => setCode(e.target.value)}
        />
        <Input
          placeholder={t('warehouses.name')}
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <Button
          variant="primary"
          disabled={busy || !code.trim() || !name.trim()}
          onClick={() => void add()}
        >
          <Plus size={14} /> {t('warehouses.add')}
        </Button>
      </div>
      <p className="ros-muted" style={{ fontSize: 12, marginTop: 8 }}>
        {t('warehouses.subtitle')}
      </p>
    </Card>
  );
}

export function SettingsScreen({ onChanged }: { onChanged: () => void }) {
  const { t, i18n } = useTranslation();
  const toast = useToast();
  const [form, setForm] = useState<Settings | null>(null);
  const [busy, setBusy] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      // Real persisted settings, not a placeholder form.
      const settings = await api.get<Settings>('/system/settings');
      setForm(settings);
      setLoadError(null);
    } catch (e) {
      // A blank screen tells the operator nothing: keep the error visible.
      setLoadError(e instanceof ApiClientError ? e.message : t('errors.network'));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const save = async () => {
    if (!form) return;
    setBusy(true);
    try {
      const saved = await api.put<Settings>('/system/settings', form);
      setForm(saved);
      toast(t('app.save') + ' ✓', 'success');
      onChanged();
    } catch (e) {
      toast(e instanceof ApiClientError ? e.message : t('errors.network'), 'error');
    } finally {
      setBusy(false);
    }
  };

  if (!form) {
    return loadError ? (
      <div style={{ maxWidth: 720 }}>
        <ErrorState message={loadError} onRetry={() => void load()} retryLabel={t('app.retry')} />
      </div>
    ) : null;
  }

  return (
    <div style={{ maxWidth: 720 }}>
      <h2 style={{ marginTop: 0 }}>{t('nav.settings')}</h2>
      <Card>
        <Field label={t('settings.language')}>
          <LanguageSwitcher
            value={i18n.language}
            onChange={(lang: Language) => {
              setLanguage(i18n, lang);
              onChanged();
            }}
          />
        </Field>
        <Field label={t('settings.restaurantName')}>
          <Input value={form.restaurant_name} onChange={(e) => setForm({ ...form, restaurant_name: e.target.value })} />
        </Field>
        <Field label={t('settings.baseCurrency')}>
          <Select value={form.base_currency_code} onChange={(e) => setForm({ ...form, base_currency_code: e.target.value })}>
            {['SAR', 'AED', 'EGP', 'MAD', 'DZD', 'TND', 'KWD', 'QAR', 'EUR', 'USD'].map((c) => (
              <option key={c} value={c}>{c}</option>
            ))}
          </Select>
        </Field>
        <Field label={t('settings.timezone')}>
          <Input value={form.timezone} onChange={(e) => setForm({ ...form, timezone: e.target.value })} />
        </Field>
        <Field label={t('settings.taxRate')}>
          <Input inputMode="decimal" value={form.tax_rate} onChange={(e) => setForm({ ...form, tax_rate: e.target.value })} />
        </Field>
        <Field label={t('settings.pricesIncludeTax')}>
          <Select
            value={form.tax_inclusive ? 'yes' : 'no'}
            onChange={(e) => setForm({ ...form, tax_inclusive: e.target.value === 'yes' })}
          >
            <option value="no">{t('settings.exclusive')}</option>
            <option value="yes">{t('settings.inclusive')}</option>
          </Select>
        </Field>
        <Button variant="primary" style={{ width: '100%' }} disabled={busy} onClick={() => void save()}>
          {t('app.save')}
        </Button>
        <p style={{ color: 'var(--ros-text-muted)', fontSize: 12, marginTop: 12 }}>
          {t('settings.phaseNote')}
        </p>
      </Card>

      <div style={{ marginTop: 16 }}>
        <BackupCard />
      </div>
      <div style={{ marginTop: 16 }}>
        <SystemStatusCard />
      </div>
      <div style={{ marginTop: 16 }}>
        <PrintQueueCard />
      </div>
      <div style={{ marginTop: 16 }}>
        <WarehouseCard />
      </div>
    </div>
  );
}
