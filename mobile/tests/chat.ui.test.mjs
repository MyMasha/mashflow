/* Tests DOM (jsdom) de l'écran conversation.
 *
 * Couvre les corrections de l'audit :
 *   (a) rendu des 5 types d'items (user / assistant / tool / reasoning / error)
 *   (b) deux polls qui se chevauchent ne dupliquent pas un message
 *   (c) une réponse tardive de la conversation A ne fuit pas dans B
 *   (d) rendu incrémental : paint() réutilise les nœuds déjà rendus
 *   (e) le bouton Stop devient visible quand le statut est `running`
 *
 * Run: node --test tests/chat.ui.test.mjs
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { promises as fs } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { JSDOM } from 'jsdom';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const APP = path.resolve(HERE, '..', 'app');

/* --------------------------------------------------------------------------
 * Helper jsdom — copie de tests/dom.test.mjs (ce fichier ne doit pas être
 * modifié : d'autres agents l'éditent en parallèle).
 * ------------------------------------------------------------------------ */

const GLOBAL_KEYS = [
  'window', 'document', 'navigator', 'location', 'localStorage', 'sessionStorage',
  'HTMLElement', 'HTMLInputElement', 'Node', 'Event', 'CustomEvent', 'KeyboardEvent',
  'MouseEvent', 'PointerEvent', 'getComputedStyle', 'Blob', 'createImageBitmap',
];

const wait = (ms = 30) => new Promise((r) => setTimeout(r, ms));

async function bootDom({ fetchImpl } = {}) {
  // html:true n'est pas utilisé ici : on charge le vrai index.html pour avoir
  // #screen et #toasts, exactement comme le runtime.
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
  // pas de bridge dans ces tests sauf si le cas en fournit un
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

// Le routeur de main.js est couvert par tests/dom.test.mjs ; ici on monte
// directement l'écran, mais on garde le helper pour rester aligné.
async function loadMain(window) {
  bootCounter += 1;
  window.document.dispatchEvent(new window.Event('DOMContentLoaded'));
  const mod = await import(`../app/js/main.js?chatui=${bootCounter}`);
  await wait(80);
  return mod;
}

/* --------------------------------------------------- faux bridge / événements --- */

/** Réponse conforme au contrat : { start, next, total, count, events, meta }. */
function okResponse(events, { start = 0, next = start + events.length, total, meta = {} } = {}) {
  return {
    start,
    next,
    total: total == null ? Math.max(start + events.length, events.length) : total,
    count: events.length,
    events,
    meta,
  };
}

const userEvent = (text, id) => ({
  kind: 'MessageEvent',
  source: 'user',
  ...(id ? { event_id: id } : {}),
  llm_message: { role: 'user', content: [{ type: 'text', text }] },
});

const assistantEvent = (text, { reasoning = '', id } = {}) => ({
  kind: 'MessageEvent',
  source: 'agent',
  ...(id ? { event_id: id } : {}),
  ...(reasoning ? { reasoning_content: reasoning } : {}),
  llm_message: { role: 'assistant', content: [{ type: 'text', text }] },
});

const actionEvent = (id) => ({
  kind: 'ActionEvent',
  source: 'agent',
  tool_name: 'terminal',
  tool_call_id: id,
  action: { kind: 'TerminalAction', command: 'ls -la' },
  tool_call: { id, name: 'terminal', arguments: '{"command":"ls -la"}' },
});

const observationEvent = (id, text, isError = false) => ({
  kind: 'ObservationEvent',
  source: 'environment',
  tool_name: 'terminal',
  tool_call_id: id,
  observation: { kind: 'TerminalObservation', content: [{ type: 'text', text }], is_error: isError },
});

const errorEvent = (text) => ({ kind: 'AgentErrorEvent', source: 'agent', error: text });

/** Faux `app` : mode PC, un client `pc` piloté par le test. */
function fakeApp(pc, extra = {}) {
  return {
    mode: 'pc',
    currentId: '',
    settings: { language: 'fr' },
    navigate: () => {},
    setSettings: () => {},
    pc,
    ...extra,
  };
}

function mount(document, node) {
  const host = document.getElementById('screen');
  host.replaceChildren(node); // #screen ne contient que l'écran courant
  return host;
}

/* ------------------------------------------------------------------ (a) --- */

test('(a) le fil rend les 5 types d’items du desktop', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const chat = await import('../app/js/ui/screens/chat.js');
  t.after(() => chat.destroy());

  const events = [
    userEvent('Liste les fichiers du projet', 'ev-1'),
    assistantEvent('Je regarde.', { reasoning: 'l’utilisateur veut un inventaire', id: 'ev-2' }),
    actionEvent('call_1'),
    observationEvent('call_1', 'total 4\n-rw-r--r-- README.md'),
    errorEvent('sandbox unreachable'),
  ];
  const pc = {
    events: async () => okResponse(events, { meta: { execution_status: 'running', llm_model: 'deepseek-chat' } }),
    key: async () => ({ ok: true }),
    sendMessage: async () => ({ ok: true }),
  };

  const node = chat.render(fakeApp(pc), new URLSearchParams('id=conv-1'));
  mount(document, node);
  await wait(40);

  const user = document.querySelector('#screen .bubble--user');
  assert.ok(user && user.textContent.includes('Liste les fichiers'), 'bulle utilisateur');

  const agent = document.querySelector('#screen .msg--agent .md');
  assert.ok(agent, 'message assistant');
  assert.ok(/Je regarde/.test(agent.textContent), 'texte assistant rendu');

  const tool = document.querySelector('#screen .tool');
  assert.ok(tool, 'carte outil fusionnée');
  assert.ok(/terminal · ls -la/.test(tool.querySelector('.tool__name').textContent), 'libellé outil');
  assert.ok(/total 4/.test(tool.querySelector('.tool__out').textContent), 'sortie de l’observation');
  assert.ok(tool.querySelector('.dot--ok'), 'pastille verte une fois terminé');

  const reasoning = document.querySelector('#screen .reasoning');
  assert.ok(reasoning, 'bloc raisonnement');
  assert.ok(/inventaire/.test(reasoning.textContent), 'texte du raisonnement présent');

  const err = document.querySelector('#screen .errcard');
  assert.ok(err && /sandbox unreachable/.test(err.textContent), 'carte d’erreur agent');

  assert.ok(/En cours/.test(document.querySelector('#screen .statusline').textContent), 'statusline en cours');
  assert.ok(document.querySelector('#screen .composer textarea'), 'composer présent');
});

