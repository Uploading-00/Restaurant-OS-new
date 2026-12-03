/**
 * Restaurant OS — Kitchen Display System (Phase 4).
 *
 * Wall-mounted, touch-first: tickets arrive via WebSocket notifications
 * (authoritative state reloaded over REST), bumped per item or per ticket,
 * recallable while still visible. Showake identity, RTL-first.
 */
import { useCallback, useEffect, useMemo, useState } from 'react';
import ReactDOM from 'react-dom/client';
import { useTranslation } from 'react-i18next';
import { AlarmClock, ChefHat, RotateCcw, UtensilsCrossed } from 'lucide-react';
import { api } from '@ros/api-client';
import { createI18n, detectLanguage, setLanguage } from '@ros/i18n';
import type { KdsStation, KdsTicket } from '@ros/types';
import {
  Button,
  ConfirmDialog,
  ConnectionBanner,
  ErrorBoundary,
  ErrorState,
  ThemeProvider,
  ToasterProvider,
  useToast,
} from '@ros/ui';
import { LoginScreen } from './LoginScreen';

api.setAppType('kds');
const i18n = createI18n();
setLanguage(i18n, detectLanguage());

const TICKET_STATUS_ORDER: KdsTicket['status'][] = ['pending', 'cooking', 'ready'];

function elapsedMinutes(iso: string, now: number): number {
  return Math.max(0, Math.floor((now - new Date(iso).getTime()) / 60000));
}

