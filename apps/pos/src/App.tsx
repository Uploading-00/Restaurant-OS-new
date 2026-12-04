/**
 * POS application shell (spec 3.1-A): login, floor plan, order editor,
 * checkout and history. The server is the single source of truth; WebSocket
 * events only trigger REST reloads (no offline state).
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { Health, LoginResponse, Order, SessionInfo, TableRow, TableSection, Category, Product, PaymentMethod } from '@ros/types';
import { ConnectionBanner, ErrorBoundary, ForcedPasswordChange, Input, Spinner, ThemeProvider, ThemeToggle, ToasterProvider, useToast } from '@ros/ui';
import { LoginScreen } from './screens/LoginScreen';
import { FloorScreen } from './screens/FloorScreen';
import { OrderScreen } from './screens/OrderScreen';
import { HistoryScreen } from './screens/HistoryScreen';

type Screen = 'floor' | 'order' | 'history';

interface SessionState {
  info: SessionInfo;
}

function PosInner() {
  const { t } = useTranslation();
  const toast = useToast();
  const [session, setSession] = useState<SessionState | null>(null);
  const [ready, setReady] = useState(false);
  const [screen, setScreen] = useState<Screen>('floor');
  const [activeOrder, setActiveOrder] = useState<Order | null>(null);
  const [wsConnected, setWsConnected] = useState(true);
  // Shared terminals must not stay usable by whoever walks past: a short idle
  // timeout locks the screen behind the current user's PIN.
  const [locked, setLocked] = useState(false);
  const [unlockPin, setUnlockPin] = useState('');
  const [unlockError, setUnlockError] = useState<string | null>(null);
  const [unlocking, setUnlocking] = useState(false);
  const [changingPw, setChangingPw] = useState(false);
  const [pwError, setPwError] = useState<string | null>(null);

  // Resume a stored session on boot.
  useEffect(() => {
    (async () => {
      if (api.restore() && api.serverUrl) {
        try {
          const info = await api.session();
          setSession({ info });
        } catch {
          api.clearSession();
        }
      }
      setReady(true);
    })();
  }, []);

  // Realtime: notifications only; each screen reloads its own state from REST
  // through the ros-refresh signal (single refresh path, spec 7).
  useEffect(() => {
    if (!session) return;
    api.connectWs(
      (event) => {
        if (event.event === 'subscriptions') return;
        window.dispatchEvent(new CustomEvent('ros-refresh'));
      },
      (connected) => {
        setWsConnected(connected);
        // State fetched while offline is stale: when the socket comes back,
        // screens listening on ros-refresh reload from REST (spec 7).
        if (connected) window.dispatchEvent(new CustomEvent('ros-refresh'));
      },
    );
    return () => api.disconnectWs();
  }, [session]);

  // A session that can no longer be refreshed returns to the login screen
  // instead of leaving a dead shell failing on every tap.
  useEffect(
    () =>
      api.onAuthLost(() => {
        setSession(null);
        setActiveOrder(null);
        setLocked(false);
        setScreen('floor');
        toast(t('login.sessionExpired'), 'error');
      }),
    [t, toast],
  );

  useEffect(() => {
    if (!session || locked) return;
    const IDLE_MS = 120_000;
    let timer: ReturnType<typeof setTimeout>;
    const reset = () => {
      clearTimeout(timer);
      timer = setTimeout(() => setLocked(true), IDLE_MS);
    };
    const events = ['mousemove', 'keydown', 'click', 'touchstart'] as const;
    events.forEach((event) => window.addEventListener(event, reset));
    reset();
    return () => {
      clearTimeout(timer);
      events.forEach((event) => window.removeEventListener(event, reset));
    };
  }, [session, locked]);

  const unlock = async () => {
    if (!session || unlocking || !unlockPin.trim()) return;
    setUnlocking(true);
    setUnlockError(null);
    try {
      await api.pinLogin(session.info.user.username, unlockPin.trim());
      setSession({ info: await api.session() });
      setUnlockPin('');
      setLocked(false);
    } catch {
      setUnlockError(t('lock.wrongPin'));
      setUnlockPin('');
    } finally {
      setUnlocking(false);
    }
  };

  const onLoggedIn = useCallback(
    async (_resp: LoginResponse) => {
      // Login response carries tokens; fetch the authoritative session
      // (permissions come from the server, never from the client).
      const info = await api.session();
      setSession({ info });
      toast(`${t('ws.connected')} ✓`, 'success');
    },
    [t, toast],
  );

  if (!ready) {
    return (
      <div style={{ height: '100%', display: 'grid', placeItems: 'center', gap: 12 }}>
        <Spinner />
        <span style={{ color: 'var(--ros-text-muted)', fontSize: 13 }}>{t('app.loading')}</span>
      </div>
    );
  }

  if (!session) {
    return (
      <LoginScreen
        onLoggedIn={onLoggedIn}
        healthCheck={async (url): Promise<Health | null> => {
          api.setServerUrl(url);
          return api.health();
        }}
      />
    );
  }

  // The server refuses business work until this account sets a new password:
  // the gate is unavoidable, and success re-reads the authoritative session.
  if (session.info.user.must_change_password) {
    return (
      <ForcedPasswordChange
        title={t('pw.forcedTitle')}
        labels={{
          note: t('pw.forcedNote'),
          current: t('pw.current'),
          next: t('pw.next'),
          confirm: t('pw.confirm'),
          mismatch: t('pw.mismatch'),
          submit: t('app.save'),
        }}
        busy={changingPw}
        error={pwError}
        onSubmit={async (currentPassword, newPassword) => {
          setChangingPw(true);
          setPwError(null);
          try {
            await api.changePassword(currentPassword, newPassword);
            setSession({ info: await api.session() });
            toast(t('pw.changed'), 'success');
          } catch (e) {
            setPwError(e instanceof ApiClientError ? e.message : t('errors.network'));
          } finally {
            setChangingPw(false);
          }
        }}
      />
    );
  }

  if (locked) {
    return (
      <div style={{ height: '100%', display: 'grid', placeItems: 'center' }}>
        <form
          className="ros-card"
          style={{ width: 340, textAlign: 'center' }}
          onSubmit={(e) => {
            e.preventDefault();
            void unlock();
          }}
        >
          <h2 style={{ marginTop: 0 }}>🔒 {t('lock.title')}</h2>
          <p style={{ color: 'var(--ros-text-muted)', fontSize: 13 }}>
            {session.info.user.username} · {t('lock.prompt')}
          </p>
          <Input
            type="password"
            inputMode="numeric"
            maxLength={6}
            value={unlockPin}
            onChange={(e) => setUnlockPin(e.target.value.replace(/\D/g, ''))}
            autoFocus
            aria-label={t('login.pin')}
            style={{ textAlign: 'center', fontSize: 20, letterSpacing: 6, marginBottom: 8 }}
          />
          <div aria-live="polite" style={{ minHeight: 18, color: 'var(--ros-danger)', fontSize: 12 }}>
            {unlockError}
          </div>
          <button type="submit" className="ros-btn ros-btn--primary" style={{ width: '100%' }} disabled={unlocking || !unlockPin}>
            {unlocking ? t('app.loading') : t('lock.unlock')}
          </button>
          {/* Escape hatch: an account without a PIN cannot unlock — it must be
              able to sign out and let the next user sign in. */}
          <button
            type="button"
            className="ros-btn ros-btn--ghost"
            style={{ width: '100%', marginTop: 8 }}
            aria-label={t('nav.logout')}
            onClick={async () => {
              try {
                await api.logout();
              } finally {
                setSession(null);
                setActiveOrder(null);
                setUnlockPin('');
                setUnlockError(null);
                setScreen('floor');
              }
            }}
          >
            {t('nav.logout')}
          </button>
        </form>
      </div>
    );
  }

  return (
    <div style={{ paddingBottom: 92 }}>
      {!wsConnected && <ConnectionBanner connected={false} label={t('ws.disconnected')} />}
      {screen === 'floor' && (
        <FloorScreen
          onOpenOrder={(order) => {
            setActiveOrder(order);
            setScreen('order');
          }}
        />
      )}
      {screen === 'order' && activeOrder && (
        <OrderScreen
          order={activeOrder}
          permissions={session.info.permissions}
          onOrderChanged={setActiveOrder}
          onBack={() => {
            setActiveOrder(null);
            setScreen('floor');
          }}
        />
      )}
      {screen === 'order' && !activeOrder && (
        <div style={{ padding: 20 }}>
          <button className="ros-btn" onClick={() => setScreen('floor')}>
            ← {t('nav.tables')}
          </button>
        </div>
      )}
      {screen === 'history' && <HistoryScreen onOpenOrder={(o) => { setActiveOrder(o); setScreen('order'); }} />}

      <nav
        className="ros-pos-nav"
        style={{
          insetInline: 12,
        }}
      >
        <button className={`ros-btn ${screen === 'floor' ? 'ros-btn--primary' : ''}`} onClick={() => { setActiveOrder(null); setScreen('floor'); }}>
          ▦ {t('nav.tables')}
        </button>
        <button className={`ros-btn ${screen === 'history' ? 'ros-btn--primary' : ''}`} onClick={() => setScreen('history')}>
          ☰ {t('nav.history')}
        </button>
        <div className="ros-pos-nav__spacer" />
        <ThemeToggle />
        <button
          className="ros-btn ros-btn--ghost"
          aria-label={t('lock.title')}
          title={t('lock.title')}
          onClick={() => setLocked(true)}
        >
          🔒
        </button>
        <button
          className="ros-btn ros-btn--ghost"
          onClick={async () => {
            try {
              await api.logout();
            } finally {
              // Even if the network call fails the local session is gone.
              setSession(null);
              setActiveOrder(null);
              setLocked(false);
              setScreen('floor');
            }
          }}
        >
          {t('nav.logout')} · {session.info.user.username}
        </button>
      </nav>
    </div>
  );
}

export default function App() {
  return (
    <ErrorBoundary>
      <ThemeProvider>
        <ToasterProvider>
          <PosInner />
        </ToasterProvider>
      </ThemeProvider>
    </ErrorBoundary>
  );
}

// Re-export shared types consumed by screens (keeps imports single-sourced).
export type { Order, TableRow, TableSection, Category, Product, PaymentMethod };
export { ApiClientError };
