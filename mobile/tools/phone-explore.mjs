/**
 * Explorateur de l'app mobile — visite TOUTES les routes, inventorie chaque
 * élément interactif, clique dedans un par un, capture les erreurs console et
 * enregistre une capture par écran.
 *
 *   adb forward tcp:9222 localabstract:webview_devtools_remote_<pid>
 *   node tools/phone-explore.mjs [endpoint] [dossier-sortie]
 *
 * Produit : <sortie>/report.json, <sortie>/report.md, <sortie>/<route>.png
 */

import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';

const endpoint = process.argv[2] || 'http://127.0.0.1:9222';
const outDir = process.argv[3] || 'release/explore';
const MAX_CLICKS = Number(process.argv[4] || 14);
const SETTLE_MS = 260;
const NAV_MS = 380;

const ROUTES = [
  { id: 'home', hash: '#/home' },
  { id: 'history', hash: '#/history' },
  { id: 'live', hash: '#/live' },
  { id: 'github', hash: '#/github' },
  { id: 'github-files', hash: '#/github?tab=files' },
  { id: 'github-runs', hash: '#/github?tab=runs' },
  { id: 'github-repos', hash: '#/github?tab=repos' },
  { id: 'github-issues', hash: '#/github?tab=issues' },
  { id: 'customize', hash: '#/customize' },
  { id: 'settings', hash: '#/settings' },
  { id: 'chat', hash: '#/chat' },
];

/* Destructif / irréversible : on inventorie mais on ne clique pas. */
const DANGEROUS = /supprim|delete|quitter|déconnect|deconnect|logout|réinitialis|reset|arrêt|stop|annuler le|vide|clear/i;

let nextId = 1;
const consoleErrors = [];
let currentRoute = 'boot';

function connect(wsUrl) {
  const socket = new WebSocket(wsUrl);
  const pending = new Map();
  const ready = new Promise((resolve, reject) => {
    socket.addEventListener('open', () => resolve());
    socket.addEventListener('error', (e) => reject(new Error(`ws: ${e.message || 'erreur'}`)));
  });
  socket.addEventListener('message', (event) => {
    const msg = JSON.parse(String(event.data));
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(JSON.stringify(msg.error)));
      else resolve(msg.result);
      return;
    }
    if (msg.method === 'Runtime.exceptionThrown') {
      const d = msg.params.exceptionDetails || {};
      consoleErrors.push({ route: currentRoute, kind: 'exception', text: d.text || (d.exception && d.exception.description) || 'exception' });
    }
    if (msg.method === 'Runtime.consoleAPICalled' && msg.params.type === 'error') {
      consoleErrors.push({
        route: currentRoute,
        kind: 'console.error',
        text: (msg.params.args || []).map((a) => a.value || a.description || a.type).join(' ').slice(0, 300),
      });
    }
    if (msg.method === 'Log.entryAdded' && msg.params.entry && msg.params.entry.level === 'error') {
      consoleErrors.push({ route: currentRoute, kind: 'log', text: String(msg.params.entry.text || '').slice(0, 300) });
    }
  });
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = nextId++;
      pending.set(id, { resolve, reject });
      socket.send(JSON.stringify({ id, method, params }));
      setTimeout(() => {
        if (pending.has(id)) {
          pending.delete(id);
          reject(new Error(`timeout ${method}`));
        }
      }, 20000);
    });
  return { ready, send, close: () => socket.close() };
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const SNAPSHOT_JS = `(() => {
  const visible = (n) => !!(n && (n.offsetWidth || n.offsetHeight || n.getClientRects().length));
  const label = (n) => (n.getAttribute('aria-label') || n.title || n.textContent || '').replace(/\\s+/g, ' ').trim().slice(0, 70);
  const btn = [...document.querySelectorAll('button, [role="button"], a')].filter(visible);
  const inputs = [...document.querySelectorAll('input, textarea, select')].filter(visible);
  const sheet = document.querySelector('#sheet');
  const palette = document.querySelector('#palette');
  const screen = document.querySelector('#screen');
  return JSON.stringify({
    hash: location.hash,
    docTitle: document.title,
    barBrand: (document.querySelector('#bar-brand') || {}).textContent || '',
    barTitle: (document.querySelector('#bar-title') || {}).textContent || '',
    textLen: (screen ? screen.innerText.length : 0),
    text: (screen ? screen.innerText : '').replace(/\\n{2,}/g, '\\n').slice(0, 1200),
    buttons: btn.map((n, i) => ({ i, label: label(n), tag: n.tagName.toLowerCase(), cls: (n.className || '').toString().slice(0, 40) })),
    inputs: inputs.map((n) => ({ tag: n.tagName.toLowerCase(), type: n.type || '', placeholder: n.placeholder || '', value: (n.type === 'password' ? '***' : String(n.value || '')).slice(0, 40) })),
    tabs: [...document.querySelectorAll('#tabbar .tabbar__item')].map((n) => n.textContent.trim()),
    drawerOpen: (document.querySelector('#drawer') || {}).dataset ? document.querySelector('#drawer').dataset.open : '',
    sheetOpen: sheet ? sheet.dataset.open : 'none',
    sheetTitle: sheet ? (document.querySelector('#sheet-title') || {}).textContent || '' : '',
    paletteOpen: palette ? palette.dataset.open : 'none',
    toasts: [...document.querySelectorAll('#toasts .toast')].map((n) => n.textContent.trim()),
    jsErrors: (window.__mashflowErrors || []).slice(-5)
  });
})()`;

