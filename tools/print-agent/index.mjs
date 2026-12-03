#!/usr/bin/env node
/**
 * Restaurant OS — LAN print agent (optional component).
 *
 * The central server already spools every print job and sends it directly to
 * ROS_PRINTER_HOST when one is configured (ADR-005). This agent is for the
 * setups where the printer is not reachable from the server host: it runs on a
 * small machine on the same LAN as the printer and drains the spool.
 *
 * Contract used (documented in docs/API.md):
 *   POST /api/v1/print/jobs/claim  { limit, worker } → leased jobs + payload
 *   POST /api/v1/print/jobs/{id}/mark  { status: sent | failed, error? }
 *
 * The claim is atomic and leased (ROS-PRINT-001): the direct sender and any
 * number of agents never execute the same job, and a crashed agent's jobs are
 * reclaimed after its lease expires.
 *
 * Requirements: Node 20+ (built-in fetch). No dependencies.
 */

import net from 'node:net';
import process from 'node:process';

const config = {
  server: (process.env.ROS_SERVER || 'http://127.0.0.1:8080').replace(/\/+$/, ''),
  username: process.env.ROS_USERNAME || '',
  password: process.env.ROS_PASSWORD || '',
  printerHost: process.env.ROS_PRINTER_HOST || '',
  printerPort: Number(process.env.ROS_PRINTER_PORT || 9100),
  // A real installation enforces the device gate, so the agent signs in as a
  // paired device (register it once, authorize it in Admin → Devices).
  deviceId: process.env.ROS_DEVICE_ID || '',
  deviceToken: process.env.ROS_DEVICE_TOKEN || '',
  // Name recorded on the job lease; one per agent host.
  worker: (process.env.ROS_AGENT_NAME || 'lan-agent').toLowerCase(),
  pollMs: Math.max(1000, Number(process.env.ROS_POLL_MS || 3000)),
  once: process.argv.includes('--once'),
};

let accessToken = null;
let stopping = false;

const log = (...args) => console.log(new Date().toISOString(), ...args);

function requireConfig() {
  const missing = [];
  if (!config.username) missing.push('ROS_USERNAME');
  if (!config.password) missing.push('ROS_PASSWORD');
  if (!config.printerHost) missing.push('ROS_PRINTER_HOST');
  if (!/^[a-z0-9_-]{1,64}$/.test(config.worker)) {
    console.error('ROS_AGENT_NAME must be 1–64 letters, digits, dash or underscore');
    process.exit(2);
  }
  if (missing.length) {
    console.error(`Missing required environment: ${missing.join(', ')}`);
    process.exit(2);
  }
}

async function api(path, { method = 'GET', body, raw = false } = {}) {
  const headers = {};
  if (accessToken) headers.Authorization = `Bearer ${accessToken}`;
  if (body !== undefined) headers['Content-Type'] = 'application/json';

  const response = await fetch(`${config.server}/api/v1${path}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });

  if (response.status === 401 && accessToken) {
    accessToken = null;
    await login();
    return api(path, { method, body, raw });
  }
  if (!response.ok) {
    const text = await response.text();
    throw new Error(`${method} ${path} → ${response.status}: ${text.slice(0, 300)}`);
  }
  return raw ? Buffer.from(await response.arrayBuffer()) : response.json();
}

async function login() {
  const body = await api('/auth/login', {
    method: 'POST',
    body: {
      username: config.username,
      password: config.password,
      ...(config.deviceId && config.deviceToken
        ? { device_id: config.deviceId, device_token: config.deviceToken, app_type: 'admin' }
        : {}),
    },
  });
  accessToken = body?.data?.access_token;
  if (!accessToken) throw new Error('login returned no access_token');
  log('signed in to', config.server);
}

/**
 * Send raw ESC/POS bytes to the thermal printer over TCP 9100.
 *
 * Success follows the *local* write lifecycle (ROS-PRINT-002): the write
 * callback plus `finish` mean the bytes were flushed to the socket. Some
 * printers never send FIN, so waiting for the peer's `end` would hang every
 * job even though the data arrived. A worker that dies mid-write leaves the
 * job leased; the server reclaims it when the lease expires.
 */
function sendToPrinter(bytes) {
  return new Promise((resolve, reject) => {
    const socket = net.createConnection({ host: config.printerHost, port: config.printerPort });
    let settled = false;

    const done = (error) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      socket.destroy();
      if (error) reject(error);
      else resolve();
    };

    const timer = setTimeout(() => {
      socket.destroy();
      done(new Error(`printer ${config.printerHost}:${config.printerPort} timed out`));
    }, 10_000);

    socket.once('connect', () => {
      socket.write(bytes, (writeError) => {
        if (writeError) {
          done(writeError);
          return;
        }
        // Our side is complete; do not require anything from the peer.
        socket.end(() => done(null));
      });
    });
    socket.once('finish', () => done(null));
    socket.once('error', (error) => done(error));
    socket.once('close', () => {
      done(new Error('printer closed the connection before the write completed'));
    });
  });
}

async function drainQueue() {
  const claimed = await api('/print/jobs/claim', {
    method: 'POST',
    body: { limit: 20, worker: config.worker },
  });
  const jobs = claimed?.data?.items ?? [];
  if (jobs.length === 0) return 0;

  let handled = 0;
  for (const job of jobs) {
    if (stopping) break;
    try {
      const bytes = Buffer.from(job.payload || '', 'base64');
      await sendToPrinter(bytes);
      await api(`/print/jobs/${job.id}/mark`, { method: 'POST', body: { status: 'sent' } });
      log(`printed ${job.kind} job ${job.id} (${bytes.length} bytes)`);
      handled += 1;
    } catch (error) {
      const message = String(error?.message || error);
      log(`failed job ${job.id}: ${message}`);
      try {
        await api(`/print/jobs/${job.id}/mark`, {
          method: 'POST',
          body: { status: 'failed', error: message.slice(0, 400) },
        });
      } catch (markError) {
        log(`could not mark job ${job.id}: ${markError?.message || markError}`);
      }
    }
  }
  return handled;
}

async function main() {
  requireConfig();
  await login();
  log(
    `agent ${config.worker} ready — printer ${config.printerHost}:${config.printerPort}, poll ${config.pollMs}ms`,
  );

  const shutdown = () => {
    stopping = true;
    log('shutting down');
    setTimeout(() => process.exit(0), 50);
  };
  process.on('SIGINT', shutdown);
  process.on('SIGTERM', shutdown);

  do {
    try {
      await drainQueue();
    } catch (error) {
      log('poll failed:', error?.message || error);
      accessToken = null;
    }
    if (config.once) break;
    await new Promise((resolve) => setTimeout(resolve, config.pollMs));
  } while (!stopping);
}

main().catch((error) => {
  const message = String(error?.message || error);
  // The device gate is fail-closed: explain the one-time pairing instead of
  // leaving the operator with a bare 403.
  if (/device (authorization required|token required|not authorized)/.test(message)) {
    console.error('print agent stopped:', message);
    console.error(
      [
        'This installation requires a paired device:',
        '  1. POST /api/v1/devices/register  { "name": "print-agent", "app_type": "admin" }',
        '  2. Authorize that device in Admin → Devices.',
        '  3. Export ROS_DEVICE_ID / ROS_DEVICE_TOKEN from the registration response.',
      ].join('\n'),
    );
    process.exit(2);
  }
  console.error('print agent stopped:', message);
  process.exit(1);
});
