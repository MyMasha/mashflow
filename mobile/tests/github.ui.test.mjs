/* Tests DOM (jsdom) de l'écran GitHub — les 5 régressions prouvées par l'audit.
 *
 * Run: node --test tests/github.ui.test.mjs
 *
 * Le helper jsdom (bootDom / GLOBAL_KEYS / wait) est copié de tests/dom.test.mjs :
 * même index.html, mêmes globals, même restauration. On n'importe PAS main.js :
 * l'écran reçoit un faux `app` (app.gh factice) pour rester testable en isolation.
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { promises as fs } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { JSDOM } from 'jsdom';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const APP = path.resolve(HERE, '..', 'app');
const SCREEN = path.join(APP, 'js', 'ui', 'screens', 'github.js');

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

/* --------------------------------------------------------------- fixtures --- */

let caseId = 0;

/** Importe une instance NEUVE de l'écran (état module `ui` isolé par test). */
async function loadScreen() {
  caseId += 1;
  return import(`../app/js/ui/screens/github.js?case=${caseId}`);
}

const ISO = '2026-01-01T10:00:00Z';

function runFixture(over = {}) {
  return {
    id: 101,
    name: 'mashflow-agent',
    title: 'mashflow-agent',
    event: 'repository_dispatch',
    status: 'in_progress',
    conclusion: '',
    branch: 'dev',
    sha: 'abcdef1',
    createdAt: ISO,
    updatedAt: ISO,
    url: 'https://github.com/o/r/actions/runs/101',
    ...over,
  };
}

function issueFixture(number) {
  return { number, title: `issue ${number}`, state: 'open', createdAt: ISO, user: 'me' };
}

function makeApp(over = {}) {
  const calls = {
    navigate: [],
    setSettings: [],
    dispatch: [],
    createIssue: [],
    putFile: [],
    agentRuns: [],
    issues: 0,
  };
  const settings = {
    githubToken: 'tok',
    githubRepo: 'owner/repo',
    githubBranch: 'dev',
    agentWorkflow: 'mashflow-agent.yml',
    agentEventType: 'mashflow-task',
    model: 'deepseek-chat',
    agentMode: 'normal',
    language: 'fr',
  };

  const gh = {
    repos: async () => [],
    tree: async () => [{ path: 'README.md', type: 'file', size: 12, sha: 'sha-tree' }],
    contents: async () => ({ path: 'README.md', type: 'file', size: 12, sha: 'sha-tree', content: 'bonjour', encoding: 'base64' }),
    putFile: async (_repo, payload) => {
      calls.putFile.push(payload);
      return { commit: { sha: 'c0ffee' } };
    },
    issues: async () => {
      calls.issues += 1;
      return (app._issues || []).map((i) => ({ ...i }));
    },
    createIssue: async (_repo, payload) => {
      calls.createIssue.push(payload);
      return { number: 999 };
    },
    agentRuns: async (_repo, opts) => {
      calls.agentRuns.push(opts);
      return { runs: app._runs || [], workflowMissing: Boolean(app._workflowMissing) };
    },
    dispatchTask: async (_repo, payload) => {
      calls.dispatch.push(payload);
      return null;
    },
    workflowJobs: async () => [],
    agentReport: async () => '',
    cancelRun: async () => null,
  };

  const app = {
    settings,
    navigate: (hash) => calls.navigate.push(hash),
    setSettings: (patch, opts) => calls.setSettings.push([patch, opts]),
    gh,
    ...over,
  };
  return { app, calls };
}

async function mount(document, mod, app, query) {
  const root = mod.render(app, new URLSearchParams(query));
  document.getElementById('screen').appendChild(root);
  await wait(60);
  return root;
}

function findButton(root, re) {
  return [...root.querySelectorAll('button')].find((b) => re.test(b.textContent || ''));
}

function errWith(message, status) {
  const err = new Error(message);
  err.status = status;
  return err;
}

/* ------------------------------------------------------- (a) issues × n ----- */

test('(a) créer deux issues ne duplique ni les cartes ni le bouton', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const mod = await loadScreen();
  const { app, calls } = makeApp();
  app._issues = [issueFixture(1), issueFixture(2)];

  const root = await mount(document, mod, app, 'tab=issues');
  const rows = () => root.querySelectorAll('.listrow').length;
  const newButtons = () => root.querySelectorAll('[data-action="new-issue"]').length;

  assert.equal(rows(), 2, 'la liste initiale rend les 2 issues');
  assert.equal(newButtons(), 1);

  const sheet = document.getElementById('sheet');
  for (let i = 0; i < 2; i += 1) {
    root.querySelector('[data-action="new-issue"]').click();
    assert.equal(sheet.dataset.open, 'true', 'la feuille de création est ouverte');
    sheet.querySelector('input.input').value = `nouvelle ${i}`;
    sheet.querySelector('[data-action="create-issue"]').dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
    await wait(60);
  }

  assert.equal(calls.createIssue.length, 2, 'les 2 issues ont bien été créées côté API');
  assert.equal(rows(), 2, 'aucune carte dupliquée après 2 créations (2 → 2, plus 2 → 3 → 4)');
  assert.equal(newButtons(), 1, 'un seul bouton « nouvelle issue » dans le host');
  assert.equal(document.querySelectorAll('#screen [data-action="new-issue"]').length, 1, 'le host n’est pas empilé deux fois');
  assert.equal(calls.issues, 3, 'la liste est relue après chaque création (1 + 2)');
});

