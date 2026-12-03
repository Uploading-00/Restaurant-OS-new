/**
 * Audit log viewer (system.logs): searchable by action prefix and user,
 * paginated server-side (spec 14.2).
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { AuditLogEntry } from '@ros/types';
import { Badge, Button, Card, DataTable, ErrorState, Input, Spinner } from '@ros/ui';
import { formatDateTime } from '@ros/i18n';

export function AuditScreen() {
  const { t, i18n } = useTranslation();
  const [entries, setEntries] = useState<AuditLogEntry[]>([]);
  const [action, setAction] = useState('');
  // The filter actually applied to the rows on screen; typing must not
  // silently change the meaning of the page counter.
  const [applied, setApplied] = useState('');
  const [page, setPage] = useState(1);
  const [total, setTotal] = useState(0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(
    async (p: number, prefix: string) => {
      setLoading(true);
      try {
        const params = new URLSearchParams({ page: String(p), page_size: '30' });
        if (prefix) params.set('action', prefix);
        const data = await api.get<{ items: AuditLogEntry[]; total: number; page: number }>(`/audit-logs?${params}`);
        setEntries(data.items);
        setTotal(data.total);
        setPage(data.page);
        setError(null);
      } catch (e) {
        setError(e instanceof ApiClientError ? e.message : t('errors.network'));
      } finally {
        setLoading(false);
      }
    },
    [t],
  );

  useEffect(() => {
    void load(page, applied);
  }, [load, page, applied]);

  const tone = (a: string) =>
    a.startsWith('security.') ? 'danger' : a.startsWith('payment.') || a.startsWith('invoice.') ? 'warning' : a.startsWith('auth.') ? 'primary' : 'default';

  const pages = Math.max(1, Math.ceil(total / 30));

  return (
    <div>
      <div className="ros-row ros-row--spread" style={{ marginBottom: 14 }}>
        <h2 style={{ margin: 0 }}>{t('nav.audit')}</h2>
        <div className="ros-row">
          <Input placeholder="order. / auth. / security." value={action} onChange={(e) => setAction(e.target.value)} style={{ width: 220 }} />
          <Button
            className="ros-btn--sm"
            onClick={() => {
              setPage(1);
              setApplied(action.trim());
              if (page === 1) void load(1, action.trim());
            }}
          >
            {t('app.search')}
          </Button>
        </div>
      </div>

      <Card>
        {loading ? (
          <Spinner />
        ) : error ? (
          <ErrorState message={error} onRetry={() => void load(page, applied)} />
        ) : (
          <>
            <DataTable
              rows={entries}
              rowKey={(e) => e.id}
              columns={[
                { key: 'time', header: t('audit.time'), render: (e) => formatDateTime(e.occurred_at, i18n.language) },
                { key: 'user', header: t('audit.user'), render: (e) => e.username ?? '—' },
                {
                  key: 'action',
                  header: t('audit.action'),
                  render: (e) => <Badge tone={tone(e.action)}>{e.action}</Badge>,
                },
                { key: 'entity', header: '', render: (e) => `${e.entity_type ?? ''}${e.entity_id ? ' · ' + e.entity_id.slice(0, 8) : ''}` },
                {
                  key: 'details',
                  header: t('audit.details'),
                  render: (e) => {
                    if (!e.details) return '—';
                    const text = JSON.stringify(e.details);
                    return (
                      <span title={text} style={{ cursor: 'help' }}>
                        {text.length > 80 ? `${text.slice(0, 80)}…` : text}
                      </span>
                    );
                  },
                },
              ]}
            />
            <div className="ros-row ros-row--spread" style={{ marginTop: 12 }}>
              <Button className="ros-btn--sm" disabled={page <= 1} onClick={() => setPage((p) => p - 1)}>
                ←
              </Button>
              <span style={{ color: 'var(--ros-text-muted)', fontSize: 13 }}>
                {page} / {pages} · {total}
              </span>
              <Button className="ros-btn--sm" disabled={page >= pages} onClick={() => setPage((p) => p + 1)}>
                →
              </Button>
            </div>
          </>
        )}
      </Card>
    </div>
  );
}