function KdsApp() {
  const { t } = useTranslation();
  const toast = useToast();
  const [ready, setReady] = useState(false);
  const [session, setSession] = useState<boolean>(false);
  const [stations, setStations] = useState<KdsStation[]>([]);
  const [stationFilter, setStationFilter] = useState<string | null>(null);
  const [tickets, setTickets] = useState<KdsTicket[]>([]);
  const [wsConnected, setWsConnected] = useState(true);
  const [now, setNow] = useState(Date.now());
  // A wall display must never silently show "no tickets" while the server is
  // unreachable — surface the failure and offer a retry.
  const [loadError, setLoadError] = useState<string | null>(null);
  const [voidTarget, setVoidTarget] = useState<KdsTicket | null>(null);

  const load = useCallback(async () => {
    try {
      const [s, tk] = await Promise.all([
        api.get<{ items: KdsStation[] }>('/kds/stations'),
        api.get<{ items: KdsTicket[] }>('/kds/tickets'),
      ]);
      setStations(s.items);
      setTickets(tk.items);
      setLoadError(null);
    } catch (e) {
      setLoadError(e instanceof Error ? e.message : t('errors.network'));
    }
  }, [t]);

  // Session bootstrap (resume stored session like the POS app).
  useEffect(() => {
    (async () => {
      if (api.restore() && api.serverUrl) {
        try {
          await api.session();
          setSession(true);
        } catch {
          setSession(false);
        }
      }
      setReady(true);
    })();
  }, []);

  // A revoked/expired session returns to the login screen instead of a dead
  // display that keeps showing stale tickets.
  useEffect(() => api.onAuthLost(() => setSession(false)), []);

  // Live loop: REST reload on any kds/order event + minute ticker for the
  // elapsed timers.
  useEffect(() => {
    if (!session) return;
    void load();
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    const unsubscribe = api.connectWs(
      (event) => {
        if (
          event.event.startsWith('kds.') ||
          event.event.startsWith('orders.') ||
          event.event === 'subscriptions'
        ) {
          if (event.event !== 'subscriptions') void load();
        }
      },
      (connected) => {
        setWsConnected(connected);
        // Anything loaded while the socket was down is stale.
        if (connected) void load();
      },
    );
    return () => {
      window.clearInterval(timer);
      // Only this component's subscription goes away; a shared socket for
      // other subscribers stays alive.
      unsubscribe();
    };
  }, [session, load]);

  const visibleTickets = useMemo(
    () =>
      tickets
        .filter((tk) => tk.status !== 'void')
        .filter((tk) => !stationFilter || tk.station_id === stationFilter)
        .sort(
          (a, b) =>
            TICKET_STATUS_ORDER.indexOf(a.status) - TICKET_STATUS_ORDER.indexOf(b.status) ||
            new Date(a.sent_at).getTime() - new Date(b.sent_at).getTime(),
        ),
    [tickets, stationFilter],
  );

  const bumpTicket = async (ticket: KdsTicket, status: 'cooking' | 'ready' | 'void') => {
    try {
      await api.post(`/kds/tickets/${ticket.id}/status`, { status });
      void load();
    } catch (e) {
      toast(e instanceof Error ? e.message : t('errors.network'), 'error');
    }
  };

  const recall = async (ticket: KdsTicket) => {
    try {
      await api.post(`/kds/tickets/${ticket.id}/recall`, {});
      void load();
    } catch (e) {
      toast(e instanceof Error ? e.message : t('errors.network'), 'error');
    }
  };

  const bumpItem = async (ticket: KdsTicket, itemId: string, status: 'cooking' | 'done' | 'void') => {
    try {
      await api.post(`/kds/tickets/${ticket.id}/items/${itemId}/status`, { status });
      void load();
    } catch (e) {
      toast(e instanceof Error ? e.message : t('errors.network'), 'error');
    }
  };

  if (!ready) return null;

  if (!session) {
    return (
      <LoginScreen
        onLoggedIn={() => {
          api
            .session()
            .then(() => setSession(true))
            .catch(() => setSession(false));
        }}
        healthCheck={async (url) => {
          api.setServerUrl(url);
          return api.health();
        }}
      />
    );
  }

  return (
    <div style={{ padding: '16px 16px 24px', minHeight: '100vh' }}>
      {!wsConnected && <ConnectionBanner connected={false} label={t('ws.disconnected')} />}

      {/* Header: title, station filter, live clock */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 12,
          marginBottom: 14,
          flexWrap: 'wrap',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
          <span className="ros-sidebar__emblem" style={{ width: 40, height: 40 }}>
            <ChefHat size={20} />
          </span>
          <div>
            <h1 className="ros-page-title" style={{ margin: 0, fontSize: 22 }}>
              {t('kds.title')}
            </h1>
            <div className="ros-kpi__label">{t('kds.liveNote')}</div>
          </div>
        </div>

        <div className="ros-row" style={{ flexWrap: 'wrap', gap: 8 }}>
          <button
            className={`ros-btn ros-btn--sm ${!stationFilter ? 'ros-btn--primary' : ''}`}
            onClick={() => setStationFilter(null)}
          >
            {t('kds.allStations')}
          </button>
          {stations.map((s) => (
            <button
              key={s.id}
              className={`ros-btn ros-btn--sm ${stationFilter === s.id ? 'ros-btn--primary' : ''}`}
              onClick={() => setStationFilter(s.id)}
            >
              {s.name}
            </button>
          ))}
          <span className="ros-num ros-muted" style={{ fontSize: 20, marginInlineStart: 8 }}>
            {new Date(now).toLocaleTimeString(detectLanguage(), { hour: '2-digit', minute: '2-digit' })}
          </span>
          <Button
            variant="ghost"
            size="sm"
            onClick={async () => {
              try {
                await api.logout();
              } finally {
                setSession(false);
              }
            }}
          >
            {t('nav.logout')}
          </Button>
        </div>
      </div>

      {loadError && (
        <div style={{ marginBottom: 14 }}>
          <ErrorState message={loadError} onRetry={() => void load()} retryLabel={t('app.retry')} />
        </div>
      )}

      {visibleTickets.length === 0 && !loadError ? (
        <div className="ros-card" style={{ padding: 48, textAlign: 'center', color: 'var(--ros-text-muted)' }}>
          <UtensilsCrossed size={32} style={{ marginInlineEnd: 8, verticalAlign: 'middle' }} />
          {t('kds.empty')}
        </div>
      ) : (
        /* Ticket columns: oldest + least-progressed first, large touch targets */
        <div
          style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fill, minmax(340px, 1fr))',
            gap: 14,
          }}
        >
          {visibleTickets.map((tk) => {
            const items = tk.items.filter((i) => i.status !== 'void');
            const doneCount = items.filter((i) => i.status === 'done').length;
            const mins = elapsedMinutes(tk.sent_at, now);
            const late = mins >= 12 && tk.status !== 'ready';
            const ready = tk.status === 'ready';

            return (
              <div
                key={tk.id}
                className="ros-card"
                style={{
                  padding: 16,
                  borderRadius: 'var(--ros-radius-lg)',
                  borderColor: ready
                    ? 'var(--ros-success)'
                    : late
                      ? 'var(--ros-danger)'
                      : 'var(--ros-border)',
                  boxShadow: ready
                    ? '0 0 0 2px var(--ros-success-soft), var(--ros-shadow-card)'
                    : late
                      ? '0 0 0 2px var(--ros-danger-soft), var(--ros-shadow-card)'
                      : undefined,
                }}
              >
                {/* Ticket header */}
                <div className="ros-row ros-row--spread" style={{ marginBottom: 10 }}>
                  <div className="ros-row" style={{ gap: 10 }}>
                    <strong className="ros-num" style={{ fontSize: 20 }}>
                      #{tk.ticket_number}
                    </strong>
                    <span className="ros-badge ros-badge--muted">
                      {tk.order_type === 'takeaway' ? t('kds.takeaway') : `${t('kds.table')}: ${tk.table_name ?? '—'}`}
                    </span>
                    <span className="ros-badge ros-badge--muted">{tk.station_name}</span>
                  </div>
                  <span
                    className="ros-num ros-row"
                    style={{
                      gap: 4,
                      color: late ? 'var(--ros-danger)' : 'var(--ros-text-muted)',
                      fontWeight: late ? 700 : 400,
                    }}
                  >
                    <AlarmClock size={15} />
                    {mins}′
                  </span>
                </div>

                <div className="ros-muted ros-num" style={{ fontSize: 12, marginBottom: 8 }}>
                  {t('kds.order')} #{tk.order_number} · {t('kds.sentAt')}{' '}
                  {new Date(tk.sent_at).toLocaleTimeString(detectLanguage(), { hour: '2-digit', minute: '2-digit' })}
                </div>

                {/* Items */}
                <div style={{ display: 'flex', flexDirection: 'column', gap: 6, marginBottom: 12 }}>
                  {items.map((item) => (
                    <button
                      key={item.id}
                      className="ros-card"
                      onClick={() =>
                        void bumpItem(tk, item.id, item.status === 'pending' ? 'cooking' : 'done')
                      }
                      style={{
                        cursor: 'pointer',
                        textAlign: 'start',
                        padding: '10px 12px',
                        borderRadius: 12,
                        borderColor:
                          item.status === 'done'
                            ? 'var(--ros-success)'
                            : item.status === 'cooking'
                              ? 'var(--ros-primary)'
                              : 'var(--ros-border)',
                        background:
                          item.status === 'done'
                            ? 'var(--ros-success-soft)'
                            : item.status === 'cooking'
                              ? 'var(--ros-accent-soft)'
                              : undefined,
                        textDecoration: item.status === 'done' ? 'line-through' : undefined,
                        opacity: item.status === 'done' ? 0.75 : 1,
                      }}
                    >
                      <div className="ros-row ros-row--spread">
                        <span style={{ fontWeight: 600 }}>
                          <span className="ros-num" style={{ marginInlineEnd: 8 }}>
                            {item.quantity}×
                          </span>
                          {item.product_name}
                        </span>
                        <span className="ros-kpi__label">
                          {item.status === 'pending'
                            ? t('kds.pending')
                            : item.status === 'cooking'
                              ? t('kds.cooking')
                              : t('kds.done')}
                        </span>
                      </div>
                      {item.notes && (
                        <div className="ros-muted" style={{ fontSize: 12.5, marginTop: 4 }}>
                          ✎ {item.notes}
                        </div>
                      )}
                    </button>
                  ))}
                </div>

                {/* Ticket actions */}
                <div className="ros-row" style={{ gap: 8, flexWrap: 'wrap' }}>
                  {tk.status === 'pending' && (
                    <button
                      className="ros-btn ros-btn--primary"
                      style={{ flex: 1 }}
                      onClick={() => void bumpTicket(tk, 'cooking')}
                    >
                      {t('kds.start')}
                    </button>
                  )}
                  {tk.status === 'cooking' && (
                    <button
                      className="ros-btn ros-btn--success"
                      style={{ flex: 1 }}
                      onClick={() => void bumpTicket(tk, 'ready')}
                    >
                      {t('kds.readyAction')}
                    </button>
                  )}
                  {tk.status === 'ready' && (
                    <>
                      <span
                        className="ros-num"
                        style={{ flex: 1, color: 'var(--ros-success)', fontWeight: 700, fontSize: 16 }}
                      >
                        ✓ {t('kds.ready')}
                      </span>
                      <button className="ros-btn" onClick={() => void recall(tk)}>
                        <RotateCcw size={14} style={{ marginInlineEnd: 6 }} />
                        {t('kds.recall')}
                      </button>
                    </>
                  )}
                  <button
                    className="ros-btn ros-btn--danger ros-btn--sm"
                    onClick={() => setVoidTarget(tk)}
                  >
                    {t('kds.voidTicket')}
                  </button>
                </div>

                {doneCount > 0 && (
                  <div className="ros-muted ros-num" style={{ fontSize: 12, marginTop: 8 }}>
                    {doneCount}/{items.length} {t('kds.done')}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      {/* Voiding a ticket is destructive: a stray tap must not discard it. */}
      <ConfirmDialog
        open={voidTarget !== null}
        title={`${t('kds.voidTicket')} #${voidTarget?.ticket_number ?? ''}`}
        confirmLabel={t('app.confirm')}
        cancelLabel={t('app.cancel')}
        danger
        onConfirm={() => {
          const target = voidTarget;
          setVoidTarget(null);
          if (target) void bumpTicket(target, 'void');
        }}
        onCancel={() => setVoidTarget(null)}
      />
    </div>
  );
}

ReactDOM.createRoot(document.getElementById('root')!).render(
  <ErrorBoundary>
    <ThemeProvider>
      <ToasterProvider>
        <KdsApp />
      </ToasterProvider>
    </ThemeProvider>
  </ErrorBoundary>,
);
