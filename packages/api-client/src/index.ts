/**
 * Restaurant OS API client (api-realtime skill):
 * - Standard envelope handling; errors surfaced as ApiClientError with the
 *   REAL HTTP status and request id.
 * - Access token attached automatically; single-flight refresh on 401.
 * - Device credentials persisted and sent with every login.
 * - WebSocket channel with auto-reconnect and per-subscriber unsubscribe;
 *   onReconnect lets the app reload authoritative state via REST (no offline
 *   queue, no event replay).
 */

import type {
  ApiEnvelope,
  Health,
  LoginResponse,
  SessionInfo,
  WsEvent,
} from '@ros/types';

export class ApiClientError extends Error {
  constructor(
    public code: string,
    message: string,
    public status: number,
    public requestId: string,
    /** Field-level validation details from the error envelope, when present. */
    public details: unknown[] = [],
  ) {
    super(message);
    this.name = 'ApiClientError';
  }
}

const STORAGE_PREFIX = 'ros.';
const DEFAULT_TIMEOUT_MS = 15_000;

interface DeviceCredentials {
  device_id: string;
  device_token: string;
}

export type WsHandler = (event: WsEvent) => void;
export type WsStatusHandler = (connected: boolean) => void;

interface WsSubscription {
  onEvent: WsHandler;
  onStatus?: WsStatusHandler;
}

interface RawResult<T> {
  json: ApiEnvelope<T>;
  status: number;
  requestId: string;
}

export class ApiClient {
  private baseUrl = '';
  private accessToken: string | null = null;
  private refreshToken: string | null = null;
  private accessExpiresAt = 0;
  private refreshPromise: Promise<void> | null = null;
  private ws: WebSocket | null = null;
  private wsHandlers = new Set<WsSubscription>();
  private wsStatusListeners = new Set<WsStatusHandler>();
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private reconnectAttempts = 0;
  private wsClosedByUser = false;
  private wsConnected = false;
  private authLostListeners = new Set<() => void>();
  /** App type used when self-registering a device ('pos' | 'admin' | ...). */
  private appType = 'pos';

  constructor() {
    // Multi-tab: when another tab rotates the tokens (login/logout/refresh),
    // adopt the new values from storage instead of retrying with a revoked
    // refresh token — which would read as "session lost" on this tab.
    if (typeof window !== 'undefined') {
      window.addEventListener('storage', (e) => {
        if (!e.key?.startsWith(STORAGE_PREFIX)) return;
        if (e.key === `${STORAGE_PREFIX}access`) this.accessToken = e.newValue;
        if (e.key === `${STORAGE_PREFIX}refresh`) this.refreshToken = e.newValue;
        if (e.key === `${STORAGE_PREFIX}access_expires`) {
          this.accessExpiresAt = Number(e.newValue ?? 0);
        }
        if (e.newValue === null && e.key === `${STORAGE_PREFIX}refresh`) {
          // Another tab logged out: drop the session here too.
          this.notifyAuthLost();
        }
      });
    }
  }

  /**
   * Notified when a session can no longer be refreshed. Apps use it to clear
   * their in-memory session instead of leaving a dead shell on screen.
   */
  onAuthLost(handler: () => void): () => void {
    this.authLostListeners.add(handler);
    return () => this.authLostListeners.delete(handler);
  }

  private notifyAuthLost(): void {
    this.clearSession();
    this.disconnectWs();
    [...this.authLostListeners].forEach((handler) => handler());
  }

  // ------------------------------------------------------------------
  // Bootstrap & persistence
  // ------------------------------------------------------------------

  /** Server URL on the LAN, e.g. http://192.168.1.10:8080 */
  setServerUrl(url: string): void {
    // Tolerate a pasted API path: only the origin belongs in baseUrl.
    this.baseUrl = url.trim().replace(/\/+$/, '').replace(/\/api\/v1$/, '');
    localStorage.setItem(`${STORAGE_PREFIX}server`, this.baseUrl);
  }

  /** Declare which app this client serves; used for device self-registration. */
  setAppType(appType: string): void {
    this.appType = appType;
  }

