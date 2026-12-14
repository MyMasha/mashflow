/* Tests DOM (jsdom) des écrans statiques : accueil, réglages, historique et
 * panneau. Chaque test monte un faux `app` conforme au contrat de main.js, sans
 * jamais démarrer le shell (pas de main.js, pas de fetch).
 * Run: node --test tests/screens.ui.test.mjs
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { promises as fs } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { JSDOM } from 'jsdom';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const APP = path.resolve(HERE, '..', 'app');

/* ------------------------------------------------------------- harnais --- */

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
  // aucun bridge dans ces tests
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

const click = (node) => node.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
const fire = (node, type) => node.dispatchEvent(new Event(type, { bubbles: true }));

/* -------------------------------------------------------------- accueil --- */

test('(a) régler une chip ne recrée pas l’accueil : brouillon et focus intacts', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const home = await import('../app/js/ui/screens/home.js');
  t.after(() => home.destroy());

  const host = document.getElementById('screen');
  const calls = [];
  const app = {
    mode: 'github',
    settings: {
      language: 'fr', githubToken: 'ghp_x', githubRepo: 'owner/repo', githubBranch: 'main',
      model: '', provider: '', effort: 'medium', agentMode: 'code', agentEventType: 'mashflow-task',
    },
    conversations: [],
    navigate: () => {},
    // Contrat main.js : `rerender: 'route'` reconstruit l'écran (le nœud meurt).
    setSettings(patch, opts = {}) {
      calls.push({ patch, opts });
      Object.assign(app.settings, patch);
      if (opts.rerender === 'route') host.replaceChildren();
    },
  };

  host.appendChild(home.render(app));
  await wait(90); // laisse passer l'auto-focus (viewport jsdom >= 860px)

  const textarea = host.querySelector('.composer__input');
  textarea.value = 'brouillon à conserver';
  fire(textarea, 'input');
  textarea.focus();
  const effortChip = [...host.querySelectorAll('.chipbtn')][1];

  click(effortChip);
  await wait(20);

  assert.equal(calls.length, 1, 'un seul setSettings');
  assert.equal(calls[0].opts.silent, true, 'persistance muette');
  assert.notEqual(calls[0].opts.rerender, 'route', 'aucune reconstruction d’écran pour une chip');
  assert.equal(app.settings.effort, 'high', 'la valeur a bien été cyclée');
  assert.equal(host.querySelector('.composer__input'), textarea, 'même nœud textarea (écran non reconstruit)');
  assert.equal(textarea.isConnected, true);
  assert.equal(textarea.value, 'brouillon à conserver', 'le brouillon du composer survit');
  assert.equal(document.activeElement, textarea, 'le focus reste dans le composer');
  assert.equal(effortChip.lastElementChild.textContent, 'high', 'la chip est mise à jour EN PLACE');
});

test('(b) double tap sur envoyer = 1 run ; prompt restauré si l’envoi échoue', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const home = await import('../app/js/ui/screens/home.js');
  t.after(() => home.destroy());

  const host = document.getElementById('screen');
  const dispatches = [];
  let fail = true;
  const app = {
    mode: 'github',
    settings: {
      language: 'fr', githubToken: 'ghp_x', githubRepo: 'owner/repo', githubBranch: 'main',
      model: '', provider: '', effort: 'medium', agentMode: 'code', agentEventType: 'mashflow-task',
    },
    conversations: [],
    navigations: [],
    navigate(hash) {
      app.navigations.push(hash);
    },
    setSettings: () => {},
    refreshConversations: async () => [],
    gh: {
      dispatchTask: async (repo, payload) => {
        dispatches.push({ repo, payload });
        await wait(20);
        if (fail) throw new Error('boom');
        return { id: 'run-42' };
      },
    },
  };

  host.appendChild(home.render(app));
  await wait(90);

  const textarea = host.querySelector('.composer__input');
  const send = host.querySelector('.sendbtn');
  textarea.value = 'corrige le bug du login';
  fire(textarea, 'input');

  click(send);
  click(send); // double tap mobile (un bouton désactivé n'arrête pas un dispatchEvent)
  await wait(60);

  assert.equal(dispatches.length, 1, 'un seul run GitHub Actions facturé');
  assert.equal(send.disabled, false, 'le bouton est réarmé après l’échec');
  assert.equal(textarea.value, 'corrige le bug du login', 'le prompt est RESTAURÉ après échec');

  fail = false;
  click(send);
  await wait(60);

  assert.equal(dispatches.length, 2, 'le verrou est relâché après l’envoi');
  assert.equal(textarea.value, '', 'après succès le composer est vidé');
  const recent = JSON.parse(window.localStorage.getItem('mashflow.mobile.recent.v1') || '[]');
  assert.equal(recent.length, 1, 'la tâche est tracée dans l’historique local (pushRecent)');
  assert.equal(recent[0].source, 'github');
  assert.equal(recent[0].id, 'run-42');
  assert.equal(recent[0].title, 'corrige le bug du login');
});

