/**
 * Unit tests for the auth-critical api-client logic: a transient network
 * failure during token refresh must NOT destroy a valid session, a real
 * auth rejection must, tokens must sync across tabs, and the reconnect loop
 * must stop when the refresh token is rejected.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiClient, ApiClientError } from '../src/index';

type FetchCall = { url: string; init?: RequestInit };

const OK_ENVELOPE = (data: unknown) => ({
  success: true,
  data,
  meta: { request_id: 'test' },
});
const ERR_ENVELOPE = (code: string) => ({
  success: false,
  error: { code, message: code },
  meta: { request_id: 'test' },
});

function jsonResponse(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json', 'x-request-id': 'test' },
  });
}

let calls: FetchCall[] = [];
let responses: Response[] | (() => Response)[] = [];

function stubFetch(...sequence: (Response | (() => Response))[]): void {
  responses = sequence;
  vi.stubGlobal(
    'fetch',
    vi.fn(async (url: string | URL, init?: RequestInit) => {
      calls.push({ url: String(url), init });
      const next = responses.shift();
      if (next === undefined) throw new TypeError('unexpected fetch call');
      return typeof next === 'function' ? (next as () => Response)() : next;
    }),
  );
}

function networkFailure(): never {
  throw new TypeError('Failed to fetch');
}

beforeEach(() => {
  localStorage.clear();
  calls = [];
  responses = [];
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

function makeClient(): ApiClient {
  const api = new ApiClient();
  api.setServerUrl('http://test.local');
  api.saveSession({
    access_token: 'access-1',
    refresh_token: 'refresh-1',
    device_id: 'dev-1',
    device_token: 'dtok-1',
    expires_in: 900,
  });
  return api;
}

describe('request() refresh flow', () => {
  it('returns data on a straightforward 200', async () => {
    const api = makeClient();
    stubFetch(jsonResponse(200, OK_ENVELOPE({ hello: 'world' })));
    await expect(api.get<{ hello: string }>('/things')).resolves.toEqual({ hello: 'world' });
    expect(calls).toHaveLength(1);
    expect(calls[0].init?.headers).toMatchObject({ Authorization: 'Bearer access-1' });
  });

  it('refreshes once on 401 and retries the original request', async () => {
    const api = makeClient();
    stubFetch(
      jsonResponse(401, ERR_ENVELOPE('UNAUTHORIZED')),
      jsonResponse(200, OK_ENVELOPE({ access_token: 'access-2', refresh_token: 'refresh-2' })),
      jsonResponse(200, OK_ENVELOPE({ done: true })),
    );
    await expect(api.get('/orders')).resolves.toEqual({ done: true });
    expect(calls).toHaveLength(3);
    // The retry carries the NEW access token.
    expect(calls[2].init?.headers).toMatchObject({ Authorization: 'Bearer access-2' });
    // The session was rotated, not cleared.
    expect(localStorage.getItem('ros.refresh')).toBe('refresh-2');
  });

  it('KEEPS the session when refresh fails transiently (network drop)', async () => {
    const api = makeClient();
    const onLost = vi.fn();
    api.onAuthLost(onLost);
    stubFetch(jsonResponse(401, ERR_ENVELOPE('UNAUTHORIZED')), networkFailure);

    await expect(api.get('/orders')).rejects.toMatchObject({ code: 'NETWORK_ERROR', status: 0 });
    expect(onLost).not.toHaveBeenCalled();
    // Both tokens still present: the session survives to retry later.
    expect(localStorage.getItem('ros.refresh')).toBe('refresh-1');
    expect(localStorage.getItem('ros.access')).toBe('access-1');
  });

  it('KEEPS the session when refresh hits a gateway 5xx (HTML body)', async () => {
    const api = makeClient();
    const onLost = vi.fn();
    api.onAuthLost(onLost);
    stubFetch(
      jsonResponse(401, ERR_ENVELOPE('UNAUTHORIZED')),
      new Response('<html>502 Bad Gateway</html>', { status: 502 }),
    );

    await expect(api.get('/orders')).rejects.toMatchObject({ code: 'HTTP_ERROR', status: 502 });
    expect(onLost).not.toHaveBeenCalled();
    expect(localStorage.getItem('ros.refresh')).toBe('refresh-1');
  });

  it('KEEPS the session when a 5xx carries valid JSON that is not an envelope', async () => {
    // A middlebox answering `502 "bad gateway"` (JSON string) used to slip
    // past the parse guard and crash the refresh path with a TypeError,
    // which then read as a dead session.
    const api = makeClient();
    const onLost = vi.fn();
    api.onAuthLost(onLost);
    stubFetch(
      jsonResponse(401, ERR_ENVELOPE('UNAUTHORIZED')),
      jsonResponse(502, 'bad gateway'),
    );

    await expect(api.get('/orders')).rejects.toMatchObject({ code: 'HTTP_ERROR', status: 502 });
    expect(onLost).not.toHaveBeenCalled();
    expect(localStorage.getItem('ros.refresh')).toBe('refresh-1');
  });

  it('clears the session and notifies when refresh is REJECTED (401)', async () => {
    const api = makeClient();
    const onLost = vi.fn();
    api.onAuthLost(onLost);
    stubFetch(
      jsonResponse(401, ERR_ENVELOPE('UNAUTHORIZED')),
      jsonResponse(401, ERR_ENVELOPE('UNAUTHORIZED')),
    );

    await expect(api.get('/orders')).rejects.toBeInstanceOf(ApiClientError);
    expect(onLost).toHaveBeenCalledTimes(1);
    expect(localStorage.getItem('ros.refresh')).toBeNull();
    expect(localStorage.getItem('ros.access')).toBeNull();
  });
});

describe('multi-tab token adoption', () => {
  it('adopts rotated tokens from the storage event instead of retrying stale ones', async () => {
    const api = makeClient();
    // Another tab rotates the tokens (login or refresh).
    window.dispatchEvent(
      new StorageEvent('storage', {
        key: 'ros.access',
        newValue: 'access-from-other-tab',
        oldValue: 'access-1',
        storageArea: localStorage,
      }),
    );
    window.dispatchEvent(
      new StorageEvent('storage', {
        key: 'ros.refresh',
        newValue: 'refresh-from-other-tab',
        oldValue: 'refresh-1',
        storageArea: localStorage,
      }),
    );
    // The next refresh (not this client's own rotation) must use the adopted token.
    stubFetch(
      jsonResponse(401, ERR_ENVELOPE('UNAUTHORIZED')),
      jsonResponse(200, OK_ENVELOPE({ access_token: 'a3', refresh_token: 'r3' })),
      jsonResponse(200, OK_ENVELOPE({ ok: true })),
    );
    await expect(api.get('/orders')).resolves.toEqual({ ok: true });
    const refreshCall = calls.find((c) => c.url.endsWith('/auth/refresh'));
    expect(refreshCall).toBeDefined();
    expect(refreshCall?.init?.body).toContain('refresh-from-other-tab');
  });

  it('logs out locally when another tab clears the refresh token', () => {
    const api = makeClient();
    const onLost = vi.fn();
    api.onAuthLost(onLost);
    window.dispatchEvent(
      new StorageEvent('storage', { key: 'ros.refresh', newValue: null, storageArea: localStorage }),
    );
    expect(onLost).toHaveBeenCalledTimes(1);
    expect(localStorage.getItem('ros.access')).toBeNull();
  });
});

describe('reconnect loop', () => {
  it('stops retrying (and logs out) when the refresh token is rejected', async () => {
    vi.useFakeTimers();
    const api = makeClient();
    const onLost = vi.fn();
    api.onAuthLost(onLost);
    // connectWs triggers ensureWs; stub WebSocket so no real socket is made.
    class FakeWebSocket {
      static OPEN = 1;
      onopen: (() => void) | null = null;
      onclose: (() => void) | null = null;
      onmessage: ((e: unknown) => void) | null = null;
      onerror: (() => void) | null = null;
      close(): void {
        this.onclose?.();
      }
      send(): void {}
    }
    vi.stubGlobal('WebSocket', FakeWebSocket);
    const unsub = api.connectWs(() => undefined);

    // Socket "dies" → scheduleReconnect → refresh (token stale) → rejected.
    stubFetch(jsonResponse(401, ERR_ENVELOPE('UNAUTHORIZED')));
    const internal = api as unknown as { ws: FakeWebSocket | null; accessExpiresAt: number };
    expect(internal.ws).not.toBeNull();
    // Force the stale-token branch: reconnect refreshes before dialing.
    internal.accessExpiresAt = Date.now() - 1_000;
    internal.ws!.onclose?.();

    await vi.advanceTimersByTimeAsync(5_000);
    expect(onLost).toHaveBeenCalledTimes(1);
    // The loop stopped: no further timers pending → advancing again is inert.
    await vi.advanceTimersByTimeAsync(120_000);
    expect(onLost).toHaveBeenCalledTimes(1);
    unsub();
    vi.useRealTimers();
  });
});

describe('health()', () => {
  it('returns the health payload when reachable', async () => {
    const api = makeClient();
    stubFetch(jsonResponse(200, OK_ENVELOPE({ status: 'ok', database: true })));
    await expect(api.health()).resolves.toMatchObject({ database: true });
  });

  it('returns null on network failure instead of hanging', async () => {
    const api = makeClient();
    stubFetch(networkFailure);
    await expect(api.health()).resolves.toBeNull();
  });
});