  get serverUrl(): string {
    if (!this.baseUrl) {
      this.baseUrl = localStorage.getItem(`${STORAGE_PREFIX}server`) ?? '';
    }
    return this.baseUrl;
  }

  saveSession(
    session: Pick<LoginResponse, 'access_token' | 'refresh_token' | 'device_id' | 'device_token'> & {
      expires_in?: number;
    },
  ): void {
    this.accessToken = session.access_token;
    this.refreshToken = session.refresh_token;
    this.accessExpiresAt = session.expires_in
      ? Date.now() + session.expires_in * 1000
      : Date.now() + 15 * 60 * 1000;
    localStorage.setItem(`${STORAGE_PREFIX}access`, session.access_token);
    localStorage.setItem(`${STORAGE_PREFIX}refresh`, session.refresh_token);
    localStorage.setItem(`${STORAGE_PREFIX}access_expires`, String(this.accessExpiresAt));
    if (session.device_id && session.device_token) {
      this.saveDevice({ device_id: session.device_id, device_token: session.device_token });
    } else if (session.device_id) {
      localStorage.setItem(`${STORAGE_PREFIX}device_id`, session.device_id);
    }
  }

  get device(): DeviceCredentials | null {
    const id = localStorage.getItem(`${STORAGE_PREFIX}device_id`);
    const token = localStorage.getItem(`${STORAGE_PREFIX}device_token`);
    return id && token ? { device_id: id, device_token: token } : null;
  }

  saveDevice(creds: DeviceCredentials): void {
    localStorage.setItem(`${STORAGE_PREFIX}device_id`, creds.device_id);
    localStorage.setItem(`${STORAGE_PREFIX}device_token`, creds.device_token);
  }

  /** Restore credentials from storage (silent session resume). */
  restore(): boolean {
    this.accessToken = localStorage.getItem(`${STORAGE_PREFIX}access`);
    this.refreshToken = localStorage.getItem(`${STORAGE_PREFIX}refresh`);
    this.accessExpiresAt = Number(localStorage.getItem(`${STORAGE_PREFIX}access_expires`) ?? 0);
    // A stale access token is not a reason to fail: the first request refreshes.
    return Boolean(this.accessToken || this.refreshToken);
  }

  /** True when the stored access token has not expired yet. */
  hasFreshAccessToken(): boolean {
    return Boolean(this.accessToken) && Date.now() < this.accessExpiresAt - 5_000;
  }

  clearSession(): void {
    this.accessToken = null;
    this.refreshToken = null;
    this.accessExpiresAt = 0;
    localStorage.removeItem(`${STORAGE_PREFIX}access`);
    localStorage.removeItem(`${STORAGE_PREFIX}refresh`);
    localStorage.removeItem(`${STORAGE_PREFIX}access_expires`);
  }

  // ------------------------------------------------------------------
  // Transport
  // ------------------------------------------------------------------

