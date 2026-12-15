/* Real DOM tests (jsdom): the shell must boot, route, and render the desktop
 * conversation anatomy from raw desktop events.
 * Run: node --test tests/dom.test.mjs
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { promises as fs } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { JSDOM } from 'jsdom';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const APP = path.resolve(HERE, '..', 'app');

const GLOBAL_KEYS = [
  'window', 'document', 'navigator', 'location', 'localStorage', 'sessionStorage',
  'HTMLElement', 'HTMLInputElement', 'Node', 'Event', 'CustomEvent', 'KeyboardEvent',
  'MouseEvent', 'PointerEvent', 'getComputedStyle', 'Blob', 'createImageBitmap',
];

const wait = (ms = 30) => new Promise((r) => setTimeout(r, ms));

async function bootDom({ fetchImpl } = {}) {
  const html = await fs.readFile(path.join(APP, 'index.html'), 'utf8');
  const dom = new JSDOM(html, { url: 'http://localhost:8788/', pretendToBeVisual: true });
  const { window } = dom;

  const saved = {};
  const define = (key, value) => {
    Object.defineProperty(globalThis, key, { value, configurable: true, writable: true, enumerable: true });
  };
  for (const key of GLOBAL_KEYS) {
    saved[key] = { had: key in globalThis, value: globalThis[key] };
    if (window[key] !== undefined) define(key, window[key]);
  }
  define('window', window);
  define('document', window.document);
  // no bridge in these tests unless a case provides one
  const stub = fetchImpl || (async () => {
    throw new Error('offline');
  });
  saved.fetch = { had: 'fetch' in globalThis, value: globalThis.fetch };
  define('fetch', stub);
  window.fetch = stub;

  const restore = () => {
    for (const [key, prev] of Object.entries(saved)) {
      if (!prev.had) {
        delete globalThis[key];
      } else {
        Object.defineProperty(globalThis, key, { value: prev.value, configurable: true, writable: true, enumerable: true });
      }
    }
  };

  return { dom, window, document: window.document, restore };
}

let bootCounter = 0;

async function loadMain(window) {
  bootCounter += 1;
  window.document.dispatchEvent(new window.Event('DOMContentLoaded'));
  const mod = await import(`../app/js/main.js?dom=${bootCounter}`);
  await wait(80);
  return mod;
}

test('shell boots offline: GitHub mode, 3 tabs (Chat, Project, Settings), drawer and live chat composer', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const mod = await loadMain(window);

  assert.equal(mod.app.mode, 'github', 'without a bridge the app must fall back to GitHub mode');

  const tabs = [...document.querySelectorAll('#tabbar .tabbar__item')];
  assert.equal(tabs.length, 3, 'bottom nav has Chat (left), Project (middle), Settings (right)');
  assert.deepEqual(
    tabs.map((b) => b.textContent.trim()),
    ['Chat', 'Project', 'Réglages'],
  );

  const navrows = [...document.querySelectorAll('#drawer-body .navrow')].map((n) => n.textContent.trim());
  assert.ok(navrows.some((l) => l.includes('Nouvelle conversation')), 'drawer has the New Conversation row');
  assert.ok(navrows.some((l) => l.includes('Historique des conversations')));
  assert.ok(navrows.some((l) => l.includes('Personnaliser')));

  const brand = document.querySelector('#bar-brand').textContent;
  assert.ok(brand.includes('Mode GitHub'), `brand should show the resolved mode, got "${brand}"`);

  assert.ok(document.querySelector('#screen .thread'), 'chat thread is rendered above composer');
  assert.ok(document.querySelector('#screen .composer-dock .composer textarea'), 'chat composer is rendered at the bottom');
});

test('navigation switches screens and re-renders the app bar', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const mod = await loadMain(window);

  window.location.hash = '#/settings';
  await wait(60);
  const settings = document.querySelector('#screen');
  assert.ok(/Connexion PC/.test(settings.textContent), 'settings screen rendered');
  assert.ok(settings.querySelectorAll('input, select').length >= 6, 'settings exposes its inputs');
  assert.ok(/Réglages/.test(document.querySelector('#bar-title').textContent));

  mod.app.navigate('#/history');
  await wait(60);
  assert.ok(/Project|Historique/.test(document.querySelector('#bar-title').textContent), 'app bar title follows the route');
  assert.ok(document.querySelector('#screen .searchbar input'), 'history has the search field');
  assert.ok(document.querySelector('#screen .segmented'), 'history has the All/Active/Pinned/Archived filter');
  const filters = [...document.querySelectorAll('#screen .segmented button')].map((b) => b.textContent.trim());
  assert.deepEqual(filters, ['Toutes', 'Actives', 'Épinglées', 'Archivées']);
  assert.ok(/Aucune conversation ne correspond/.test(document.querySelector('#screen').textContent), 'empty state is shown');

  mod.app.navigate('#/live');
  await wait(60);
  assert.ok(/PC injoignable/.test(document.querySelector('#screen').textContent), 'live screen shows the offline state');
});

test('command palette opens, filters and closes', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  await loadMain(window);

  window.document.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true }));
  await wait(30);
  const palette = document.querySelector('#palette');
  assert.equal(palette.dataset.open, 'true');
  const items = [...document.querySelectorAll('#palette-list .palette__item')];
  assert.ok(items.length >= 8, 'palette lists the shell actions');

  const input = document.querySelector('#palette-input');
  input.value = 'github';
  input.dispatchEvent(new window.Event('input'));
  await wait(160);
  const filtered = [...document.querySelectorAll('#palette-list .palette__item')].map((n) => n.textContent);
  assert.ok(filtered.length >= 1 && filtered.every((l) => /github/i.test(l)), 'palette filters on the query');

  window.document.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  await wait(20);
  assert.equal(document.querySelector('#palette').dataset.open, 'false');
});

/* ------------------------------------------------------------- chat view --- */