/* ------------------------------------------------ (b) dispatch → routeur ---- */

test('(b) lancer une tâche passe par app.navigate(#/github?tab=runs) sans timer', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const mod = await loadScreen();
  const { app, calls } = makeApp();

  const root = await mount(document, mod, app, 'tab=tasks');
  const prompt = root.querySelector('textarea.textarea');
  prompt.value = 'corrige le bug du panier';
  root.querySelector('[data-action="run-task"]').dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
  await wait(60);

  assert.equal(calls.dispatch.length, 1, 'la tâche est envoyée une seule fois');
  assert.equal(calls.dispatch[0].prompt, 'corrige le bug du panier');
  assert.deepEqual(calls.navigate, ['#/github?tab=runs'], 'URL + segmented + contenu restent cohérents via le routeur');
  assert.equal(prompt.value, '', 'le prompt est vidé');

  // aucun repaint différé : le module ne programme plus de timer lui-même
  // (on retire commentaires et littéraux pour ne tester que le code exécuté)
  const code = (await fs.readFile(SCREEN, 'utf8'))
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/\/\/[^\n]*/g, '')
    .replace(/(['"`])(?:\\.|(?!\1)[^\\])*\1/g, "''");
  assert.ok(!/setTimeout\s*\(/.test(code), 'github.js ne doit contenir aucun setTimeout (repaint différé supprimé)');
  assert.ok(!/ui\.tab\s*=\s*'runs'/.test(code), 'l’onglet ne doit plus être forcé à la main (c’est le routeur qui décide)');
});

/* --------------------------- (c) échec contents() : feuille vivante -------- */

test('(c) un échec de contents() réactive l’éditeur et propose « Réessayer »', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const mod = await loadScreen();
  const { app, calls } = makeApp();
  app.gh.contents = async () => {
    throw errWith('réseau indisponible', 500);
  };

  const root = await mount(document, mod, app, 'tab=files');
  root.querySelector('.tree__row').dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
  await wait(60);

  const sheet = document.getElementById('sheet');
  const editor = sheet.querySelector('.code-editor');
  assert.ok(editor, 'l’éditeur est monté dans la feuille');
  assert.equal(editor.disabled, false, 'l’éditeur est réactivé (plus de feuille morte)');
  assert.ok(/réseau indisponible/.test(sheet.textContent), 'l’erreur est affichée');
  const retry = findButton(sheet, /Réessayer|Retry/);
  assert.ok(retry, 'un bouton « Réessayer » est proposé');

  // sauvegarde refusée tant que rien n’a été chargé (pas d’écrasement à l’aveugle)
  findButton(sheet, /committer|commit/i).dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
  await wait(20);
  assert.equal(calls.putFile.length, 0, 'aucun commit n’est tenté sur un contenu non chargé');

  // « Réessayer » recharge pour de vrai
  app.gh.contents = async () => ({ path: 'README.md', sha: 'sha-new', content: 'contenu distant' });
  retry.dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
  await wait(60);
  assert.equal(editor.disabled, false);
  assert.equal(editor.value, 'contenu distant', 'le contenu distant est chargé au second essai');
  assert.equal(findButton(sheet, /Réessayer|Retry/), undefined, 'l’erreur disparaît une fois le chargement réussi');
});

/* --------------------------- (e) 413 : message affiché, save impossible --- */

test('(e) un contents() en 413 affiche le message et bloque définitivement le save', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const mod = await loadScreen();
  const { app, calls } = makeApp();
  app.gh.contents = async () => {
    throw errWith('fichier trop gros pour l’édition mobile (2048 o) — README.md', 413);
  };

  const root = await mount(document, mod, app, 'tab=files');
  root.querySelector('.tree__row').dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
  await wait(60);

  const sheet = document.getElementById('sheet');
  const editor = sheet.querySelector('.code-editor');
  const saveBtn = findButton(sheet, /committer|commit/i);

  assert.ok(/fichier trop gros/.test(sheet.textContent), 'le message 413 de l’API est affiché tel quel');
  assert.equal(saveBtn.disabled, true, 'le bouton d’enregistrement est désactivé');
  assert.equal(editor.disabled, true, 'un fichier non lisible n’est pas éditable');
  assert.equal(findButton(sheet, /Réessayer|Retry/), undefined, 'aucun « Réessayer » : l’erreur 413 est définitive');

  // même en forçant l’événement, rien ne part vers l’API
  editor.value = 'tentative';
  saveBtn.dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
  await wait(30);
  assert.equal(calls.putFile.length, 0, 'jamais de commit sur un fichier trop gros');
});