  private async fetchWithTimeout(url: string, init: RequestInit): Promise<Response> {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), DEFAULT_TIMEOUT_MS);
    try {
      return await fetch(url, { ...init, signal: controller.signal });
    } catch (e) {
      if (e instanceof DOMException && e.name === 'AbortError') {
        throw new ApiClientError('TIMEOUT', 'request timed out', 0, '');
      }
      throw new ApiClientError('NETWORK_ERROR', 'cannot reach the server', 0, '');
    } finally {
      clearTimeout(timer);
    }
  }

  private async rawRequest<T>(
    method: string,
    path: string,
    body?: unknown,
    requestId?: string,
  ): Promise<RawResult<T>> {
    const headers: Record<string, string> = { 'Content-Type': 'application/json' };
    if (this.accessToken) headers.Authorization = `Bearer ${this.accessToken}`;
    if (requestId) headers['X-Request-Id'] = requestId;

    const resp = await this.fetchWithTimeout(`${this.serverUrl}/api/v1${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });

    const headerRequestId = resp.headers.get('x-request-id') ?? '';
    const text = await resp.text();
    let json: ApiEnvelope<T> | null = null;
    if (text) {
      try {
        json = JSON.parse(text) as ApiEnvelope<T>;
      } catch {
        json = null;
      }
    }

    // A proxy/gateway page (502 HTML), an empty body, or valid JSON that is
    // not an envelope (a bare string, an error object of some middlebox) is
    // not a server answer: surface it as an ApiClientError instead of
    // crashing later on a missing `success` field.
    const looksLikeEnvelope =
      json !== null &&
      typeof json === 'object' &&
      typeof (json as { success?: unknown }).success === 'boolean';
    if (!looksLikeEnvelope) {
      throw new ApiClientError(
        resp.ok ? 'INVALID_RESPONSE' : 'HTTP_ERROR',
        resp.ok ? 'server returned a non-JSON response' : `HTTP ${resp.status}`,
        resp.status,
        headerRequestId,
      );
    }
    const envelope = json as ApiEnvelope<T>;

    return {
      json: envelope,
      status: resp.status,
      requestId: headerRequestId || envelope.meta?.request_id || '',
    };
  }

  private async refreshTokens(): Promise<void> {
    // Single-flight: concurrent 401s share one refresh round-trip.
    if (!this.refreshPromise) {
      this.refreshPromise = (async () => {
        const token = this.refreshToken;
        if (!token) throw new ApiClientError('UNAUTHORIZED', 'no refresh token', 401, '');
        const { json, status, requestId } = await this.rawRequest<{
          access_token: string;
          refresh_token: string;
          expires_in?: number;
        }>('POST', '/auth/refresh', { refresh_token: token });
        if (!json.success) {
          this.clearSession();
          throw new ApiClientError(json.error.code, json.error.message, status, requestId);
        }
        this.accessToken = json.data.access_token;
        this.refreshToken = json.data.refresh_token;
        this.accessExpiresAt = json.data.expires_in
          ? Date.now() + json.data.expires_in * 1000
          : Date.now() + 15 * 60 * 1000;
        localStorage.setItem(`${STORAGE_PREFIX}access`, json.data.access_token);
        localStorage.setItem(`${STORAGE_PREFIX}refresh`, json.data.refresh_token);
        localStorage.setItem(`${STORAGE_PREFIX}access_expires`, String(this.accessExpiresAt));
      })().finally(() => {
        this.refreshPromise = null;
      });
    }
    await this.refreshPromise;
  }

  async request<T>(
    method: string,
    path: string,
    body?: unknown,
    requestId?: string,
  ): Promise<T> {
    let result = await this.rawRequest<T>(method, path, body, requestId);

    if (!result.json.success && result.json.error.code === 'UNAUTHORIZED' && this.refreshToken) {
      try {
        await this.refreshTokens();
        result = await this.rawRequest<T>(method, path, body, requestId);
      } catch (e) {
        // A transient failure (network drop, timeout, gateway 5xx) must not
        // destroy a valid session: only a server auth rejection does.
        const transient =
          e instanceof ApiClientError && (e.status === 0 || e.status >= 500);
        if (transient) throw e;
        this.notifyAuthLost();
        if (e instanceof ApiClientError) throw e;
        throw new ApiClientError(
          'UNAUTHORIZED',
          'session expired',
          401,
          result.requestId,
        );
      }
    }

    if (!result.json.success) {
      throw new ApiClientError(
        result.json.error.code,
        result.json.error.message,
        result.status,
        result.requestId,
        result.json.error.details ?? [],
      );
    }
    return result.json.data;
  }

  get<T>(path: string): Promise<T> {
    return this.request<T>('GET', path);
  }

  post<T>(path: string, body?: unknown, requestId?: string): Promise<T> {
    return this.request<T>('POST', path, body, requestId);
  }

  patch<T>(path: string, body?: unknown): Promise<T> {
    return this.request<T>('PATCH', path, body);
  }

  put<T>(path: string, body?: unknown): Promise<T> {
    return this.request<T>('PUT', path, body);
  }

  delete<T>(path: string): Promise<T> {
    return this.request<T>('DELETE', path);
  }

  /**
   * Authenticated file download (report exports): refreshes once on 401,
   * then hands the bytes to the browser as a save-file action.
   */
  async download(path: string, filename: string): Promise<void> {
    const fetchFile = async () => {
      const headers: Record<string, string> = {};
      if (this.accessToken) headers.Authorization = `Bearer ${this.accessToken}`;
      return this.fetchWithTimeout(`${this.serverUrl}/api/v1${path}`, { headers });
    };

    let resp = await fetchFile();
    if (resp.status === 401 && this.refreshToken) {
      try {
        await this.refreshTokens();
        resp = await fetchFile();
      } catch (e) {
        // Auth rejection clears the session; a transient error keeps it.
        const authRejected = e instanceof ApiClientError && e.status !== 0 && e.status < 500;
        if (authRejected) this.notifyAuthLost();
        throw e;
      }
    }
    if (!resp.ok) {
      let message = 'download failed';
      let requestId = resp.headers.get('x-request-id') ?? '';
      try {
        const json = (await resp.json()) as ApiEnvelope<unknown>;
        if (!json.success) {
          message = json.error.message;
          requestId = json.meta?.request_id || requestId;
        }
      } catch {
        // non-JSON error body: keep the generic message
      }
      throw new ApiClientError('DOWNLOAD_FAILED', message, resp.status, requestId);
    }

    const safeName = filename.replace(/[\\/:*?"<>|]/g, '_');
    const blob = await resp.blob();
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = safeName;
    anchor.style.display = 'none';
    document.body.appendChild(anchor);
    anchor.click();
    // Revoking synchronously races the download in Safari/Firefox.
    setTimeout(() => {
      anchor.remove();
      URL.revokeObjectURL(url);
    }, 0);
  }

  // ------------------------------------------------------------------
  // Auth helpers
  // ------------------------------------------------------------------

  /** Reachability check before login (spec 2.3). Bounded by the request
   *  timeout so an unreachable LAN IP cannot hang the login screen. */
  async health(): Promise<Health | null> {
    return this.probeServer(this.serverUrl);
  }

  /** Probe a candidate address WITHOUT adopting it: nothing is persisted
   *  until the caller calls setServerUrl after a successful probe, so a
   *  failed "check connection" can never overwrite the stored server. */
  async probeServer(url: string): Promise<Health | null> {
    const base = url.trim().replace(/\/+$/, '').replace(/\/api\/v1$/, '');
    try {
      const resp = await this.fetchWithTimeout(`${base}/api/v1/system/health`, {});
      if (!resp.ok) return null;
      const json = (await resp.json()) as ApiEnvelope<Health>;
      return json.success === true && json.data.database === true ? json.data : null;
    } catch {
      return null;
    }
  }

  /**
   * Register a device. `persist` is false when an administrator provisions a
   * *different* device from the console: storing its credentials here would
   * replace this console's own device identity.
   */
  async registerDevice(
    name: string,
    appType: string,
    persist = true,
  ): Promise<DeviceCredentials> {
    const data = await this.post<{ device_id: string; device_token: string }>('/devices/register', {
      name,
      app_type: appType,
    });
    if (persist) this.saveDevice(data);
    return data;
  }

  /**
   * Guarantee device credentials exist before a gated login: register a new
   * device (open endpoint, spec 5.2) the first time this browser is used.
   */
  private async ensureDevice(): Promise<void> {
    if (!this.device) {
      await this.registerDevice(
        `${this.appType}-${navigator.platform || 'web'}`,
        this.appType,
      );
    }
  }

  async login(username: string, password: string): Promise<LoginResponse> {
    await this.ensureDevice();
    const device = this.device;
    const data = await this.post<LoginResponse>('/auth/login', {
      username,
      password,
      device_id: device?.device_id,
      device_token: device?.device_token,
      app_type: this.appType,
    });
    this.saveSession(data);
    return data;
  }

  async pinLogin(username: string, pin: string): Promise<LoginResponse> {
    await this.ensureDevice();
    const device = this.device;
    const data = await this.post<LoginResponse>('/auth/pin-login', {
      username,
      pin,
      device_id: device?.device_id,
      device_token: device?.device_token,
      app_type: this.appType,
    });
    this.saveSession(data);
    return data;
  }

  async logout(): Promise<void> {
    try {
      await this.post('/auth/logout');
    } finally {
      this.clearSession();
      this.disconnectWs();
    }
  }

  async session(): Promise<SessionInfo> {
    return this.get<SessionInfo>('/auth/session');
  }

  /** Self-service password change (POST /auth/change-password): verifies the
   *  current password, clears must_change_password, revokes other sessions. */
  async changePassword(currentPassword: string, newPassword: string): Promise<void> {
    await this.post('/auth/change-password', {
      current_password: currentPassword,
      new_password: newPassword,
    });
  }

  // ------------------------------------------------------------------
  // WebSocket (notifications only — REST is authoritative)
  // ------------------------------------------------------------------

  /**
   * Subscribe to live events. Returns an unsubscribe function: call it on
   * unmount so a component does not keep receiving events (and does not keep
   * the reconnect loop alive) after it is gone.
   */
  connectWs(onEvent: WsHandler, onStatus?: WsStatusHandler): () => void {
    const subscription: WsSubscription = { onEvent, onStatus };
    this.wsHandlers.add(subscription);
    if (onStatus) {
      this.wsStatusListeners.add(onStatus);
      onStatus(this.wsConnected);
    }
    this.wsClosedByUser = false;
    this.ensureWs();

    return () => {
      this.wsHandlers.delete(subscription);
      if (onStatus) this.wsStatusListeners.delete(onStatus);
      if (this.wsHandlers.size === 0) this.disconnectWs();
    };
  }

  private setWsStatus(connected: boolean): void {
    this.wsConnected = connected;
    this.wsStatusListeners.forEach((listener) => listener(connected));
  }

  private ensureWs(): void {
    if (this.ws) return;
    const token = this.accessToken;
    if (!token || !this.serverUrl) return;

    // No token in the URL: query strings leak into proxies, history and logs.
    // The access token is sent as the socket's first frame instead.
    const wsUrl = `${this.serverUrl.replace(/^http/, 'ws')}/api/v1/ws`;
    const ws = new WebSocket(wsUrl);
    this.ws = ws;

    ws.onopen = () => {
      ws.send(JSON.stringify({ action: 'auth', token }));
      this.reconnectAttempts = 0;
      this.setWsStatus(true);
    };
    ws.onmessage = (msg) => {
      try {
        const event = JSON.parse(String(msg.data)) as WsEvent;
        // Iterate a snapshot: a handler may unsubscribe while we notify.
        [...this.wsHandlers].forEach((h) => h.onEvent(event));
      } catch {
        // ignore malformed frames
      }
    };
    ws.onclose = () => {
      this.ws = null;
      this.setWsStatus(false);
      if (!this.wsClosedByUser && this.wsHandlers.size > 0) this.scheduleReconnect();
    };
    ws.onerror = () => ws.close();
  }

  private scheduleReconnect(): void {
    if (this.reconnectTimer) return;
    const attempt = this.reconnectAttempts++;
    // Exponential backoff with jitter, capped at 30s.
    const delay = Math.min(30_000, 1_000 * 2 ** Math.min(attempt, 5)) + Math.random() * 500;
    this.reconnectTimer = setTimeout(async () => {
      this.reconnectTimer = null;
      if (this.wsClosedByUser || this.wsHandlers.size === 0) return;
      // Reconnect with a fresh token rather than retrying an expired one.
      if (this.refreshToken && !this.hasFreshAccessToken()) {
        try {
          await this.refreshTokens();
        } catch (e) {
          // The refresh token itself was rejected → the session is gone:
          // stop the loop instead of retrying forever with no tokens.
          const authRejected = e instanceof ApiClientError && e.status !== 0 && e.status < 500;
          if (authRejected) {
            this.notifyAuthLost();
            return;
          }
          this.scheduleReconnect();
          return;
        }
      }
      this.ensureWs();
      if (!this.ws) this.scheduleReconnect();
    }, delay);
  }

  disconnectWs(): void {
    this.wsClosedByUser = true;
    if (this.reconnectTimer) clearTimeout(this.reconnectTimer);
    this.reconnectTimer = null;
    this.ws?.close();
    this.ws = null;
    this.setWsStatus(false);
  }

  /** Control frame: keepalive ping (no event replay guarantee). */
  pingWs(): void {
    this.ws?.send(JSON.stringify({ action: 'ping' }));
  }
}

export const api = new ApiClient();
