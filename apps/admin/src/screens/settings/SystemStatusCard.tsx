/** Live server numbers from /system/metrics — display only (never computed). */
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api } from '@ros/api-client';
import type { Metrics } from '@ros/types';
import { Card } from '@ros/ui';
import { formatBytes } from './format';

export function SystemStatusCard() {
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
      {row(
        t('monitor.database'),
        `${formatBytes(metrics.database_size_bytes)} · v${metrics.schema_version ?? '—'}`,
      )}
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
      {row(
        t('monitor.backups'),
        `${metrics.backups?.completed ?? 0} · ${formatBytes(metrics.backups?.total_bytes)}`,
      )}
      {row(
        t('monitor.ledger'),
        `${metrics.ledger?.entries ?? 0} · ${metrics.ledger?.locked_periods ?? 0} ${t('monitor.locked')}`,
      )}
      {row(
        t('monitor.nextBackup'),
        metrics.backups?.next_run_at
          ? new Date(metrics.backups.next_run_at).toLocaleString()
          : t('backup.off'),
      )}
    </Card>
  );
}