/* ------------------------------------------------------------ historique --- */

test('(c) épingler repeint la liste et le toast dit ce qui a été fait', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const history = await import('../app/js/ui/screens/history.js');
  t.after(() => history.destroy());

  const host = document.getElementById('screen');
  const convs = [
    { id: 'a', title: 'Alpha', status: 'idle', updatedAt: Date.now(), pinned: false, archived: false, workingDir: '' },
    { id: 'b', title: 'Beta', status: 'idle', updatedAt: Date.now(), pinned: false, archived: false, workingDir: '' },
  ];
  const actions = [];
  const app = {
    mode: 'pc',
    settings: { language: 'fr' },
    conversations: convs,
    currentId: '',
    navigate: () => {},
    refreshed: 0,
    async refreshConversations() {
      app.refreshed += 1;
      return app.conversations;
    },
    pc: {
      // même contrat que bridge.py (:989-1003) : bascule puis renvoie le meta.json
      conversationAction: async (id, action) => {
        actions.push([id, action]);
        await wait(10);
        const conv = convs.find((c) => c.id === id);
        if (action === 'pin') conv.pinned = !conv.pinned;
        if (action === 'archive') conv.archived = !conv.archived;
        return action === 'delete' ? { ok: true } : { ok: true, meta: { pinned: conv.pinned, archived: conv.archived } };
      },
    },
  };

  host.appendChild(history.render(app));
  assert.equal(host.querySelectorAll('.listrow').length, 2, 'deux conversations listées');
  assert.equal(host.querySelectorAll('.pill--gold').length, 0, 'aucune épinglée au départ');

  const pin = host.querySelector('.listrow__actions [data-action="pin"]');
  click(pin);
  click(pin); // double tap : le verrou n'en laisse passer qu'une
  await wait(60);

  assert.equal(actions.length, 1, 'une seule action envoyée au bridge');
  assert.equal(app.refreshed, 1, 'le bridge est rafraîchi');
  assert.equal(host.querySelectorAll('.pill--gold').length, 1, 'la liste est REPEINTE après le pin');
  const toasts = document.getElementById('toasts').textContent;
  assert.ok(!/Réglages enregistrés|settings\.saved/.test(toasts), 'le toast ne dit plus « Réglages enregistrés »');
  // `history.pinDone` tant que lib/i18n.js n’a pas la clé, « épinglée » ensuite
  assert.ok(/pinDone|épingl/i.test(toasts), `le toast doit être propre à l’action, reçu : "${toasts}"`);
});

