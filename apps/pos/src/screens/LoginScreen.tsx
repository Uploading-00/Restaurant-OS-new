/**
 * Login: LAN reachability check (spec 2.3) before credentials, then
 * password or PIN login. Device credentials are handled by the api-client.
 */
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ApiClientError } from '@ros/api-client';
import type { Health, LoginResponse } from '@ros/types';
import { Button, Field, Input } from '@ros/ui';

interface Props {
  onLoggedIn: (resp: LoginResponse) => Promise<void>;
  healthCheck: (url: string) => Promise<Health | null>;
}

export function LoginScreen({ onLoggedIn, healthCheck }: Props) {
  const { t } = useTranslation();
  // Single source of truth for the address lives in the api client. When the
  // app is a served build (not the dev server), same origin IS the server —
  // prefill it so LAN users type nothing.
  const [serverUrl, setServerUrl] = useState(
    () => api.serverUrl || (import.meta.env.DEV ? 'http://localhost:8080' : window.location.origin),
  );
  const [serverOk, setServerOk] = useState<boolean | null>(null);
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [pin, setPin] = useState('');
  const [mode, setMode] = useState<'password' | 'pin'>('pin');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const checkServer = async () => {
    const ok = await healthCheck(serverUrl);
    setServerOk(Boolean(ok));
    // Persist the address only once it actually answers: a failed check must
    // not poison the next boot.
    if (ok) api.setServerUrl(serverUrl);
  };

  const submit = async () => {
    setError(null);
    setBusy(true);
    try {
      api.setServerUrl(serverUrl);
      const info =
        mode === 'pin'
          ? await api.pinLogin(username.trim(), pin.trim())
          : await api.login(username.trim(), password);
      await onLoggedIn(info); // tokens + authoritative session
    } catch (e) {
      if (e instanceof ApiClientError) {
        setError(
          e.code === 'FORBIDDEN'
            ? t('login.devicePending')
            : // status 0 = NETWORK_ERROR/TIMEOUT: the server was never
              // reached — reporting "invalid credentials" would be a lie.
              e.status === 0
              ? t('errors.network')
              : t('login.invalid'),
        );
      } else {
        setError(t('errors.network'));
      }
    } finally {
      setBusy(false);
    }
  };

  const missingCredential = mode === 'pin' ? !pin.trim() : !password;

  return (
    <div
      style={{
        height: '100%',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
      }}
    >
      <form
        className="ros-card"
        style={{ width: 380 }}
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <div className="ros-row" style={{ gap: 12, justifyContent: 'center', marginBottom: 4 }}>
          <span className="ros-sidebar__emblem" style={{ width: 34, height: 34, borderRadius: 10, fontSize: 17 }}>🍽</span>
          <h2 style={{ margin: 0 }} dir="ltr">Restaurant OS</h2>
        </div>

        <Field label={t('login.serverUrl')}>
          <div className="ros-row">
            <Input
              value={serverUrl}
              onChange={(e) => {
                setServerUrl(e.target.value);
                setServerOk(null); // a stale ✓ would be a lie after editing
              }}
              placeholder="http://192.168.1.10:8080"
            />
            <Button type="button" onClick={() => void checkServer()}>
              {t('login.checkServer')}
            </Button>
          </div>
          {serverOk !== null && (
            <div style={{ marginTop: 6, fontSize: 12, color: serverOk ? 'var(--ros-success)' : 'var(--ros-danger)' }}>
              {serverOk ? `✓ ${t('login.serverOk')}` : `✕ ${t('login.serverFail')}`}
            </div>
          )}
        </Field>

        <Field label={t('login.username')}>
          <Input value={username} onChange={(e) => setUsername(e.target.value)} autoComplete="username" autoFocus />
        </Field>

        {mode === 'password' ? (
          <Field label={t('login.password')}>
            <Input type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="current-password" />
          </Field>
        ) : (
          <Field label={t('login.pin')}>
            <Input
              type="password"
              inputMode="numeric"
              maxLength={6}
              autoComplete="current-password"
              value={pin}
              onChange={(e) => setPin(e.target.value.replace(/\D/g, ''))}
              style={{ fontSize: 22, letterSpacing: 8, textAlign: 'center' }}
            />
          </Field>
        )}

        <div aria-live="polite">
          {error && <div style={{ color: 'var(--ros-danger)', fontSize: 13, marginBottom: 10 }}>{error}</div>}
        </div>

        <Button
          type="submit"
          variant="primary"
          size="lg"
          disabled={busy || !username.trim() || missingCredential}
          style={{ width: '100%' }}
        >
          {busy ? t('app.loading') : mode === 'pin' ? t('login.pinLogin') : t('login.passwordLogin')}
        </Button>

        <div style={{ marginTop: 12, textAlign: 'center' }}>
          <button
            type="button"
            className="ros-btn ros-btn--ghost ros-btn--sm"
            onClick={() => setMode(mode === 'pin' ? 'password' : 'pin')}
          >
            {mode === 'pin' ? t('login.passwordLogin') : t('login.pinLogin')}
          </button>
        </div>
      </form>
    </div>
  );
}