const desktopEvents = [
  {
    kind: 'MessageEvent',
    source: 'user',
    llm_message: { role: 'user', content: [{ type: 'text', text: 'Liste les fichiers du projet' }] },
  },
  {
    kind: 'ActionEvent',
    source: 'agent',
    tool_name: 'terminal',
    tool_call_id: 'call_1',
    action: { kind: 'TerminalAction', command: 'ls -la' },
    tool_call: { id: 'call_1', name: 'terminal', arguments: '{"command":"ls -la"}' },
  },
  {
    kind: 'ObservationEvent',
    source: 'environment',
    tool_name: 'terminal',
    tool_call_id: 'call_1',
    observation: { kind: 'TerminalObservation', content: [{ type: 'text', text: 'total 4\n-rw-r--r-- README.md' }], is_error: false },
  },
  {
    kind: 'MessageEvent',
    source: 'agent',
    llm_message: { role: 'assistant', content: [{ type: 'text', text: '**3 fichiers** trouvés :\n\n- `README.md`' }] },
  },
  { kind: 'AgentErrorEvent', source: 'agent', error: 'sandbox unreachable' },
];

test('conversation screen renders the desktop anatomy from raw events', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  await loadMain(window);

  const chatMod = await import('../app/js/ui/screens/chat.js');
  const app = {
    mode: 'pc',
    currentId: 'conv-1',
    settings: { language: 'fr' },
    navigate: () => {},
    pc: {
      events: async (_id, opts) => ({
        start: 0,
        total: desktopEvents.length,
        meta: { execution_status: 'running', llm_model: 'deepseek-chat', title: 'Test' },
        events: opts && opts.tail ? desktopEvents : [],
      }),
      key: async () => ({ ok: true }),
      sendMessage: async () => ({ ok: true }),
    },
  };

  const node = chatMod.render(app, new URLSearchParams('id=conv-1'));
  document.getElementById('screen').replaceChildren(node);
  await wait(80);
  t.after(() => chatMod.destroy());

  const user = document.querySelector('#screen .bubble--user');
  assert.ok(user && user.textContent.includes('Liste les fichiers'), 'user bubble rendered');

  const tool = document.querySelector('#screen .tool');
  assert.ok(tool, 'tool card rendered');
  assert.ok(/terminal · ls -la/.test(tool.querySelector('.tool__name').textContent), 'tool label mirrors the desktop card');
  assert.ok(/total 4/.test(tool.querySelector('.tool__out').textContent), 'observation output shown');
  assert.ok(tool.querySelector('.dot--ok'), 'finished tool gets the green dot');

  const md = document.querySelector('#screen .md');
  assert.ok(md.querySelector('strong'), 'markdown bold rendered');
  assert.ok(md.querySelector('code'), 'inline code rendered');

  const err = document.querySelector('#screen .errcard');
  assert.ok(err && /sandbox unreachable/.test(err.textContent), 'agent error card rendered');

  assert.ok(/En cours/.test(document.querySelector('#screen .statusline').textContent), 'running status line');
  assert.ok(document.querySelector('#screen .composer'), 'composer dock is present');
});