/* ------------------------------------------------------------------ (b) --- */

test('(b) deux polls qui se chevauchent ne dupliquent pas un message', async (t) => {
  const { document, restore } = await bootDom();
  t.after(restore);
  const chat = await import('../app/js/ui/screens/chat.js');
  t.after(() => chat.destroy());

  const pending = [];
  let calls = 0;
  const pc = {
    events: (id, opts = {}) => {
      calls += 1;
      return new Promise((resolve) => pending.push({ id, opts, resolve }));
    },
    key: async () => ({ ok: true }),
    sendMessage: async () => ({ ok: true }),
  };

  const node = chat.render(fakeApp(pc), new URLSearchParams('id=conv-1'));
  mount(document, node);
  await wait(0);
  assert.equal(calls, 1, 'le montage déclenche un seul chargement complet');

  pending[0].resolve(okResponse([userEvent('hello once', 'ev-1')], { start: 0, next: 1, total: 1 }));
  await wait(10);
  assert.equal(document.querySelectorAll('#screen .bubble--user').length, 1);

  // deux ticks de poll simultanés (bridge lent > 2 s) : le verrou n'en laisse
  // partir qu'un seul, donc pas de message en double
  const p1 = chat.__poll();
  const p2 = chat.__poll();
  await wait(0);
  assert.equal(calls, 2, 'un seul poll supplémentaire est parti (verrou state.polling)');

  pending[1].resolve(okResponse([userEvent('hello twice', 'ev-2')], { start: 1, next: 2, total: 2 }));
  await Promise.all([p1, p2]);
  await wait(10);
  assert.equal(document.querySelectorAll('#screen .bubble--user').length, 2, 'aucune bulle en double');

  // le curseur du poll suivant vient de data.next (autoritatif)
  chat.__poll();
  await wait(0);
  assert.equal(calls, 3);
  assert.equal(pending[2].opts.since, 2, 'since = data.next du poll précédent');
});

/* ------------------------------------------------------------------ (c) --- */