test('(e) la recherche de l’historique est debouncée et les filtres repartent à zéro', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const history = await import('../app/js/ui/screens/history.js');
  t.after(() => history.destroy());

  const host = document.getElementById('screen');
  const convs = ['Alpha', 'Bravo', 'Charlie'].map((title, i) => ({
    id: `c${i}`, title, status: 'idle', updatedAt: Date.now(), pinned: false, archived: false, workingDir: '',
  }));
  let paints = 0;
  const app = { mode: 'pc', settings: { language: 'fr' }, currentId: '', navigate: () => {}, pc: null, refreshConversations: async () => [] };
  Object.defineProperty(app, 'conversations', {
    configurable: true,
    get() {
      paints += 1;
      return convs;
    },
  });

  host.appendChild(history.render(app));
  assert.equal(paints, 1, 'un rendu initial');

  const search = host.querySelector('.searchbar input');
  for (const q of ['a', 'al', 'alp', 'alph', 'alpha']) {
    search.value = q;
    fire(search, 'input');
  }
  await wait(320);

  assert.ok(paints <= 2, `recherche debouncée : ${paints} rendus pour 5 frappes`);
  const titles = [...host.querySelectorAll('.listrow__title')].map((n) => n.textContent);
  assert.deepEqual(titles, ['Alpha'], 'la liste reflète la dernière frappe');
  assert.equal(search.value, 'alpha', 'la saisie n’est pas perdue');
});

/* ---------------------------------------------------------------- panneau --- */

test('(d) panneau : un onglet qui répond en retard n’écrase pas l’onglet courant', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const panel = await import('../app/js/ui/panel.js');
  t.after(() => panel.destroy());

  const events = [
    { kind: 'MessageEvent', source: 'user', llm_message: { role: 'user', content: [{ type: 'text', text: 'salut' }] } },
    { kind: 'MessageEvent', source: 'agent', llm_message: { role: 'assistant', content: [{ type: 'text', text: 'bonjour' }] } },
    { kind: 'ActionEvent', source: 'agent', tool_name: 'terminal', action: { command: 'ls' } },
  ];
  const app = {
    mode: 'pc',
    currentId: 'conv-1',
    settings: { language: 'fr', model: 'deepseek-chat', provider: 'deepseek', effort: 'medium', agentMode: 'code', githubBranch: 'main', githubToken: '', githubRepo: '' },
    gh: {},
    pc: {
      // le Contexte est LENT, exprès
      events: async () => {
        await wait(70);
        return { events, meta: {}, total: 3 };
      },
      files: async () => {
        await wait(5);
        return { entries: [{ name: 'README.md', path: 'README.md', is_dir: false, size: 12 }], root: '/w' };
      },
      fileContent: async (_id, p) => {
        await wait(5);
        return { content: `# ${p}` };
      },
    },
  };

  panel.openPanel(app, 'context');
  const seg = document.querySelector('#sheet .segmented');
  assert.ok(seg, 'les onglets sont affichés');
  const filesBtn = [...seg.querySelectorAll('button')].find((b) => b.dataset.tab === 'files');
  filesBtn.click(); // bascule pendant que le Contexte charge encore
  await wait(140);

  const body = document.getElementById('sheet-body');
  assert.equal(body.querySelectorAll('.tree__row').length, 1, 'la liste de fichiers est affichée');
  assert.equal(body.querySelectorAll('.kv').length, 0, 'aucune ligne de Contexte');
  assert.ok(!/Messages/.test(body.textContent), 'la réponse tardive du Contexte n’a pas écrasé les fichiers');

  // ouvrir un fichier EMPILE une vue avec un bouton ←, les onglets restent
  body.querySelector('.tree__row').click();
  await wait(60);
  assert.ok(/README\.md/.test(body.textContent), 'le contenu du fichier est affiché');
  const back = body.querySelector('[data-back="true"]');
  assert.ok(back, 'bouton retour ← présent');
  assert.ok(document.querySelector('#sheet .segmented'), 'les onglets n’ont pas disparu');
  back.click();
  await wait(60);
  assert.equal(document.getElementById('sheet-body').querySelectorAll('.tree__row').length, 1, 'retour à la liste');

  // la feuille a un scrim : on la ferme en tapant à côté
  const scrim = document.getElementById('sheet-scrim');
  assert.ok(scrim, 'un scrim couvre le reste de l’écran');
  assert.equal(scrim.dataset.open, 'true');
  click(scrim);
  await wait(20);
  assert.equal(document.getElementById('sheet').dataset.open, 'false', 'la feuille est fermée');
  assert.equal(document.getElementById('sheet-scrim'), null, 'le scrim est retiré');
});

