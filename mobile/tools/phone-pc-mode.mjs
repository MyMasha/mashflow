/**
 * Bascule l'app du téléphone en MODE PC (bridge sur le LAN), vérifie le
 * streaming, la liste des conversations, la conversation et le panneau, puis
 * restaure les réglages d'origine.
 *
 *   node tools/phone-pc-mode.mjs http://127.0.0.1:9222 http://192.168.1.24:8788
 */

const endpoint = process.argv[2] || 'http://127.0.0.1:9222';
const bridgeUrl = process.argv[3];
if (!bridgeUrl) {
  console.error('usage: node tools/phone-pc-mode.mjs <cdp> <bridgeUrl>');
  process.exit(2);
}

let nextId = 1;
const list = await (await fetch(`${endpoint}/json/list`)).json();
const page = list.find((t) => t.type === 'page') || list[0];
const socket = new WebSocket(page.webSocketDebuggerUrl);
const pending = new Map();
await new Promise((r, j) => {
  socket.addEventListener('open', () => r());
  socket.addEventListener('error', (e) => j(new Error(String(e.message))));
});
socket.addEventListener('message', (event) => {
  const msg = JSON.parse(String(event.data));
  if (msg.id && pending.has(msg.id)) {
    const { resolve, reject } = pending.get(msg.id);
    pending.delete(msg.id);
    msg.error ? reject(new Error(JSON.stringify(msg.error))) : resolve(msg.result);
  }
});
const send = (method, params = {}) =>
  new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject });
    socket.send(JSON.stringify({ id, method, params }));
    setTimeout(() => pending.has(id) && (pending.delete(id), reject(new Error(`timeout ${method}`))), 25000);
  });
const evaluate = async (expression) => {
  const res = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
  if (res.exceptionDetails) throw new Error(res.exceptionDetails.text || 'exception');
  return res.result.value;
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

await send('Runtime.enable');
const KEY = 'mashflow.mobile.settings.v1';
const previous = await evaluate(`localStorage.getItem('${KEY}')`);

const checks = [];
const check = (label, ok, detail = '') => {
  checks.push({ label, ok, detail });
  console.log(`${ok ? '✔' : '✖'} ${label.padEnd(34)} ${detail}`);
};

try {
  // 1. réglages -> mode PC
  await evaluate(`(() => {
    const s = JSON.parse(localStorage.getItem('${KEY}') || '{}');
    s.bridgeUrl = '${bridgeUrl}';
    s.bridgeToken = '';
    s.mode = 'pc';
    localStorage.setItem('${KEY}', JSON.stringify(s));
    location.hash = '#/home';
    location.reload();
  })()`);
  await sleep(5000);

  const brand = await evaluate(`(document.querySelector('#bar-brand')||{}).textContent || ''`);
  check('mode PC détecté', /PC connecté/.test(brand), brand.trim());

  const convs = await evaluate(`document.querySelectorAll('#drawer-body .convcard').length`);
  check('conversations du PC listées', Number(convs) > 0, `${convs} dans le drawer`);

  // 2. streaming
  await evaluate(`location.hash = '#/live'`);
  await sleep(4500);
  const live = JSON.parse(await evaluate(`JSON.stringify({
    canvas: (() => { const c = document.querySelector('canvas'); return c ? { w: c.width, h: c.height } : null; })(),
    stats: (document.querySelector('.live__bar .pill')||{}).textContent || '',
    overlay: !!document.querySelector('.live__overlay:not(.hidden)')
  })`));
  check('frames reçues', !!live.canvas && live.canvas.w > 100, live.canvas ? `${live.canvas.w}x${live.canvas.h}` : 'aucun canvas');
  check('latence affichée', /\d+\s*ms/.test(live.stats), live.stats.trim());
  check('pas d’erreur de stream', live.overlay === false, live.overlay ? 'overlay d’erreur visible' : 'aucun overlay');

  // 3. conversation réelle
  const convId = await evaluate(`(() => {
    const card = document.querySelector('#drawer-body .convcard');
    return card ? card.textContent.trim().slice(0, 40) : '';
  })()`);
  const firstId = await evaluate(`(() => {
    const s = JSON.parse(localStorage.getItem('mashflow.mobile.recent.v1') || '[]');
    return '';
  })()`);
  await evaluate(`location.hash = '#/home'`);
  await sleep(1200);
  const openFirst = await evaluate(`(() => {
    const card = document.querySelector('#screen .listrow');
    if (!card) return 'aucune conversation sur l\\'accueil';
    card.click();
    return 'clic';
  })()`);
  await sleep(3000);
  const chat = JSON.parse(await evaluate(`JSON.stringify({
    hash: location.hash,
    bubbles: document.querySelectorAll('.bubble--user').length,
    tools: document.querySelectorAll('.tool').length,
    md: document.querySelectorAll('.md').length,
    status: (document.querySelector('.statusline')||{}).textContent || ''
  })`));
  check('conversation ouverte', /#\/chat/.test(chat.hash), `${chat.hash} · ${openFirst}`);
  check('messages rendus', chat.bubbles + chat.tools + chat.md > 0, `${chat.bubbles} bulles · ${chat.tools} outils · ${chat.md} markdown`);

  // 4. panneau droit (Context réel)
  await evaluate(`document.querySelector('#btn-panel').click()`);
  await sleep(2500);
  const panel = JSON.parse(await evaluate(`JSON.stringify({
    open: (document.querySelector('#sheet')||{}).dataset.open,
    title: (document.querySelector('#sheet-title')||{}).textContent || '',
    text: (document.querySelector('#sheet-body')||{}).innerText || ''
  })`));
  check('panneau ouvert', panel.open === 'true', `« ${panel.title.trim()} »`);
  check('métriques de contexte', /Message/i.test(panel.text), panel.text.replace(/\s+/g, ' ').slice(0, 90));
  await evaluate(`(() => { const s = document.querySelector('#sheet'); if (s) s.dataset.open = 'false'; })()`);
} finally {
  // 5. restauration des réglages d'origine
  await evaluate(previous ? `localStorage.setItem('${KEY}', ${JSON.stringify(previous)}); location.hash = '#/home'; location.reload();` : `localStorage.removeItem('${KEY}'); location.reload();`);
  await sleep(2500);
  const restored = await evaluate(`(document.querySelector('#bar-brand')||{}).textContent || ''`);
  console.log(`↩ réglages restaurés — mode affiché : ${restored.trim()}`);
}

const failed = checks.filter((c) => !c.ok).length;
console.log(failed ? `\n${failed} contrôle(s) en échec` : '\nMODE PC VALIDÉ SUR LE TÉLÉPHONE');
socket.close();
process.exitCode = failed ? 1 : 0;