test('(c) une réponse tardive de A ne s’affiche pas dans B', async (t) => {
  const { document, restore } = await bootDom();
  t.after(restore);
  const chat = await import('../app/js/ui/screens/chat.js');
  t.after(() => chat.destroy());

  const pending = [];
  const pc = {
    events: (id, opts = {}) => new Promise((resolve) => pending.push({ id, opts, resolve })),
    key: async () => ({ ok: true }),
    sendMessage: async () => ({ ok: true }),
  };
  const app = fakeApp(pc);

  // conversation A : le bridge est lent
  mount(document, chat.render(app, new URLSearchParams('id=conv-A')));
  await wait(0);
  assert.equal(pending.length, 1);
  chat.destroy(); // l'utilisateur ouvre B immédiatement

  // conversation B
  mount(document, chat.render(app, new URLSearchParams('id=conv-B')));
  await wait(0);
  assert.equal(pending.length, 2);
  assert.equal(pending[0].id, 'conv-A');
  assert.equal(pending[1].id, 'conv-B');

  pending[1].resolve(okResponse([userEvent('message de B', 'ev-b')], { start: 0, next: 1, total: 1 }));
  await wait(10);
  assert.ok(/message de B/.test(document.getElementById('screen').textContent), 'B est rendu');

  // A répond maintenant : sa génération est périmée, la réponse est jetée
  pending[0].resolve(okResponse([userEvent('message de A', 'ev-a')], { start: 0, next: 1, total: 1 }));
  await wait(10);

  const screen = document.getElementById('screen');
  assert.ok(!/message de A/.test(screen.textContent), 'la réponse tardive de A est jetée');
  assert.equal(chat.__state().events.length, 1, 'state.events ne contient que ceux de B');
  assert.equal(chat.__state().id, 'conv-B');
});

/* ------------------------------------------------------------------ (d) --- */

test('(d) paint() réutilise les nœuds : rendu incrémental', async (t) => {
  const { document, restore } = await bootDom();
  t.after(restore);
  const chat = await import('../app/js/ui/screens/chat.js');
  t.after(() => chat.destroy());

  const initial = [userEvent('salut', 'ev-1'), actionEvent('call_1')];
  const pc = {
    events: async () => okResponse(initial, { meta: { execution_status: 'running' } }),
    key: async () => ({ ok: true }),
    sendMessage: async () => ({ ok: true }),
  };

  mount(document, chat.render(fakeApp(pc), new URLSearchParams('id=conv-1')));
  await wait(20);

  const userNode = document.querySelector('#screen .msg--user');
  const toolNode = document.querySelector('#screen .tool');
  assert.ok(userNode && toolNode, 'fil initial rendu');

  // carte outil dépliée par l'utilisateur (état à conserver)
  toolNode.querySelector('.tool__head').click();
  assert.equal(toolNode.querySelector('.tool__body').classList.contains('hidden'), false, 'carte dépliée');

  // un repaint à contenu identique ne doit rien recréer
  chat.__paint();
  assert.equal(document.querySelector('#screen .msg--user'), userNode, 'le nœud utilisateur est réutilisé');
  assert.equal(document.querySelector('#screen .tool'), toolNode, 'la carte outil est réutilisée');

  // l'observation arrive : seule la carte outil est réécrite
  const st = chat.__state();
  st.events = st.events.concat([observationEvent('call_1', 'total 4')]);
  chat.__paint();

  assert.equal(document.querySelector('#screen .msg--user'), userNode, 'les autres nœuds gardent leur identité');
  const freshTool = document.querySelector('#screen .tool');
  assert.notEqual(freshTool, toolNode, 'la carte outil est réécrite car son contenu a changé');
  assert.match(freshTool.querySelector('.tool__out').textContent, /total 4/);
  assert.equal(
    freshTool.querySelector('.tool__body').classList.contains('hidden'),
    false,
    'l’état déplié survit au repaint',
  );
  assert.ok(freshTool.querySelector('.dot--ok'), 'pastille verte après l’observation');
});

/* ------------------------------------------------------------------ (e) --- */

test('(e) le bouton Stop est visible pendant un run et remplace Envoyer', async (t) => {
  const { document, restore } = await bootDom();
  t.after(restore);
  const chat = await import('../app/js/ui/screens/chat.js');
  t.after(() => chat.destroy());

  let status = 'running';
  const pressed = [];
  const pc = {
    events: async (id, opts = {}) =>
      opts && opts.tail
        ? okResponse([userEvent('go', 'ev-1')], { start: 0, next: 1, total: 1, meta: { execution_status: status } })
        : okResponse([], { start: 1, next: 1, total: 1, meta: { execution_status: status } }),
    key: async (k) => {
      pressed.push(k);
      return { ok: true };
    },
    sendMessage: async () => ({ ok: true }),
  };

  mount(document, chat.render(fakeApp(pc), new URLSearchParams('id=conv-1')));
  await wait(20);

  const stop = document.querySelector('#screen .sendbtn--stop');
  const send = document.querySelector('#screen .sendbtn:not(.sendbtn--stop)');
  assert.ok(stop, 'le bouton Stop existe');
  assert.equal(stop.classList.contains('hidden'), false, 'Stop visible quand execution_status = running');
  assert.equal(send.classList.contains('hidden'), true, 'Envoyer est masqué pendant le run');

  // Stop envoie bien Escape au desktop
  stop.click();
  await wait(20);
  assert.deepEqual(pressed, ['Escape']);

  // une fois l'agent terminé, Stop disparaît et Envoyer revient
  status = 'finished';
  await chat.__poll();
  await wait(10);
  assert.equal(
    document.querySelector('#screen .sendbtn--stop').classList.contains('hidden'),
    true,
    'Stop masqué une fois le run terminé',
  );
  assert.equal(
    document.querySelector('#screen .sendbtn:not(.sendbtn--stop)').classList.contains('hidden'),
    false,
    'Envoyer réaffiché',
  );
  assert.ok(/Terminé/.test(document.querySelector('#screen .statusline').textContent));
});