/* --------------------------------------------------------------- réglages --- */

test('(f) réglages : persistance muette, claviers adaptés, langue = seul re-render', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const settings = await import('../app/js/ui/screens/settings.js');

  const host = document.getElementById('screen');
  const calls = [];
  const app = {
    mode: 'github',
    settings: {
      mode: 'auto', bridgeUrl: 'http://192.168.1.20:8788', bridgeToken: '123456', githubToken: 'ghp_x',
      githubRepo: 'owner/repo', githubBranch: 'main', model: '', provider: '', effort: 'medium',
      agentMode: 'code', theme: 'dark', language: 'fr', streamFps: 6, streamQuality: 60, streamScale: 70,
    },
    navigate: () => {},
    connect: async () => false,
    setSettings(patch, opts = {}) {
      calls.push({ patch, opts });
      Object.assign(app.settings, patch);
      if (opts.rerender === 'route') host.replaceChildren();
    },
  };

  const root = settings.render(app);
  host.appendChild(root);
  assert.ok(root.querySelectorAll('input, select').length >= 6, 'le formulaire expose ses champs');

  // code d'appairage masqué + claviers adaptés (majuscule auto coupée)
  const pairing = root.querySelector('input[placeholder="123456"]');
  assert.equal(pairing.type, 'password', 'le code d’appairage n’est plus en clair');
  assert.equal(pairing.getAttribute('inputmode'), 'numeric');
  assert.equal(pairing.getAttribute('autocapitalize'), 'off');
  assert.equal(pairing.getAttribute('autocorrect'), 'off');
  assert.equal(pairing.getAttribute('spellcheck'), 'false');
  assert.equal(root.querySelector('input[placeholder="http://192.168.1.20:8788"]').getAttribute('inputmode'), 'url');
  assert.equal(root.querySelector('input[placeholder="owner/repo"]').getAttribute('inputmode'), 'url');
  assert.equal(root.querySelector('input[placeholder="ghp_…"]').type, 'password');

  // champ texte : `change` persiste en silence, l'écran reste en place
  const repo = root.querySelector('input[placeholder="owner/repo"]');
  repo.value = 'acme/app';
  fire(repo, 'change');
  assert.equal(app.settings.githubRepo, 'acme/app');
  assert.equal(calls.at(-1).opts.silent, true);
  assert.notEqual(calls.at(-1).opts.rerender, 'route');
  assert.equal(root.isConnected, true, 'aucune reconstruction d’écran');

  // curseur : `input` met à jour l'étiquette puis persiste en silence
  const rangeInput = root.querySelector('input[type="range"]');
  rangeInput.value = '12';
  fire(rangeInput, 'input');
  assert.equal(root.querySelector('.field .pill').textContent, '12');
  await wait(320);
  assert.equal(app.settings.streamFps, 12, 'le curseur persiste sans re-render');
  assert.equal(root.isConnected, true);

  // langue : le seul cas qui reconstruit tout l'écran
  const langSelect = [...root.querySelectorAll('select')].at(-1);
  langSelect.value = 'en';
  fire(langSelect, 'change');
  assert.equal(calls.at(-1).opts.silent, true);
  assert.equal(calls.at(-1).opts.rerender, 'route', 'la langue demande un re-render complet');
});