/* -------------------------------------------------------- other screens --- */

test('github screen without a token asks for one', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  await loadMain(window);
  const ghMod = await import('../app/js/ui/screens/github.js');
  const app = {
    settings: { githubToken: '', githubRepo: '', githubBranch: 'main', language: 'fr' },
    navigate: () => {},
    setSettings: () => {},
  };
  const node = ghMod.render(app, new URLSearchParams());
  document.getElementById('screen').replaceChildren(node);
  await wait(30);
  assert.ok(/jeton GitHub/i.test(node.textContent), 'token banner shown');
  assert.ok(node.querySelector('.btn'), 'call to action present');
});

test('live screen falls back to the offline state without a PC', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  await loadMain(window);
  const liveMod = await import('../app/js/ui/screens/live.js');
  const app = { mode: 'github', settings: { streamFps: 6 }, pc: null, connect: async () => false, navigate: () => {} };
  const node = liveMod.render(app, new URLSearchParams());
  document.getElementById('screen').replaceChildren(node);
  await wait(30);
  assert.ok(/PC injoignable/.test(node.textContent));
  assert.ok(node.querySelector('button'), 'retry button present');
});

/* ------------------------------------------------- événements de mise à jour --- */

/*
 * Le pont natif (MainActivity.emitUpdateEvent) publie
 * `new CustomEvent('mashflow:update', { detail: { phase, percent, message, version } })`.
 * Régression corrigée : main.js lisait `detail.state`, un champ que le natif
 * n'envoie jamais. Résultat sur le téléphone : un échec de téléchargement
 * s'affichait comme « Téléchargement 0 % » et la fin du téléchargement restait
 * silencieuse. Ce test verrouille le contrat réellement émis par le Java.
 */
function fireUpdate(window, detail) {
  window.dispatchEvent(new window.CustomEvent('mashflow:update', { detail }));
}

function lastToast(document) {
  const stack = document.getElementById('toasts');
  const nodes = stack ? [...stack.querySelectorAll('.toast')] : [];
  return nodes[nodes.length - 1] || null;
}

test("mise à jour : une erreur de téléchargement native s'affiche comme une erreur", async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  await loadMain(window);
  fireUpdate(window, { phase: 'error', percent: 0, message: 'GitHub HTTP 403', version: '9.9.9' });
  await wait(20);
  const toast = lastToast(document);
  assert.ok(toast, 'un toast est affiché');
  assert.ok(toast.classList.contains('toast--error'), `toast d'erreur attendu, reçu « ${toast.className} »`);
  assert.ok(/GitHub HTTP 403/.test(toast.textContent), 'le message natif est repris tel quel');
  assert.ok(!/Téléchargement/.test(toast.textContent), "une erreur ne doit pas être présentée comme une progression");
});

test("mise à jour : la fin du téléchargement (phase ready) est annoncée", async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  await loadMain(window);
  fireUpdate(window, { phase: 'download', percent: 42, message: '', version: '9.9.9' });
  await wait(20);
  assert.ok(/42/.test(lastToast(document).textContent), 'la progression réelle est affichée');
  fireUpdate(window, { phase: 'ready', percent: 100, message: 'MashFlow-Mobile-9.9.9.apk', version: '9.9.9' });
  await wait(20);
  const toast = lastToast(document);
  assert.ok(toast.classList.contains('toast--ok'), `toast de succès attendu, reçu « ${toast.className} »`);
  assert.ok(/APK prêt/.test(toast.textContent), 'l’installeur est annoncé');
});

test('mise à jour : l’ancien champ state reste toléré', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  await loadMain(window);
  fireUpdate(window, { state: 'error', error: 'réseau coupé' });
  await wait(20);
  const toast = lastToast(document);
  assert.ok(toast.classList.contains('toast--error'), 'state/error encore compris');
  assert.ok(/réseau coupé/.test(toast.textContent));
});