/* ------------------------------------------- (d) branche configurée ------- */

test('(d) loadRuns transmet la branche configurée (filtre réellement appliqué)', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const mod = await loadScreen();
  const { app, calls } = makeApp({ settings: { ...makeApp().app.settings, githubBranch: 'release/2.0' } });
  app._runs = [runFixture({ status: 'completed', conclusion: 'success' })];

  const root = await mount(document, mod, app, 'tab=runs');

  assert.equal(calls.agentRuns.length, 1);
  assert.equal(calls.agentRuns[0].branch, 'release/2.0', 'le filtre affiché est bien celui envoyé à l’API');
  assert.equal(calls.agentRuns[0].workflow, 'mashflow-agent.yml');
  assert.equal(root.querySelectorAll('.runrow').length, 1, 'les exécutions sont listées');

  // le bouton « Rafraîchir » relance la requête avec le même filtre
  root.querySelector('[data-action="refresh-runs"]').dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
  await wait(60);
  assert.equal(calls.agentRuns.length, 2, 'le bouton rafraîchir refait l’appel');
  assert.equal(calls.agentRuns[1].branch, 'release/2.0');
});

/* ------------------------------------- (f) auto-refresh arrêté partout ---- */

test('(f) l’auto-refresh est arrêté au changement d’onglet et dans destroy()', async (t) => {
  const { window, document, restore } = await bootDom();
  const realSetInterval = globalThis.setInterval;
  const realClearInterval = globalThis.clearInterval;
  const live = new Set();
  globalThis.setInterval = (fn, ms) => {
    const id = { fn, ms };
    live.add(id);
    return id;
  };
  globalThis.clearInterval = (id) => {
    live.delete(id);
  };
  t.after(() => {
    globalThis.setInterval = realSetInterval;
    globalThis.clearInterval = realClearInterval;
    restore();
  });

  const mod = await loadScreen();
  const { app } = makeApp();
  app._runs = [runFixture()]; // exécution en cours => polling actif

  const root = await mount(document, mod, app, 'tab=runs');
  assert.equal(live.size, 1, 'une exécution en cours arme la boucle de 8 s');

  // changement d’onglet : le timer ne doit pas survivre sur un nœud détaché
  [...root.querySelectorAll('.segmented button')].find((b) => b.dataset.tab === 'issues')
    .dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
  await wait(60);
  assert.equal(live.size, 0, 'stopTimers() est appelé en tête de paint()');

  // destroy() (sortie d’écran) arrête aussi la boucle
  const root2 = await mount(document, mod, app, 'tab=runs');
  assert.ok(root2.querySelector('.segmented'));
  assert.equal(live.size, 1, 'la boucle est réarmée en revenant sur l’onglet');
  mod.destroy();
  assert.equal(live.size, 0, 'destroy() nettoie le timer');
});

/* ------------------------------ (g) verrou anti-double-commit + i18n ----- */

test('(g) un double clic sur Enregistrer ne produit qu’un seul commit', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const mod = await loadScreen();
  const { app, calls } = makeApp();
  let release;
  const pending = new Promise((r) => {
    release = r;
  });
  app.gh.putFile = async (_repo, payload) => {
    calls.putFile.push(payload);
    return pending;
  };

  const root = await mount(document, mod, app, 'tab=files');
  root.querySelector('.tree__row').dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
  await wait(60);

  const sheet = document.getElementById('sheet');
  const saveBtn = findButton(sheet, /committer|commit/i);
  assert.equal(saveBtn.disabled, false, 'le fichier chargé est éditable');

  saveBtn.dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
  saveBtn.dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
  await wait(20);
  assert.equal(calls.putFile.length, 1, 'le second clic est ignoré (verrou state.saving)');
  assert.equal(calls.putFile[0].sha, 'sha-tree', 'le SHA lu est bien transmis');

  release({ commit: { sha: 'c0ffee' } });
  await wait(40);
});

/* ------------------------------ (h) onglet repos sans dépôt configuré ----- */