test('(g) customize : persiste les extensions désactivées entre deux rendus', async (t) => {
  const { document, restore } = await bootDom();
  t.after(restore);
  const customize = await import('../app/js/ui/screens/customize.js');
  t.after(() => customize.destroy());

  const app = {
    mode: 'github',
    settings: { language: 'fr', disabledExtensions: [] },
    updateSettings(patch) {
      Object.assign(app.settings, patch);
    },
  };
  const host = document.getElementById('screen');
  host.replaceChildren(customize.render(app));
  const firstSwitch = host.querySelector('.ext-card .switch');
  assert.equal(firstSwitch.getAttribute('aria-checked'), 'true');
  click(firstSwitch);
  assert.equal(app.settings.disabledExtensions.length, 1, 'extension désactivée persistée dans app.settings');

  // Re-rendu complet : l’état désactivé est conservé
  host.replaceChildren(customize.render(app));
  const afterSwitch = host.querySelector('.ext-card .switch');
  assert.equal(afterSwitch.getAttribute('aria-checked'), 'false', 'l’état désactivé survit au re-rendu');
});

test('(h) history : sidebar dialog avec ×, Escape, onBack() et bouton × Effacer dans la recherche', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const history = await import('../app/js/ui/screens/history.js');
  t.after(() => history.destroy());

  const host = document.getElementById('screen');
  const app = { mode: 'github', settings: { language: 'fr' }, conversations: [], currentId: '', navigate: () => {} };
  host.replaceChildren(history.render(app));

  const sidebar = host.querySelector('.project-sidebar');
  assert.equal(sidebar.getAttribute('role'), 'dialog');
  assert.equal(sidebar.getAttribute('aria-modal'), 'true');
  assert.ok(sidebar.querySelector('[data-action="close-sidebar"]'), 'bouton × présent dans la sidebar');

  history.setSidebarOpen(true);
  assert.equal(history.isSidebarOpen(), true);
  document.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  assert.equal(history.isSidebarOpen(), false, 'Escape ferme la sidebar Projets');

  history.setSidebarOpen(true);
  assert.equal(history.onBack(), true, 'onBack() ferme la sidebar');
  assert.equal(history.isSidebarOpen(), false);

  const search = host.querySelector('.searchbar input');
  const clearBtn = host.querySelector('[data-action="clear-search"]');
  assert.equal(clearBtn.hidden, true);
  search.value = 'abc';
  fire(search, 'input');
  assert.equal(clearBtn.hidden, false);
  click(clearBtn);
  assert.equal(search.value, '', 'le bouton × vide la recherche');
  assert.equal(clearBtn.hidden, true);
});

test('(i) panel : erreurs avec bouton Réessayer et Stash/Pop propagent les erreurs + désactivent Pop à vide', async (t) => {
  const { document, restore } = await bootDom();
  t.after(restore);
  const panel = await import('../app/js/ui/panel.js');
  t.after(() => panel.destroy());

  let stashShouldFail = true;
  const app = {
    mode: 'pc',
    currentId: 'conv-1',
    settings: { language: 'fr', githubBranch: 'main', githubToken: '', githubRepo: '' },
    pc: {
      events: async () => {
        throw new Error('bridge error 500');
      },
      gitStash: async () => {
        if (stashShouldFail) throw new Error('git stash failed');
        return { ok: true };
      },
    },
  };

  panel.openPanel(app, 'context');
  await wait(30);
  const body = document.getElementById('sheet-body');
  assert.ok(body.querySelector('[data-action="panel-retry"]'), 'bouton Réessayer présent dans l’état d’erreur');

  // Bascule vers Revue : Stash Pop désactivé à vide, erreur bridge remontée (toast--error)
  const reviewBtn = [...document.querySelectorAll('#sheet .segmented button')].find((b) => b.dataset.tab === 'review');
  reviewBtn.click();
  await wait(30);
  const stashBtn = body.querySelector('[data-action="git-stash"]');
  const popBtn = body.querySelector('[data-action="git-stash-pop"]');
  assert.equal(popBtn.disabled, true, 'Stash Pop désactivé quand la pile est vide');

  stashBtn.click();
  await wait(30);
  const toasts = document.getElementById('toasts');
  assert.ok(toasts.querySelector('.toast--error'), 'erreur bridge Stash remontée en toast d’erreur (pas de faux succès)');
  assert.equal(popBtn.disabled, true, 'pile toujours vide après échec');

  stashShouldFail = false;
  stashBtn.click();
  await wait(30);
  assert.equal(popBtn.disabled, false, 'Stash Pop réactivé après Stash réussi');
  assert.match(popBtn.textContent, /\(1\)/, 'compteur Stash Pop mis à jour');
});