/* ------------------------------------------------------------------ (f) --- */

test('(f) le DOM est plafonné sur 800 événements (VIRTUAL_WINDOW_SIZE=60) et le repaint reste incrémental', async (t) => {
  const { document, restore } = await bootDom();
  t.after(restore);
  const chat = await import('../app/js/ui/screens/chat.js');
  t.after(() => chat.destroy());

  const events = [];
  for (let i = 0; i < 800; i += 1) events.push(userEvent(`message ${i}`, `ev-${i}`));
  const pc = {
    events: async () => okResponse(events, { start: 0, next: 800, total: 800, meta: { execution_status: 'finished' } }),
    key: async () => ({ ok: true }),
    sendMessage: async () => ({ ok: true }),
  };

  mount(document, chat.render(fakeApp(pc), new URLSearchParams('id=conv-1')));
  await wait(30);

  const bubbles = [...document.querySelectorAll('#screen .bubble--user')];
  assert.equal(bubbles.length, 60, 'seuls les 60 derniers items (VIRTUAL_WINDOW_SIZE) sont dans le DOM');
  assert.ok(/message 799/.test(bubbles[bubbles.length - 1].textContent), 'le dernier message est rendu');
  assert.ok(/message 740/.test(bubbles[0].textContent), 'la fenêtre démarre à l’item 740');

  // un événement de plus : le plus ancien sort, les autres nœuds sont réutilisés
  const keeper = bubbles[bubbles.length - 1];
  const st = chat.__state();
  st.events = st.events.concat([userEvent('message 800', 'ev-800')]);
  chat.__paint();
  const after = [...document.querySelectorAll('#screen .bubble--user')];
  assert.equal(after.length, 60, 'la fenêtre reste plafonnée à VIRTUAL_WINDOW_SIZE');
  assert.ok(after.includes(keeper), 'les nœuds existants ne sont pas recréés');
  assert.ok(/message 800/.test(after[after.length - 1].textContent), 'le nouveau message est ajouté');
  assert.ok(!/message 740/.test(document.querySelector('#screen .thread').textContent), 'l’item 740 est libéré');
});

/* ------------------------------------------------------------------ (g) --- */

test('(g) le shell démarre toujours (parité avec dom.test.mjs)', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const mod = await loadMain(window);
  assert.equal(mod.app.mode, 'github', 'sans bridge l’app retombe en mode GitHub');
  assert.ok(document.getElementById('screen'), '#screen existe');
});

/* ------------------------------------------------------------------ (h) --- */

test('(h) erreur fatale de chargement : affiche errorNode sans ReferenceError (UI-CODE-03)', async (t) => {
  const { document, restore } = await bootDom();
  t.after(restore);
  const chat = await import('../app/js/ui/screens/chat.js');
  t.after(() => chat.destroy());

  const pc = {
    events: async () => {
      throw new Error('bridge 503 indisponible');
    },
    key: async () => ({ ok: true }),
    sendMessage: async () => ({ ok: true }),
  };

  mount(document, chat.render(fakeApp(pc), new URLSearchParams('id=conv-err')));
  await wait(40);

  const st = chat.__state();
  assert.match(st.fatalError, /bridge 503/);
  const errNode = st.nodes.errorNode;
  assert.equal(errNode.classList.contains('hidden'), false, 'la carte d’erreur fatale est visible');
  assert.match(st.nodes.errorText.textContent, /bridge 503/, 'le texte d’erreur est rempli sans ReferenceError');
});

/* ------------------------------------------------------------------ (i) --- */