const CLICK_JS = (index, sel) => `(() => {
  const visible = (n) => !!(n && (n.offsetWidth || n.offsetHeight || n.getClientRects().length));
  const nodes = [...document.querySelectorAll('${sel}')].filter(visible);
  const n = nodes[${index}];
  if (!n) return 'absent';
  try { n.scrollIntoView({ block: 'center' }); } catch (e) {}
  try { n.click(); return 'clic'; } catch (e) { return 'erreur: ' + e.message; }
})()`;

async function main() {
  await mkdir(outDir, { recursive: true });
  const list = await (await fetch(`${endpoint}/json/list`)).json();
  const page = list.find((t) => t.type === 'page') || list[0];
  if (!page) throw new Error('aucune page WebView exposée');

  const cdp = connect(page.webSocketDebuggerUrl);
  await cdp.ready;
  await cdp.send('Page.enable');
  await cdp.send('Runtime.enable');
  await cdp.send('Log.enable');

  const evaluate = async (expression) => {
    const res = await cdp.send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (res.exceptionDetails) throw new Error(res.exceptionDetails.text || 'exception JS');
    return res.result.value;
  };

  const shoot = async (name) => {
    // la capture peut expirer si l'écran est éteint : on ne bloque jamais la visite
    try {
      const shot = await cdp.send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
      await writeFile(path.join(outDir, `${name}.png`), Buffer.from(shot.data, 'base64'));
      return true;
    } catch (err) {
      console.log(`  [capture] ${name} indisponible (${err.message})`);
      return false;
    }
  };

  const snapshot = async () => JSON.parse(await evaluate(SNAPSHOT_JS));

  const reset = async (hash) => {
    await evaluate(`(() => { document.querySelectorAll('#toasts .toast').forEach(t => t.remove()); })()`);
    await evaluate(`location.hash = '${hash}'`);
    await sleep(NAV_MS);
  };

  const results = [];

  // état de départ
  const boot = await snapshot();
  await shoot('00-boot');

  for (const route of ROUTES) {
    currentRoute = route.id;
    const errorsBefore = consoleErrors.length;
    await reset(route.hash);
    const snap = await snapshot();
    await shoot(`${route.id}`);
    console.log(`[route] ${route.id} · ${snap.buttons.length} boutons · ${snap.inputs.length} champs · ${snap.textLen} car.`);

    const buttons = snap.buttons;
    const clicked = [];
    let attempts = 0;
    for (let i = 0; i < buttons.length; i += 1) {
      const b = buttons[i];
      if (!b.label || DANGEROUS.test(b.label)) {
        clicked.push({ label: b.label, action: 'ignoré (destructif ou sans libellé)' });
        continue;
      }
      if (attempts >= MAX_CLICKS) {
        clicked.push({ label: b.label, action: 'non cliqué (limite de sécurité atteinte)' });
        continue;
      }
      attempts += 1;
      await reset(route.hash);
      const outcome = await evaluate(CLICK_JS(i, 'button, [role="button"], a'));
      await sleep(SETTLE_MS);
      const after = await snapshot();
      const effect = [];
      if (after.hash !== snap.hash) effect.push(`navigation → ${after.hash}`);
      if (after.sheetOpen === 'true' && snap.sheetOpen !== 'true') effect.push(`sheet « ${after.sheetTitle} »`);
      if (after.paletteOpen === 'true' && snap.paletteOpen !== 'true') effect.push('palette');
      if (after.toasts.length) effect.push(`toast: ${after.toasts.join(' | ').slice(0, 80)}`);
      if (after.drawerOpen === 'true' && snap.drawerOpen !== 'true') effect.push('drawer');
      const textDelta = after.textLen - snap.textLen;
      if (!effect.length) effect.push(textDelta !== 0 ? `contenu ${textDelta > 0 ? '+' : ''}${textDelta} car.` : 'aucun effet visible');
      clicked.push({ label: b.label, action: outcome, effect: effect.join(' · ') });
      console.log(`  [clic] ${b.label.slice(0, 40)} → ${effect.join(' · ')}`);

      await evaluate(`(() => { const s = document.querySelector('#sheet'); if (s) s.dataset.open = 'false'; const p = document.querySelector('#palette'); if (p) p.dataset.open = 'false'; })()`);
    }

    results.push({
      route: route.id,
      hash: snap.hash,
      barTitle: snap.barTitle,
      barBrand: snap.barBrand,
      textLen: snap.textLen,
      text: snap.text,
      buttons: buttons.length,
      inputs: snap.inputs,
      tabs: snap.tabs,
      clicks: clicked,
      newErrors: consoleErrors.slice(errorsBefore),
    });
  }

  // palette de commandes
  currentRoute = 'palette';
  await reset('#/home');
  await evaluate(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true }))`);
  await sleep(400);
  const paletteItems = await evaluate(`JSON.stringify([...document.querySelectorAll('#palette-list .palette__item')].map(n => n.textContent.trim()))`);
  await shoot('palette');
  const paletteFiltered = await evaluate(`(() => {
    const input = document.querySelector('#palette-input');
    input.value = 'réglages'; input.dispatchEvent(new Event('input'));
    return JSON.stringify([...document.querySelectorAll('#palette-list .palette__item')].map(n => n.textContent.trim()));
  })()`);

  // drawer + barre du bas (navigation)
  currentRoute = 'navigation';
  await reset('#/home');
  await evaluate(`document.querySelector('#btn-drawer').click()`);
  await sleep(350);
  const drawer = await snapshot();
  await shoot('drawer');
  const drawerRows = await evaluate(`JSON.stringify([...document.querySelectorAll('#drawer-body .navrow, #drawer-body .convcard')].map(n => n.textContent.trim().slice(0, 40)))`);

  const tabResults = [];
  for (const [idx, name] of [[1, 'live'], [2, 'github'], [3, 'history'], [4, 'settings'], [0, 'home']]) {
    await evaluate(`document.querySelectorAll('#tabbar .tabbar__item')[${idx}].click()`);
    await sleep(450);
    const s = await snapshot();
    tabResults.push({ tab: name, hash: s.hash, barTitle: s.barTitle });
  }

  // persistance : les réglages changent-ils localStorage ?
  currentRoute = 'storage';
  await reset('#/settings');
  const storage = await evaluate(`JSON.stringify({ keys: Object.keys(localStorage), settings: JSON.parse(localStorage.getItem('mashflow.mobile.settings.v1') || '{}') })`);

  const report = {
    generatedAt: new Date().toISOString(),
    device: { endpoint, page: page.url, title: page.title },
    boot,
    routes: results,
    palette: { items: JSON.parse(paletteItems), filtered: JSON.parse(paletteFiltered) },
    drawer: { open: drawer.drawerOpen, rows: JSON.parse(drawerRows) },
    tabs: tabResults,
    storage: JSON.parse(storage),
    consoleErrors,
  };

  await writeFile(path.join(outDir, 'report.json'), JSON.stringify(report, null, 2), 'utf8');
  console.log('[ok] rapport JSON écrit');

  const md = [];
  md.push('# Exploration de l\'app mobile — rapport automatique');
  md.push('');
  md.push(`- généré : ${report.generatedAt}`);
  md.push(`- page : ${page.url}`);
  md.push(`- mode affiché : ${boot.barBrand}`);
  md.push(`- onglets : ${boot.tabs.join(' · ')}`);
  md.push('');
  for (const r of results) {
    md.push(`## ${r.route} — « ${r.barTitle} »`);
    md.push('');
    md.push(`- hash : \`${r.hash}\` · ${r.buttons} boutons · ${r.inputs.length} champs · ${r.textLen} car. de contenu`);
    if (r.inputs.length) {
      md.push(`- champs : ${r.inputs.map((i) => `${i.tag}${i.type ? `[${i.type}]` : ''}${i.placeholder ? ` « ${i.placeholder} »` : ''}`).join(', ')}`);
    }
    if (r.clicks.length) {
      md.push('');
      md.push('| bouton | clic | effet |');
      md.push('|---|---|---|');
      for (const c of r.clicks) md.push(`| ${c.label.replace(/\|/g, '/')} | ${c.action} | ${(c.effect || '').replace(/\|/g, '/')} |`);
    }
    if (r.newErrors.length) {
      md.push('');
      md.push(`**erreurs** : ${r.newErrors.map((e) => `${e.kind}: ${e.text}`).join(' · ')}`);
    }
    md.push('');
  }
  md.push('## Palette de commandes');
  md.push('');
  md.push(`- ${report.palette.items.length} commandes : ${report.palette.items.join(' · ')}`);
  md.push(`- filtre « réglages » → ${report.palette.filtered.join(' · ') || '(aucun)'}`);
  md.push('');
  md.push('## Drawer');
  md.push('');
  md.push(`- ${report.drawer.rows.length} entrées : ${report.drawer.rows.join(' · ')}`);
  md.push('');
  md.push('## Barre du bas');
  md.push('');
  md.push(report.tabs.map((t) => `- ${t.tab} → \`${t.hash}\` (${t.barTitle})`).join('\n'));
  md.push('');
  md.push('## localStorage');
  md.push('');
  md.push(`- clés : ${report.storage.keys.join(', ')}`);
  md.push('');
  if (consoleErrors.length) {
    md.push('## Erreurs console');
    md.push('');
    for (const e of consoleErrors) md.push(`- [${e.route}] ${e.kind}: ${e.text}`);
  } else {
    md.push('## Erreurs console');
    md.push('');
    md.push('- aucune');
  }
  await writeFile(path.join(outDir, 'report.md'), md.join('\n'), 'utf8');

  console.log(`rapport : ${path.join(outDir, 'report.json')} + report.md`);
  console.log(`routes explorées : ${results.length} · boutons cliqués : ${results.reduce((n, r) => n + r.clicks.filter((c) => c.action === 'clic').length, 0)} · erreurs console : ${consoleErrors.length}`);
  cdp.close();
}

main().catch((err) => {
  console.error(`✖ ${err.message}`);
  process.exitCode = 1;
});