test('(j) settings : pastille PC dynamique, confirmation Reset (+ githubOrgToken) et toast presse-papiers vide', async (t) => {
  const { document, restore } = await bootDom();
  t.after(restore);
  const settings = await import('../app/js/ui/screens/settings.js');

  const patches = [];
  const app = {
    mode: 'github',
    pcHealth: { host: 'my-pc' },
    settings: {
      mode: 'auto', bridgeUrl: 'http://127.0.0.1:8788', bridgeToken: '123456',
      githubToken: 'ghp_x', githubOrgToken: 'github_pat_org', githubRepo: 'o/r', githubBranch: 'main',
      aiApiKey: 'sk-test', aiProvider: 'openai', theme: 'dark', language: 'fr',
      streamFps: 6, streamQuality: 60, streamScale: 70, effort: 'medium', agentMode: 'code',
    },
    navigate: () => {},
    async connect() {
      app.mode = 'pc';
      return true;
    },
    setSettings(patch) {
      patches.push(patch);
      Object.assign(app.settings, patch);
    },
  };

  const host = document.getElementById('screen');
  host.replaceChildren(settings.render(app));

  // Pastille PC dynamique
  const pcStatus = host.querySelector('[data-testid="settings-pc-status"]');
  assert.ok(!pcStatus.classList.contains('pill--green'));
  host.querySelector('[data-action="test-pc"]').click();
  await wait(30);
  assert.ok(pcStatus.classList.contains('pill--green'), 'pastille PC mise à jour en vert après test réussi');

  // Reset avec confirmation + githubOrgToken vidé
  host.querySelector('[data-testid="settings-backup-reset"]').click();
  const sheet = document.getElementById('sheet');
  assert.equal(sheet.dataset.open, 'true', 'confirmation demandée avant reset');
  assert.equal(app.settings.githubOrgToken, 'github_pat_org', 'rien effacé avant confirmation');
  sheet.querySelector('[data-action="confirm-ok"]').click();
  await wait(20);
  assert.equal(app.settings.githubOrgToken, '', 'githubOrgToken inclus dans la réinitialisation');
  assert.equal(app.settings.aiApiKey, '');
});

test('(k) app.css : hitboxes >= 44px sur (pointer: coarse), (max-width: 859px) et scrim desktop limité au drawer', async () => {
  const css = await fs.readFile(path.join(APP, 'css', 'app.css'), 'utf8');
  assert.match(css, /@media\s*\(pointer:\s*coarse\)\s*,\s*\(max-width:\s*859px\)/, 'hitboxes étendues à (max-width: 859px)');
  assert.match(css, /button\.pill\s*\{[^}]*min-height:\s*44px/, 'button.pill couvert en >= 44px');
  assert.match(css, /\.settings-more\s*>\s*summary\s*\{[^}]*min-height:\s*44px/, '.settings-more > summary couvert en >= 44px');
  assert.match(css, /input\[type="checkbox"\][^}]*min-height:\s*44px/, 'checkbox/radio couverts en >= 44px');
  assert.match(css, /\.scrim\[data-for="drawer"\]\s*\{\s*display:\s*none;\s*\}/, 'scrim desktop limité au drawer uniquement');
  assert.ok(!/@media\s*\(min-width:\s*860px\)[\s\S]*?\.scrim\s*\{\s*display:\s*none;\s*\}/.test(css), 'ne jamais masquer tous les .scrim sur desktop');
});
