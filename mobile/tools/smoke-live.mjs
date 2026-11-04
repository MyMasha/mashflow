#!/usr/bin/env node
/**
 * Live smoke test: spawns bridge.py against the REAL desktop store and checks
 * the whole chain end to end (health → conversations → events → view model →
 * screen frame → config), then shuts it down.
 *
 *   node tools/smoke-live.mjs            # real store, read-only, port picked
 *   node tools/smoke-live.mjs --url http://127.0.0.1:8788 --token 123456
 */

import { spawn } from 'node:child_process';
import net from 'node:net';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { toViewItems, normalizeConversation } from '../app/js/lib/events.js';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

function freePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on('error', reject);
    srv.listen(0, '127.0.0.1', () => {
      const { port } = srv.address();
      srv.close(() => resolve(port));
    });
  });
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function get(url, headers = {}) {
  const res = await fetch(url, { headers });
  if (!res.ok) throw new Error(`${url} -> ${res.status}`);
  const ct = res.headers.get('content-type') || '';
  return ct.includes('json') ? res.json() : res.arrayBuffer();
}

async function main() {
  const args = process.argv.slice(2);
  const urlFlag = args.indexOf('--url');
  const tokenFlag = args.indexOf('--token');
  const external = urlFlag >= 0 ? args[urlFlag + 1] : '';
  const token = tokenFlag >= 0 ? args[tokenFlag + 1] : '';

  let child = null;
  let base = external;
  if (!base) {
    const port = await freePort();
    base = `http://127.0.0.1:${port}`;
    child = spawn('python', [path.join(ROOT, 'bridge', 'bridge.py'), '--no-auth', '--host', '127.0.0.1', '--port', String(port)], {
      cwd: ROOT,
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    child.stdout.on('data', () => {});
    child.stderr.on('data', () => {});
    const deadline = Date.now() + 25000;
    for (;;) {
      try {
        await get(`${base}/api/health`);
        break;
      } catch {
        if (Date.now() > deadline) throw new Error('bridge did not start in 25 s');
        await sleep(300);
      }
    }
  }

  const headers = token ? { 'X-MashFlow-Token': token } : {};
  const rows = [];
  const check = (label, ok, detail) => {
    rows.push({ label, ok, detail });
    if (!ok) process.exitCode = 1;
  };

  try {
    const health = await get(`${base}/api/health`, headers);
    check('health', health.app === 'mashflow-bridge', `${health.host} · py${health.python} · ${health.app_running ? 'MashFlow détecté' : 'app non détectée'}`);

    const status = await get(`${base}/api/pc/status`, headers);
    check('pc/status', Boolean(status.screen), status.window ? `fenêtre "${status.window.title}" ${status.window.w}x${status.window.h}` : 'aucune fenêtre MashFlow');

    const conversations = await get(`${base}/api/conversations`, headers);
    check('conversations', Array.isArray(conversations) && conversations.length > 0, `${conversations.length} conversation(s) dans le store`);

    if (conversations.length) {
      const first = conversations[0];
      const conv = normalizeConversation(first.id, first.meta);
      const events = await get(`${base}/api/conversations/${first.id}/events?tail=1&limit=40`, headers);
      const items = toViewItems(events.events);
      const kinds = {};
      for (const item of items) kinds[item.type] = (kinds[item.type] || 0) + 1;
      check(
        'events → view models',
        items.length > 0,
        `"${conv.title.slice(0, 40)}" · ${events.total} events · ${items.length} items (${Object.entries(kinds).map(([k, v]) => `${k}:${v}`).join(', ')})`,
      );
      const config = await get(`${base}/api/config`, headers);
      check('config', Array.isArray(config.skills), `${config.active.provider || '—'}/${config.active.model || '—'} · ${config.skills.length} skills · ${config.mcp.length} mcp`);
    }

    try {
      const frame = await get(`${base}/api/screen/frame.jpg?q=50&s=40`, headers);
      const bytes = new Uint8Array(frame);
      const jpeg = bytes[0] === 0xff && bytes[1] === 0xd8;
      check('screen frame', jpeg && bytes.length > 2000, `${Math.round(bytes.length / 1024)} KB · JPEG ${jpeg ? 'OK' : 'INVALIDE'}`);
    } catch (err) {
      check('screen frame', false, err.message);
    }

    const index = await fetch(`${base}/`).then((r) => r.text());
    check('static app', index.includes('id="screen"') && index.includes('MashFlow'), 'index.html servi par le bridge');
  } finally {
    if (child) child.kill();
  }

  const width = Math.max(...rows.map((r) => r.label.length)) + 2;
  console.log('');
  console.log('MashFlow Mobile — smoke test bout en bout');
  console.log('-'.repeat(width + 60));
  for (const row of rows) {
    console.log(`${row.ok ? '✔' : '✖'} ${row.label.padEnd(width)} ${row.detail}`);
  }
  console.log('-'.repeat(width + 60));
  console.log(rows.every((r) => r.ok) ? 'TOUT EST VERT' : 'DES CONTROLES ONT ECHOUE');
}

main().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
