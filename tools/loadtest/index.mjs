#!/usr/bin/env node
/**
 * Restaurant OS — read-path load test (optional component).
 *
 * Hammers the read endpoints a busy service keeps calling (POS catalog, tables,
 * order list, health) and reports throughput, latency percentiles and the error
 * rate. Written as a real client: it signs in through `/auth/login` with a
 * paired device, so the numbers include auth middleware, RBAC and SQL.
 *
 * Two modes:
 *   ROS_MODE=read  (default) — GET-only; safe on any environment.
 *   ROS_MODE=write — runs the full POS checkout as fast as possible: create a
 *     takeaway order, submit it to the kitchen, pay it in full (invoice + KDS
 *     ticket + stock movements). It WRITES hundreds of orders, so it refuses
 *     to start unless ROS_ALLOW_WRITE_LOAD=1 and you point it at a disposable
 *     database (e.g. the E2E one). Never run it against production.
 *
 * Requirements: Node 20+ (built-in fetch). No dependencies.
 *
 * Usage:
 *   ROS_SERVER=http://127.0.0.1:8080 ROS_USERNAME=owner ROS_PASSWORD=… \
 *   ROS_DEVICE_ID=… ROS_DEVICE_TOKEN=… node tools/loadtest/index.mjs
 *
 * Optional: ROS_CONCURRENCY (8), ROS_DURATION_SEC (10), ROS_PATHS
 * (comma-separated, each with its own query string), ROS_MAX_ERROR_RATE (0.01),
 * ROS_MAX_P95_MS (1000), ROS_MODE (read|write), ROS_ALLOW_WRITE_LOAD (0|1).
 */

import process from 'node:process';

const config = {
  server: (process.env.ROS_SERVER || 'http://127.0.0.1:8080').replace(/\/+$/, ''),
  username: process.env.ROS_USERNAME || '',
  password: process.env.ROS_PASSWORD || '',
  deviceId: process.env.ROS_DEVICE_ID || '',
  deviceToken: process.env.ROS_DEVICE_TOKEN || '',
  concurrency: Math.max(1, Number(process.env.ROS_CONCURRENCY || 8)),
  durationSec: Math.max(1, Number(process.env.ROS_DURATION_SEC || 10)),
  maxErrorRate: Number(process.env.ROS_MAX_ERROR_RATE || 0.01),
  maxP95Ms: Number(process.env.ROS_MAX_P95_MS || 1000),
  paths: (process.env.ROS_PATHS ||
    '/products?page_size=50,/tables,/orders?page_size=20,/system/health')
    .split(',')
    .map((path) => path.trim())
    .filter(Boolean),
  mode: (process.env.ROS_MODE || 'read').toLowerCase(),
};

const latencies = [];
let requests = 0;
let failures = 0;
let accessToken = null;
let lastError = null;

function requireConfig() {
  const missing = [];
  if (!config.username) missing.push('ROS_USERNAME');
  if (!config.password) missing.push('ROS_PASSWORD');
  if (missing.length) {
    console.error(`Missing required environment: ${missing.join(', ')}`);
    process.exit(2);
  }
}

async function login() {
  const response = await fetch(`${config.server}/api/v1/auth/login`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      username: config.username,
      password: config.password,
      ...(config.deviceId && config.deviceToken
        ? { device_id: config.deviceId, device_token: config.deviceToken, app_type: 'admin' }
        : {}),
    }),
  });
  const body = await response.json().catch(() => null);
  if (!response.ok || !body?.success) {
    const message = body?.error?.message || `HTTP ${response.status}`;
    console.error(`login failed: ${message}`);
    if (/device/.test(message)) {
      console.error(
        'Pair a device first: POST /api/v1/devices/register {name, app_type} → authorize it → ROS_DEVICE_ID/ROS_DEVICE_TOKEN.',
      );
    }
    process.exit(2);
  }
  accessToken = body.data.access_token;
}