test('(i) contrôleur unifié des 4 menus, restauration send(), copie assistant et inputs +', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const chat = await import('../app/js/ui/screens/chat.js');
  t.after(() => chat.destroy());

  let failSend = true;
  const pc = {
    events: async () =>
      okResponse([assistantEvent('Réponse assistant testable', { id: 'ev-a1' })], {
        meta: { execution_status: 'finished' },
      }),
    key: async () => ({ ok: true }),
    sendMessage: async () => {
      if (failSend) throw new Error('network down');
      return { ok: true };
    },
  };

  const node = chat.render(fakeApp(pc), new URLSearchParams('id=conv-ui'));
  mount(document, node);
  await wait(40);

  // Bouton Copier présent sur chaque message Assistant
  const copyAssistant = node.querySelector('[data-action="copy-assistant"]');
  assert.ok(copyAssistant, 'bouton Copier présent sur les messages Assistant');

  // 4 menus unifiés : un seul ouvert à la fois, aria-expanded synchronisé
  const projBtn = node.querySelector('[data-testid="project-selector-btn"]');
  const projMenu = node.querySelector('[data-testid="project-selector-menu"]');
  const plusBtn = node.querySelector('[data-testid="chat-plus-btn"]');
  const plusMenu = node.querySelector('[data-testid="chat-plus-menu"]');
  const modelBtn = node.querySelector('[data-testid="chat-model-btn"]');
  const modelMenu = node.querySelector('[data-testid="chat-model-menu"]');

  assert.equal(projBtn.getAttribute('aria-haspopup'), 'menu');
  assert.equal(projBtn.getAttribute('aria-expanded'), 'false');

  projBtn.click();
  assert.equal(projMenu.hidden, false);
  assert.equal(projBtn.getAttribute('aria-expanded'), 'true');

  // Ouvrir plusMenu referme automatiquement projectMenu
  plusBtn.click();
  assert.equal(plusMenu.hidden, false);
  assert.equal(projMenu.hidden, true, 'un seul menu ouvert à la fois');
  assert.equal(projBtn.getAttribute('aria-expanded'), 'false');
  assert.equal(plusBtn.getAttribute('aria-expanded'), 'true');

  // Clic extérieur (pointerdown) referme le menu
  document.body.dispatchEvent(new window.Event('pointerdown', { bubbles: true }));
  assert.equal(plusMenu.hidden, true, 'clic extérieur referme le menu');
  assert.equal(plusBtn.getAttribute('aria-expanded'), 'false');

  // Escape referme le menu et onBack() referme le menu
  modelBtn.click();
  assert.equal(modelMenu.hidden, false);
  assert.equal(chat.onBack(), true, 'onBack() ferme le menu ouvert');
  assert.equal(modelMenu.hidden, true);
  assert.equal(chat.onBack(), false, 'onBack() renvoie false si aucun menu ouvert');

  modelBtn.click();
  document.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  assert.equal(modelMenu.hidden, true, 'Escape ferme le menu actif');

  // Menu + : ne pré-remplit pas de texte avant sélection, et input image accepte image/*
  const input = node.querySelector('.composer__input');
  const sendBtn = node.querySelector('.sendbtn:not(.sendbtn--stop)');
  assert.equal(sendBtn.disabled, true, 'sendBtn désactivé tant que le champ est vide');

  plusBtn.click();
  const imgInput = node.querySelector('[data-testid="chat-image-input"]');
  assert.ok(imgInput && imgInput.getAttribute('accept') === 'image/*', 'input image avec accept=image/*');
  plusMenu.querySelector('[data-plus-kind="file"]').click();
  assert.equal(input.value, '', 'cliquer Joindre un fichier ne pollue pas input.value avant sélection');

  // send() : restaure le texte si échec non mis en file hors-ligne
  input.value = 'Mon prompt important';
  input.dispatchEvent(new window.Event('input', { bubbles: true }));
  assert.equal(sendBtn.disabled, false, 'sendBtn réactivé dès qu’un texte est saisi');
  sendBtn.click();
  await wait(40);
  assert.equal(input.value, 'Mon prompt important', 'texte restauré après échec non hors-ligne');
  assert.equal(sendBtn.disabled, false);

  // Bouton Nouveau chat : appelle reset() (arrête le timer, incrémente state.gen)
  const genBefore = chat.__state().gen;
  node.querySelector('[data-testid="chat-new-btn"]').click();
  assert.ok(chat.__state().gen > genBefore, 'newChatBtn incrémente state.gen via reset()');
  assert.equal(chat.__state().timer, null, 'newChatBtn coupe le timer de poll');
  assert.equal(chat.__state().id, '');
});