/* ------------------------------ modales, scrims, inert, alias, PIN, toasts --- */

test('sheet & palette : backdrop scrim unifié, #app.inert, restauration focus et fermeture Escape/clic extérieur', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const mod = await loadMain(window);
  const domMod = await import('../app/js/ui/dom.js');

  const appRoot = document.getElementById('app');
  const triggerBtn = document.getElementById('btn-palette');
  triggerBtn.focus();

  // Palette
  mod.openPalette();
  assert.equal(document.getElementById('palette').dataset.open, 'true');
  assert.equal(appRoot.inert, true, '#app est inert quand la palette est ouverte');
  const palScrim = document.getElementById('palette-scrim');
  assert.ok(palScrim && palScrim.dataset.for === 'palette', 'scrim dédié palette présent');
  palScrim.click();
  assert.equal(document.getElementById('palette').dataset.open, 'false', 'clic extérieur ferme la palette');
  assert.equal(appRoot.inert, false, '#app redevient interactif');
  assert.equal(document.activeElement, triggerBtn, 'focus restauré sur le déclencheur');

  // Sheet
  domMod.openSheet('Test Sheet', domMod.el('button', { type: 'button', text: 'Action' }));
  assert.equal(document.getElementById('sheet').dataset.open, 'true');
  assert.equal(appRoot.inert, true, '#app est inert quand une sheet est ouverte');
  const sheetScrim = document.getElementById('sheet-scrim');
  assert.ok(sheetScrim && sheetScrim.dataset.for === 'sheet', 'scrim unifié de sheet présent');
  sheetScrim.click();
  assert.equal(document.getElementById('sheet').dataset.open, 'false', 'clic sur le backdrop ferme la sheet');
  assert.equal(document.getElementById('sheet-scrim'), null);
  assert.equal(appRoot.inert, false);
});

test('alias #/c/<id> route vers chat avec id et écran de verrouillage PIN fonctionne', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  window.localStorage.setItem(
    'mashflow.mobile.settings.v1',
    JSON.stringify({ appLockPin: '2468', language: 'fr' }),
  );
  const mod = await loadMain(window);

  // Overlay PIN affiché au boot
  const overlay = document.querySelector('[data-testid="pin-lock-overlay"]');
  assert.ok(overlay, 'overlay de verrouillage PIN affiché au démarrage');
  assert.equal(document.getElementById('app').inert, true, '#app bloqué tant que le PIN n’est pas validé');

  const pinInput = overlay.querySelector('[data-testid="pin-lock-input"]');
  const submitBtn = overlay.querySelector('[data-testid="pin-lock-submit"]');
  pinInput.value = '0000';
  submitBtn.click();
  assert.match(overlay.querySelector('[data-testid="pin-lock-error"]').textContent, /incorrect/i, 'erreur claire sur mauvais PIN');
  assert.equal(mod.isAppLocked(), true);

  pinInput.value = '2468';
  submitBtn.click();
  assert.equal(mod.isAppLocked(), false, 'bon PIN déverrouille l’application');
  assert.equal(document.getElementById('app').inert, false);

  // Alias #/c/<id>
  mod.app.navigate('#/c/local-99');
  await wait(40);
  assert.equal(mod.app.screenName, 'chat');
  assert.equal(mod.app.currentId, 'local-99');
});

test('toasts : maximum 3 simultanés et fermables au clic / bouton ×', async (t) => {
  const { document, restore } = await bootDom();
  t.after(restore);
  const domMod = await import('../app/js/ui/dom.js');

  for (let i = 1; i <= 5; i += 1) domMod.toast(`Toast ${i}`, 'info', 60_000);
  const stack = document.getElementById('toasts');
  assert.equal(stack.querySelectorAll('.toast').length, 3, 'la pile est plafonnée à 3 toasts');
  assert.match(stack.textContent, /Toast 5/);
  assert.ok(!/Toast 1/.test(stack.textContent), 'les plus anciens sont évincés');

  stack.querySelector('.toast__close').click();
  assert.equal(stack.querySelectorAll('.toast').length, 2, 'le bouton × ferme le toast immédiatement');
  stack.querySelector('.toast').click();
  assert.equal(stack.querySelectorAll('.toast').length, 1, 'le clic sur le toast le ferme immédiatement');
});