/** One API call; returns parsed envelope plus HTTP status and timing. */
async function call(method, path, body) {
  const started = process.hrtime.bigint();
  try {
    const response = await fetch(`${config.server}/api/v1${path}`, {
      method,
      headers: {
        Authorization: `Bearer ${accessToken}`,
        ...(body === undefined ? {} : { 'Content-Type': 'application/json' }),
      },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const json = await response.json().catch(() => null);
    return {
      ok: response.ok && json?.success === true,
      status: response.status,
      data: json?.data,
      error: json?.error?.message || `HTTP ${response.status}`,
      elapsedMs: Number(process.hrtime.bigint() - started) / 1e6,
    };
  } catch (error) {
    return {
      ok: false,
      status: 0,
      error: error?.message || 'network error',
      elapsedMs: Number(process.hrtime.bigint() - started) / 1e6,
    };
  }
}

/** Pick one active product and the cash payment method; fail loudly if none. */
async function writePreflight() {
  const products = await call('GET', '/products?page_size=5&is_active=true');
  const product = products.ok ? products.data?.items?.[0] : null;
  const methods = await call('GET', '/payment-methods');
  const method = methods.ok
    ? (methods.data?.items ?? []).find((m) => m.code === 'cash') ?? methods.data?.items?.[0]
    : null;
  if (!product || !method) {
    console.error(
      `write preflight failed: ${product ? '' : 'no active product'} ${method ? '' : 'no payment method'} (${products.error || methods.error})`,
    );
    process.exit(2);
  }
  const shift = await call('GET', '/shifts/current');
  if (!shift.data?.shift) {
    console.error('write preflight failed: no open shift — payments would not be attributed to one');
    process.exit(2);
  }
  return { productId: product.id, methodId: method.id, shiftNumber: shift.data.shift.shift_number };
}

/**
 * Full POS checkout, timed end to end: create (draft) → submit to kitchen →
 * pay the total. On any failure the order is cancelled so the database is not
 * left with dangling draft orders.
 */
async function checkout(fixture, iteration) {
  const started = process.hrtime.bigint();
  let orderId = null;
  let ok = false;
  try {
    const created = await call('POST', '/orders', {
      order_type: 'takeaway',
      guest_count: 1,
      items: [{ product_id: fixture.productId, quantity: 1 }],
    });
    if (!created.ok) {
      requests += 1;
      failures += 1;
      lastError = `create ${created.status} ${created.error}`;
      return;
    }
    orderId = created.data.id;
    const total = created.data.total;
    const version = created.data.version;

    const submitted = await call('POST', `/orders/${orderId}/submit`, { expected_version: version });
    if (!submitted.ok) throw new Error(`submit ${submitted.status} ${submitted.error}`);

    const paid = await call('POST', `/orders/${orderId}/payments`, {
      payment_method_id: fixture.methodId,
      amount: total,
      idempotency_key: `load-${process.pid}-${Date.now()}-${iteration}`,
    });
    if (!paid.ok) throw new Error(`pay ${paid.status} ${paid.error}`);
    ok = paid.data.order_status === 'completed';
    if (!ok) lastError = `order stayed ${paid.data.order_status} after full payment`;
  } catch (error) {
    lastError = error?.message || String(error);
    if (orderId) await call('POST', `/orders/${orderId}/cancel`, { reason: 'load test cleanup' });
  } finally {
    requests += 1;
    const elapsed = Number(process.hrtime.bigint() - started) / 1e6;
    if (ok) latencies.push(elapsed);
    else failures += 1;
  }
}

async function hit(path) {
  const started = process.hrtime.bigint();
  let ok = false;
  try {
    const response = await fetch(`${config.server}/api/v1${path}`, {
      headers: { Authorization: `Bearer ${accessToken}` },
    });
    // Drain the body so the connection is reusable and the timing is complete.
    await response.arrayBuffer();
    ok = response.ok;
  } catch {
    ok = false;
  }
  const elapsedMs = Number(process.hrtime.bigint() - started) / 1e6;
  requests += 1;
  if (!ok) failures += 1;
  else latencies.push(elapsedMs);
}

function percentile(sorted, fraction) {
  if (sorted.length === 0) return 0;
  const index = Math.min(sorted.length - 1, Math.max(0, Math.ceil(fraction * sorted.length) - 1));
  return sorted[index];
}

async function worker(deadline, fixture) {
  let cursor = 0;
  while (Date.now() < deadline) {
    if (fixture) await checkout(fixture, cursor);
    else await hit(config.paths[cursor % config.paths.length]);
    cursor += 1;
  }
}

async function main() {
  requireConfig();
  const write = config.mode === 'write';
  if (!['read', 'write'].includes(config.mode)) {
    console.error(`unknown ROS_MODE=${config.mode} (use read or write)`);
    process.exit(2);
  }
  if (write && process.env.ROS_ALLOW_WRITE_LOAD !== '1') {
    console.error(
      'ROS_MODE=write creates real orders and invoices: set ROS_ALLOW_WRITE_LOAD=1 and use a disposable database.',
    );
    process.exit(2);
  }
  await login();
  const fixture = write ? await writePreflight() : null;
  if (fixture) console.error(`write mode: shift #${fixture.shiftNumber}, product ${fixture.productId}`);

  const startedAt = Date.now();
  const deadline = startedAt + config.durationSec * 1000;
  await Promise.all(Array.from({ length: config.concurrency }, () => worker(deadline, fixture)));
  const elapsedSec = (Date.now() - startedAt) / 1000;

  latencies.sort((a, b) => a - b);
  const errorRate = requests === 0 ? 1 : failures / requests;
  const summary = {
    server: config.server,
    mode: config.mode,
    ...(write ? {} : { paths: config.paths }),
    ...(lastError ? { last_error: lastError } : {}),
    concurrency: config.concurrency,
    duration_sec: Number(elapsedSec.toFixed(2)),
    requests,
    failures,
    error_rate: Number((errorRate * 100).toFixed(2)),
    requests_per_sec: Number((requests / elapsedSec).toFixed(1)),
    p50_ms: Number(percentile(latencies, 0.5).toFixed(1)),
    p95_ms: Number(percentile(latencies, 0.95).toFixed(1)),
    p99_ms: Number(percentile(latencies, 0.99).toFixed(1)),
    max_ms: Number((latencies.at(-1) ?? 0).toFixed(1)),
  };
  console.log(JSON.stringify(summary, null, 2));

  const problems = [];
  if (requests === 0) problems.push('no successful requests');
  if (errorRate > config.maxErrorRate) {
    problems.push(`error rate ${summary.error_rate}% > ${(config.maxErrorRate * 100).toFixed(2)}%`);
  }
  if (summary.p95_ms > config.maxP95Ms) {
    problems.push(`p95 ${summary.p95_ms}ms > ${config.maxP95Ms}ms`);
  }
  if (problems.length) {
    console.error(`load test failed: ${problems.join('; ')}`);
    process.exit(1);
  }
  console.log('load test passed');
}

main().catch((error) => {
  console.error('load test stopped:', error?.message || error);
  process.exit(1);
});
