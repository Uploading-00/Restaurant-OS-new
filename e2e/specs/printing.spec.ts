/**
 * End-to-end printing without a physical printer: the POS order already spooled
 * its receipt/kitchen jobs server-side, so this spec runs the real LAN print
 * agent (`tools/print-agent`) against a TCP listener that records the bytes a
 * thermal printer would receive, then checks the spool reached `sent`.
 *
 * It also covers the device gate the agent has to pass: the agent signs in as
 * its own paired device (`ROS_DEVICE_ID` / `ROS_DEVICE_TOKEN`).
 */
import net from 'node:net';
import { spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { test, expect } from '@playwright/test';
import { api, type RegisteredDevice } from '../api';
import { E2E_API_URL, E2E_OWNER, E2E_STATE_PATH } from '../env';

function ownerToken(): string {
  const state = JSON.parse(readFileSync(E2E_STATE_PATH, 'utf8')) as {
    origins: { localStorage: { name: string; value: string }[] }[];
  };
  for (const origin of state.origins) {
    const entry = origin.localStorage.find((item) => item.name === 'ros.access');
    if (entry) return entry.value;
  }
  throw new Error('admin storage state has no access token');
}

test('print agent drains the spool to a paired printer and marks jobs sent', async () => {
  // A TCP "printer": it accepts the ESC/POS stream and keeps the bytes.
  const received: Buffer[] = [];
  const printer = net.createServer((socket) => {
    socket.on('data', (chunk) => received.push(Buffer.from(chunk)));
    socket.on('end', () => socket.end());
  });
  await new Promise<void>((resolve) => printer.listen(0, '127.0.0.1', resolve));
  const printerPort = (printer.address() as net.AddressInfo).port;

  try {
    const token = ownerToken();
    const pendingBefore = await api<{ total: number }>('/print/jobs?status=pending', { token });
    expect(pendingBefore.total).toBeGreaterThan(0); // the POS receipt is spooled

    // The agent's own device, authorized the way the Devices screen does it.
    const device = await api<RegisteredDevice>('/devices/register', {
      method: 'POST',
      body: { name: 'e2e-print-agent', app_type: 'admin' },
    });
    await api(`/devices/${device.device_id}/authorize`, { method: 'POST', token, body: {} });

    const agent = spawn(process.execPath, ['tools/print-agent/index.mjs', '--once'], {
      env: {
        ...process.env,
        ROS_SERVER: E2E_API_URL,
        ROS_USERNAME: E2E_OWNER.username,
        ROS_PASSWORD: E2E_OWNER.password,
        ROS_DEVICE_ID: device.device_id,
        ROS_DEVICE_TOKEN: device.device_token,
        ROS_PRINTER_HOST: '127.0.0.1',
        ROS_PRINTER_PORT: String(printerPort),
      },
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let output = '';
    agent.stdout.on('data', (chunk) => (output += String(chunk)));
    agent.stderr.on('data', (chunk) => (output += String(chunk)));
    const exitCode = await new Promise<number | null>((resolve) => agent.on('exit', resolve));

    expect(exitCode, `agent output:\n${output}`).toBe(0);
    expect(output).toContain('printed');

    const bytes = Buffer.concat(received).toString('latin1');
    expect(bytes.length, `agent output:\n${output}`).toBeGreaterThan(0);
    expect(bytes).toContain('\u001b@'); // ESC @ — printer initialisation
    expect(bytes).toContain('INV-'); // the receipt of the paid POS order

    // The spool is empty and the jobs are recorded as printed.
    const pendingAfter = await api<{ total: number }>('/print/jobs?status=pending', { token });
    expect(pendingAfter.total).toBe(0);
    const sent = await api<{ items: { kind: string }[]; total: number }>(
      '/print/jobs?status=sent',
      { token },
    );
    expect(sent.total).toBeGreaterThan(0);
    expect(sent.items.map((job) => job.kind)).toContain('receipt');
  } finally {
    await new Promise<void>((resolve) => printer.close(() => resolve()));
  }
});

test('agent without a paired device fails closed with pairing instructions', async () => {
  const agent = spawn(process.execPath, ['tools/print-agent/index.mjs', '--once'], {
    env: {
      ...process.env,
      ROS_SERVER: E2E_API_URL,
      ROS_USERNAME: E2E_OWNER.username,
      ROS_PASSWORD: E2E_OWNER.password,
      ROS_DEVICE_ID: '',
      ROS_DEVICE_TOKEN: '',
      ROS_PRINTER_HOST: '127.0.0.1',
      ROS_PRINTER_PORT: '9',
    },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let output = '';
  agent.stdout.on('data', (chunk) => (output += String(chunk)));
  agent.stderr.on('data', (chunk) => (output += String(chunk)));
  const exitCode = await new Promise<number | null>((resolve) => agent.on('exit', resolve));

  expect(exitCode, `agent output:\n${output}`).toBe(2);
  expect(output).toContain('device authorization required');
  expect(output).toContain('ROS_DEVICE_ID');
});
