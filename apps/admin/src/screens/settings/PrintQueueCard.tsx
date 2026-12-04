/** Print spool with the two operator actions: retry and cancel. */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { PrintJob } from '@ros/types';
import { Button, Card, useToast } from '@ros/ui';

export function PrintQueueCard() {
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
  const canRetry = (status: string) => ['failed', 'retrying', 'cancelled'].includes(status);
  const canCancel = (status: string) => ['pending', 'failed', 'retrying'].includes(status);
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
        <p className="ros-muted" style={{ fontSize: 12.5 }}>
          {error}
        </p>
      ) : jobs.length === 0 ? (
        <p className="ros-muted" style={{ fontSize: 12.5 }}>
          {t('printing.empty')}
        </p>
      ) : (
        jobs.map((job) => (
          <div
            key={job.id}
            className="ros-row ros-row--spread"
            style={{ padding: '7px 0', borderBottom: '1px solid var(--ros-border)', fontSize: 12.5, gap: 8 }}
          >
            <span>
              {job.kind} · {statusLabel(job.status)} · {new Date(job.created_at).toLocaleTimeString()}
            </span>
            <span style={{ display: 'flex', gap: 6 }}>
              {canRetry(job.status) && (
                <Button size="sm" disabled={busyId === job.id} onClick={() => void act(job.id, 'retry')}>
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