test('(h) l’onglet repos fonctionne sans dépôt configuré et l’état vide propose « Choisir un dépôt »', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const mod = await loadScreen();
  const { app } = makeApp({
    settings: { ...makeApp().app.settings, githubRepo: '' },
  });
  app.gh.repos = async () => [
    { full: 'MyMasha/mashflow', defaultBranch: 'main', private: false, language: 'JavaScript', updatedAt: ISO, description: 'App' },
  ];

  const root = await mount(document, mod, app, 'tab=tasks');
  const pickBtn = root.querySelector('[data-action="pick-repo"]');
  assert.ok(pickBtn, 'bouton direct « Choisir un dépôt » dans l’état vide');

  pickBtn.dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
  await wait(60);
  assert.ok(/MyMasha\/mashflow/.test(root.textContent), 'l’onglet repos liste les dépôts même sans githubRepo configuré');
});

/* ---------------- (i) navigation #/chat?id=, confirmations et verrous ----- */

test('(i) solve-issue navigue vers #/chat?id= avec content, merge/cancel demandent confirmation et Stop est masqué si terminé', async (t) => {
  const { window, document, restore } = await bootDom();
  t.after(restore);
  const mod = await loadScreen();
  const { app, calls } = makeApp();
  let mergeCalls = 0;
  let cancelCalls = 0;
  let rerunCalls = 0;
  app._issues = [issueFixture(7)];
  app._runs = [
    runFixture({ id: 501, status: 'completed', conclusion: 'success' }),
    runFixture({ id: 502, status: 'in_progress', conclusion: '' }),
  ];
  app.gh.pulls = async () => [{ number: 12, title: 'Fix UI', head: 'fix', base: 'main', user: 'alice' }];
  app.gh.mergePullRequest = async () => {
    mergeCalls += 1;
    return { merged: true };
  };
  app.gh.cancelRun = async () => {
    cancelCalls += 1;
    return null;
  };
  app.gh.rerunWorkflow = async () => {
    rerunCalls += 1;
    await wait(40);
    return null;
  };

  // 1) solve-issue utilise #/chat?id= et content
  const rootIssues = await mount(document, mod, app, 'tab=issues');
  rootIssues.querySelector('[data-action="solve-issue"]').click();
  await wait(20);
  assert.ok(calls.navigate.at(-1)?.startsWith('#/chat?id='), 'navigation vers #/chat?id= (et plus #/c/)');
  const { loadRecent } = await import('../app/js/lib/state.js');
  const recent = loadRecent();
  assert.ok(recent[0]?.messages?.[0]?.content, 'le message utilise la clé content');
  const saved = JSON.parse(window.localStorage.getItem('mashflow.mobile.recent.v1') || '[]');
  assert.ok(saved[0]?.preview, 'localStorage conserve un aperçu léger');

  // 2) merge PR demande confirmation via sheet (Annuler ne fusionne pas, Confirmer fusionne)
  document.getElementById('screen').replaceChildren();
  const rootPulls = await mount(document, mod, app, 'tab=pulls');
  rootPulls.querySelector('[data-action="merge-pr"]').click();
  const sheet = document.getElementById('sheet');
  assert.equal(sheet.dataset.open, 'true', 'sheet de confirmation ouverte avant merge');
  assert.equal(mergeCalls, 0, 'aucun merge avant confirmation');
  sheet.querySelector('[data-action="confirm-cancel"]').click();
  assert.equal(mergeCalls, 0, 'Annuler ne déclenche pas de merge');

  rootPulls.querySelector('[data-action="merge-pr"]').click();
  sheet.querySelector('[data-action="confirm-ok"]').click();
  await wait(40);
  assert.equal(mergeCalls, 1, 'Confirmer exécute mergePullRequest une fois');

  // 3) Run terminé : Stop masqué ; run actif : Stop présent avec confirmation + rerun verrouillé
  document.getElementById('screen').replaceChildren();
  const rootRuns = await mount(document, mod, app, 'tab=runs');
  rootRuns.querySelector('[data-run="501"]').click();
  assert.equal(sheet.querySelector('[data-action="cancel-run"]'), null, 'Stop masqué quand st.done === true');

  const rerunBtn = sheet.querySelector('[data-action="rerun-workflow"]');
  rerunBtn.click();
  rerunBtn.click();
  await wait(60);
  assert.equal(rerunCalls, 1, 'verrou anti-spam sur rerun-workflow');

  document.getElementById('sheet-close').click();
  rootRuns.querySelector('[data-run="502"]').click();
  const cancelBtn = sheet.querySelector('[data-action="cancel-run"]');
  assert.ok(cancelBtn, 'Stop visible pour un run en cours');
  cancelBtn.click();
  assert.equal(cancelCalls, 0, 'cancelRun attend la confirmation');
  sheet.querySelector('[data-action="confirm-ok"]').click();
  await wait(40);
  assert.equal(cancelCalls, 1, 'cancelRun exécuté après confirmation');

  mod.destroy();
});
