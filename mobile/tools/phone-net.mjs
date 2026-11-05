/**
 * Capture les requêtes réseau en échec (URL + statut) pendant une visite de routes.
 *
 *   node tools/phone-net.mjs [endpoint] [routes...]
 */

const endpoint = process.argv[2] || 'http://127.0.0.1:9222';
const routes = process.argv.slice(3);
const ROUTES = routes.length ? routes : ['#/github', '#/github?tab=repos', '#/github?tab=runs', '#/github?tab=files', '#/github?tab=issues', '#/live', '#/chat', '#/settings'];

let nextId = 1;
const failures = [];
const socket = new WebSocket((await (await fetch(`${endpoint}/json/list`)).json()).find((t) => t.type === 'page').webSocketDebuggerUrl);
const pending = new Map();
const ready = new Promise((r) => socket.addEventListener('open', () => r()));
socket.addEventListener('message', (event) => {
  const msg = JSON.parse(String(event.data));
  if (msg.id && pending.has(msg.id)) {
    const { resolve, reject } = pending.get(msg.id);
    pending.delete(msg.id);
    msg.error ? reject(new Error(JSON.stringify(msg.error))) : resolve(msg.result);
    return;
  }
  if (msg.method === 'Log.entryAdded') {
    const e = msg.params.entry;
    if (e.level === 'error') failures.push({ source: e.source, url: e.url || '', text: String(e.text).slice(0, 120) });
  }
  if (msg.method === 'Network.responseReceived') {
    const r = msg.params.response;
    if (r.status >= 400) failures.push({ source: 'network', url: r.url, text: `HTTP ${r.status}` });
  }
  if (msg.method === 'Network.loadingFailed') {
    failures.push({ source: 'network', url: msg.params.requestId, text: `${msg.params.errorText} (${msg.params.blockedReason || 'n/a'})` });
  }
});
const send = (method, params = {}) =>
  new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject });
    socket.send(JSON.stringify({ id, method, params }));
    setTimeout(() => pending.has(id) && (pending.delete(id), reject(new Error(`timeout ${method}`))), 15000);
  });

await ready;
await send('Log.enable');
await send('Network.enable');
await send('Runtime.enable');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

for (const route of ROUTES) {
  const before = failures.length;
  await send('Runtime.evaluate', { expression: `location.hash = '${route}'` });
  await sleep(1500);
  const added = failures.slice(before);
  console.log(`\n${route} → ${added.length} échec(s)`);
  for (const f of added) console.log(`   [${f.source}] ${f.text}  ${f.url.slice(0, 120)}`);
}

console.log(`\ntotal : ${failures.length}`);
socket.close();
