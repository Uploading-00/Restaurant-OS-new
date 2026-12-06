/**
 * Kitchen Display System (Phase 4) — the screen itself.
 *
 * Wall-mounted, touch-first: tickets arrive via WebSocket notifications
 * (authoritative state reloaded over REST), bumped per item or per ticket,
 * recallable while still visible. This component owns the session, the data,
 * the live loop and every write; `./kds/` holds the presentational pieces.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api } from '@ros/api-client';
import type { KdsStation, KdsTicket } from '@ros/types';
import { ConfirmDialog, ConnectionBanner, ErrorState, useToast } from '@ros/ui';
import { LoginScreen } from './LoginScreen';
import { KdsHeader } from './kds/KdsHeader';
import { TicketBoard } from './kds/TicketBoard';

/** Module scope, so it never changes identity across renders. */
const errorText = (e: unknown, fallback: string) => (e instanceof Error ? e.message : fallback);

export function KdsApp() {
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
      setLoadError(errorText(e, t('errors.network')));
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

  const bumpTicket = async (ticket: KdsTicket, status: 'cooking' | 'ready' | 'void') => {
    try {
      await api.post(`/kds/tickets/${ticket.id}/status`, { status });
      void load();
    } catch (e) {
      toast(errorText(e, t('errors.network')), 'error');
    }
  };

  const recall = async (ticket: KdsTicket) => {
    try {
      await api.post(`/kds/tickets/${ticket.id}/recall`, {});
      void load();
    } catch (e) {
      toast(errorText(e, t('errors.network')), 'error');
    }
  };

  const bumpItem = async (ticket: KdsTicket, itemId: string, status: 'cooking' | 'done') => {
    try {
      await api.post(`/kds/tickets/${ticket.id}/items/${itemId}/status`, { status });
      void load();
    } catch (e) {
      toast(errorText(e, t('errors.network')), 'error');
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
          const health = await api.probeServer(url);
          // Persist only a proven-good address — a failed check must not
          // overwrite the stored server.
          if (health) api.setServerUrl(url);
          return health;
        }}
      />
    );
  }

  return (
    <div style={{ padding: '16px 16px 24px', minHeight: '100vh' }}>
      {!wsConnected && <ConnectionBanner connected={false} label={t('ws.disconnected')} />}

      <KdsHeader
        stations={stations}
        stationFilter={stationFilter}
        onStationFilter={setStationFilter}
        now={now}
        onLogout={() => {
          void (async () => {
            try {
              await api.logout();
            } finally {
              setSession(false);
            }
          })();
        }}
      />

      {loadError && (
        <div style={{ marginBottom: 14 }}>
          <ErrorState message={loadError} onRetry={() => void load()} retryLabel={t('app.retry')} />
        </div>
      )}

      <TicketBoard
        tickets={tickets}
        stationFilter={stationFilter}
        now={now}
        hideEmpty={Boolean(loadError)}
        onBump={(ticket, status) => void bumpTicket(ticket, status)}
        onRecall={(ticket) => void recall(ticket)}
        onBumpItem={(ticket, itemId, status) => void bumpItem(ticket, itemId, status)}
        onVoid={setVoidTarget}
      />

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
