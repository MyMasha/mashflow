/* Tests des trois fonctions demandées sur le téléphone :
 *   (1) la clé API survit aux mises à jour de l'APK,
 *   (2) une clé API IA peut être saisie et utilisée depuis le téléphone,
 *   (3) l'auto-updater ne compare QUE le nom du fichier `version-X.Y.Z` du dépôt.
 *
 * Aucun réseau réel : `fetch` est simulé, le pont natif est un objet en mémoire.
 * Run: node --test tests/features.test.mjs
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { promises as fs } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

let JSDOM = null;
try {
  ({ JSDOM } = await import('jsdom'));
} catch {
  JSDOM = null;
}

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '..');
const REPO_ROOT = path.resolve(ROOT, '..');

/* ------------------------------------------------------------- utilitaires --- */

const json = (body, status = 200) => ({
  ok: status >= 200 && status < 300,
  status,
  json: async () => body,
  text: async () => JSON.stringify(body),
});

/** Entrée de listing `contents` telle que la renvoie GitHub (`url` = API). */
const fileEntry = (name) => ({
  name,
  type: 'file',
  url: `https://api.github.com/repos/MyMasha/mashflow/contents/${name}`,
  download_url: `https://raw.githubusercontent.com/MyMasha/mashflow/main/${name}`,
});

/**
 * Faux GitHub : `tree` = { 'main:': ['app.js'], 'mobile:': ['version-1.0.2'] }.
 * Toute route inconnue répond 404 comme le vrai API.
 */
function fakeGitHub(tree, { token = 'ghp_test' } = {}) {
  const calls = [];
  const impl = async (url, init = {}) => {
    calls.push({ url, headers: init.headers || {} });
    const auth = (init.headers && init.headers.Authorization) || '';
    if (token && auth !== `Bearer ${token}`) return json({ message: 'Not Found' }, 404);
    const { pathname, searchParams } = new URL(url);
    const ref = searchParams.get('ref') || 'main';
    const rest = pathname.replace(/^\/repos\/[^/]+\/[^/]+\/?/, '');
    if (rest === '' || rest === 'contents' || rest === 'contents/') {
      const names = tree[`${ref}:`] || [];
      if (!names.length) return json({ message: 'Not Found' }, 404);
      return json(names.map(fileEntry));
    }
    const key = `${ref}:${rest.replace(/^contents\//, '')}`;
    const names = tree[key] || [];
    if (!names.length) return json({ message: 'Not Found' }, 404);
    return json(names.map(fileEntry));
  };
  return { impl, calls };
}

const hasHeader = (calls, name, value) =>
  calls.some((c) => Object.entries(c.headers || {}).some(([k, v]) => k.toLowerCase() === name.toLowerCase() && v === value));

/* ================================================================ 1. updater === */

/** Version de test strictement superieure a celle du code (patch + 1). */
const nextVersion = (v) => {
  const [a, b, c] = String(v).split('.').map(Number);
  return `${a}.${b}.${c + 1}`;
};

test('updater : la version vient du NOM du fichier, la plus haute gagne', async () => {
  const { versionFromNames, parseVersion, compareVersions } = await import('../app/js/lib/updater.js');

  assert.equal(versionFromNames(['version-1.0.1']), '1.0.1');
  assert.equal(
    versionFromNames(['README.md', 'version-1.0.9', 'version-1.0.10', 'version-1.0.2']),
    '1.0.10',
    'comparaison numérique, pas alphabétique',
  );
  assert.equal(versionFromNames(['version-1.0.1', 'version-2.0.0'], 'version-'), '2.0.0');
  assert.equal(versionFromNames(['v1.0.3']), '', 'seul le préfixe configuré compte');
  assert.equal(versionFromNames(['version-1.0.1'] , 'release-'), '');
  assert.equal(versionFromNames([], 'version-'), '');
  assert.equal(versionFromNames(['version-nope', 'version-1.0'], 'version-'), '', 'pas de X.Y.Z ⇒ ignoré');

  assert.deepEqual(parseVersion('v1.2.3'), [1, 2, 3, 0]);
  assert.equal(parseVersion('1.2'), null);
  assert.equal(parseVersion(''), null);

  assert.equal(compareVersions('1.0.10', '1.0.9'), 1);
  assert.equal(compareVersions('1.0.1', '1.0.1'), 0);
  assert.equal(compareVersions('1.0.0', '1.0.1'), -1);
  assert.equal(compareVersions('1.0', '1.0.0'), 0, 'sha manquant = 0');
});

test('updater : une version plus haute sur la branche configurée déclenche la mise à jour', async () => {
  const updater = await import('../app/js/lib/updater.js');
  const future = nextVersion(updater.FALLBACK_VERSION);
  const gh = fakeGitHub({
    'mobile:': [`version-${future}`, 'README.md'],
    'mobile:mobile/release': [`MashFlow-Mobile-${future}.apk`, 'MashFlow-Mobile-0.9.9.apk'],
  });

  const settings = {
    updateRepo: 'MyMasha/mashflow',
    updateBranch: 'mobile',
    updatePrefix: 'version-',
    githubToken: 'ghp_test',
  };
  const res = await updater.checkForUpdate(settings, { fetchImpl: gh.impl });

  assert.equal(res.ok, true, res.error);
  assert.equal(res.local, updater.FALLBACK_VERSION);
  assert.equal(res.remote, future);
  assert.equal(res.file, `version-${future}`);
  assert.equal(res.updateAvailable, true);
  assert.equal(res.branch, 'mobile');
  assert.ok(hasHeader(gh.calls, 'Authorization', 'Bearer ghp_test'), 'le jeton part en en-tête, jamais dans l’URL');
  assert.ok(!gh.calls.some((c) => c.url.includes('ghp_test')), 'aucun jeton dans une URL');
  assert.ok(res.apk && res.apk.url.endsWith(`MashFlow-Mobile-${future}.apk`), `APK résolu: ${res.apk && res.apk.url}`);
});

test('updater : même version ⇒ rien à faire, et pas de téléchargement', async () => {
  const updater = await import('../app/js/lib/updater.js');
  const gh = fakeGitHub({
    'mobile:': [`version-${updater.FALLBACK_VERSION}`],
    'mobile:mobile/release': [`MashFlow-Mobile-${updater.FALLBACK_VERSION}.apk`],
  });
  const res = await updater.checkForUpdate(
    { updateRepo: 'MyMasha/mashflow', updateBranch: 'mobile', githubToken: 'ghp_test' },
    { fetchImpl: gh.impl },
  );
  assert.equal(res.ok, true, res.error);
  assert.equal(res.updateAvailable, false);
  assert.equal(res.apk, null);
  assert.ok(!gh.calls.some((c) => c.url.includes('/releases')), 'aucun appel releases inutile');
});

test('updater : repli de branche — fichier publié sur `mobile` alors que le réglage dit `main`', async () => {
  const updater = await import('../app/js/lib/updater.js');
  // Version strictement future : un litteral casserait le test a chaque bump.
  const future = nextVersion(updater.FALLBACK_VERSION);
  // `main` ne contient aucun fichier de version : seule `mobile` publie.
  const gh = fakeGitHub({
    'main:': ['README.md', 'app.js'],
    'mobile:': [`version-${future}`],
    'mobile:mobile/release': [`MashFlow-Mobile-${future}.apk`],
  });
  const res = await updater.checkForUpdate(
    { updateRepo: 'MyMasha/mashflow', updateBranch: 'main', githubToken: 'ghp_test' },
    { fetchImpl: gh.impl },
  );
  assert.equal(res.ok, true, res.error);
  assert.equal(res.remote, future, 'la publication de la branche `mobile` est trouvée');
  assert.equal(res.branch, 'mobile', 'la branche réellement utilisée est rapportée');
  assert.equal(res.updateAvailable, true);
});

test('updater : sans jeton, on dit « jeton requis » au lieu de « à jour »', async () => {
  const updater = await import('../app/js/lib/updater.js');
  const gh = fakeGitHub({ 'main:': ['version-9.9.9'] }, { token: 'ghp_test' });
  const res = await updater.checkForUpdate(
    { updateRepo: 'MyMasha/mashflow', updateBranch: 'main', githubToken: '' },
    { fetchImpl: gh.impl },
  );
  assert.equal(res.ok, false);
  assert.equal(res.hint, 'token');
  assert.match(res.error, /jeton|token|privé|404/i);
  assert.equal(gh.calls.length, 1, 'un jeton absent n’entraîne pas 6 appels');
});

test('updater : dépôt invalide et contrôle automatique 24 h', async () => {
  const updater = await import('../app/js/lib/updater.js');
  const bad = await updater.checkForUpdate({ updateRepo: 'pas-un-repo' });
  assert.equal(bad.ok, false);
  assert.equal(bad.hint, 'repo');

  const now = Date.now();
  assert.equal(updater.shouldAutoCheck({ autoCheckUpdates: true, lastUpdateCheck: 0 }, now), true);
  assert.equal(updater.shouldAutoCheck({ autoCheckUpdates: false, lastUpdateCheck: 0 }, now), false);
  assert.equal(updater.shouldAutoCheck({ autoCheckUpdates: true, lastUpdateCheck: now - 1000 }, now), false);
  assert.equal(updater.shouldAutoCheck({ autoCheckUpdates: true, lastUpdateCheck: now - 25 * 3600 * 1000 }, now), true);
});

test('updater : la version de repli, le manifeste et l’APK livré sont cohérents', async () => {
  const updater = await import('../app/js/lib/updater.js');
  const manifest = await fs.readFile(path.join(ROOT, 'android', 'AndroidManifest.xml'), 'utf8');
  const versionName = /android:versionName="([^"]+)"/.exec(manifest);
  const versionCode = /android:versionCode="(\d+)"/.exec(manifest);
  assert.ok(versionName, 'android:versionName présent');
  assert.equal(versionName[1], updater.FALLBACK_VERSION, 'FALLBACK_VERSION == versionName du manifeste');
  assert.ok(versionCode, 'android:versionCode présent');

  // Le fichier de version publié doit exister, à la racine du dépôt (une seule copie).
  const marker = await fs.readFile(path.join(REPO_ROOT, `version-${updater.FALLBACK_VERSION}`), 'utf8');
  assert.match(marker, new RegExp(`MashFlow Mobile ${updater.FALLBACK_VERSION.replace(/\./g, '\\.')}`));
  await assert.rejects(
    fs.access(path.join(ROOT, `version-${updater.FALLBACK_VERSION}`)),
    'pas de doublon dans mobile/ : le nom pilote la version, un doublon la rend ambiguë',
  );

  // L'APK correspondant doit être livré dans release/.
  const apk = path.join(ROOT, 'release', `MashFlow-Mobile-${updater.FALLBACK_VERSION}.apk`);
  const stat = await fs.stat(apk);
  assert.ok(stat.size > 100000, `APK ${updater.FALLBACK_VERSION} présent (${stat.size} o)`);
});

test('updater : le dépôt interrogé est celui d’où l’on publie (origine git)', async () => {
  const updater = await import('../app/js/lib/updater.js');
  const state = await import('../app/js/lib/state.js');

  assert.match(updater.DEFAULT_REPO, /^[\w.-]+\/[\w.-]+$/, 'DEFAULT_REPO au format owner/name');
  assert.equal(
    state.defaultSettings().updateRepo,
    updater.DEFAULT_REPO,
    'le défaut des réglages suit DEFAULT_REPO (sinon l’app interroge un autre dépôt que celui publié)',
  );

  // Cause racine d'un « pas d'auto-update » silencieux : un dépôt par défaut qui
  // n'est pas celui du remote git. On lit .git/config et on compare.
  let config = '';
  try {
    config = await fs.readFile(path.join(REPO_ROOT, '.git', 'config'), 'utf8');
  } catch {
    config = '';
  }
  const url = /url\s*=\s*(\S+)/.exec(config);
  if (url) {
    const m = /github\.com[:/]+([\w.-]+)\/([\w.-]+?)(?:\.git)?$/i.exec(url[1].trim());
    assert.ok(m, `remote git lisible (${url[1]})`);
    const origin = `${m[1]}/${m[2]}`;
    assert.equal(
      updater.DEFAULT_REPO.toLowerCase(),
      origin.toLowerCase(),
      `DEFAULT_REPO doit être le dépôt du remote (${origin})`,
    );
  }
});

/* ===================================================================== 2. IA === */

test('IA : chaque fournisseur construit sa requête, la clé ne fuit jamais dans l’URL', async () => {
  const { buildRequest } = await import('../app/js/lib/ai.js');
  const messages = [{ role: 'user', content: 'salut' }];

  const gem = buildRequest({ aiProvider: 'gemini', aiApiKey: 'AIzaSECRET' }, { system: 'sys', messages });
  assert.match(gem.url, /generativelanguage\.googleapis\.com\/v1beta\/models\/gemini-2\.0-flash:generateContent$/);
  assert.equal(gem.headers['x-goog-api-key'], 'AIzaSECRET');
  assert.ok(!gem.url.includes('AIzaSECRET'), 'la clé n’est pas en query string');
  assert.equal(gem.body.contents[0].parts[0].text, 'salut');
  assert.equal(gem.body.systemInstruction.parts[0].text, 'sys');

  const oai = buildRequest({ aiProvider: 'openai', aiApiKey: 'sk-SECRET' }, { messages });
  assert.equal(oai.url, 'https://api.openai.com/v1/chat/completions');
  assert.equal(oai.headers.Authorization, 'Bearer sk-SECRET');
  assert.equal(oai.body.model, 'gpt-4o-mini');
  assert.equal(oai.body.messages.at(-1).content, 'salut');

  const ant = buildRequest({ aiProvider: 'anthropic', aiApiKey: 'sk-ant' }, { messages });
  assert.equal(ant.url, 'https://api.anthropic.com/v1/messages');
  assert.equal(ant.headers['x-api-key'], 'sk-ant');
  assert.ok(ant.headers['anthropic-version']);
  assert.ok(ant.body.max_tokens > 0);

  const cus = buildRequest(
    { aiProvider: 'custom', aiApiKey: 'k', aiBaseUrl: 'https://exemple.test/v1/', aiModel: 'mon-modele' },
    { messages },
  );
  assert.equal(cus.url, 'https://exemple.test/v1/chat/completions', 'slash final retiré');
  assert.equal(cus.body.model, 'mon-modele');

  assert.throws(() => buildRequest({ aiProvider: 'custom', aiApiKey: 'k' }, { messages }), /endpoint/);
});

test('IA : chat() exige une clé, renvoie le texte, et n’expose pas la clé en cas d’erreur', async () => {
  const ai = await import('../app/js/lib/ai.js');

  await assert.rejects(
    ai.chat({ aiProvider: 'gemini', aiApiKey: '' }, {}),
    (err) => err instanceof ai.AIError && err.hint === 'key',
  );

  const ok = await ai.chat(
    { aiProvider: 'gemini', aiApiKey: 'AIzaSECRET' },
    { fetchImpl: async () => json({ candidates: [{ content: { parts: [{ text: ' bonjour ' }] } }] }) },
  );
  assert.equal(ok, 'bonjour', 'texte nettoyé');

  await assert.rejects(
    ai.chat(
      { aiProvider: 'openai', aiApiKey: 'sk-SECRET' },
      { fetchImpl: async () => json({ error: { message: 'Invalid API key sk-SECRET' } }, 401) },
    ),
    (err) => {
      assert.equal(err.hint, 'key');
      assert.equal(err.status, 401);
      assert.ok(!err.message.includes('sk-SECRET'), 'la clé est retirée du message');
      return true;
    },
  );

  await assert.rejects(
    ai.chat(
      { aiProvider: 'gemini', aiApiKey: 'k' },
      { fetchImpl: async () => json({ candidates: [] }) },
    ),
    (err) => err.hint === 'model',
  );
  await assert.rejects(
    ai.chat(
      { aiProvider: 'gemini', aiApiKey: 'k' },
      { fetchImpl: async () => { throw new TypeError('offline'); } },
    ),
    (err) => err.hint === 'network',
  );
});

test('IA : extractText() lit les trois formats, testKey() renvoie un verdict', async () => {
  const ai = await import('../app/js/lib/ai.js');
  assert.equal(ai.extractText('gemini', { candidates: [{ content: { parts: [{ text: 'a' }, { text: 'b' }] } }] }), 'ab');
  assert.equal(ai.extractText('anthropic', { content: [{ text: 'x' }, { text: 'y' }] }), 'xy');
  assert.equal(ai.extractText('openai', { choices: [{ message: { content: 'z' } }] }), 'z');
  assert.equal(ai.extractText('openai', { choices: [{ message: { content: [{ text: 'w' }] } }] }), 'w');
  assert.equal(ai.extractText('gemini', null), '');

  const good = await ai.testKey(
    { aiProvider: 'openai', aiApiKey: 'sk-1' },
    { fetchImpl: async () => json({ choices: [{ message: { content: 'ok' } }] }) },
  );
  assert.equal(good.ok, true);
  assert.equal(good.provider, 'openai');

  const bad = await ai.testKey(
    { aiProvider: 'openai', aiApiKey: '' },
    { fetchImpl: async () => json({}, 200) },
  );
  assert.equal(bad.ok, false);
  assert.equal(bad.hint, 'key');

  // sans réseau, le ✨ retombe sur un gabarit local (jamais d'erreur bloquante)
  const local = ai.localEnhance('corrige le bug');
  assert.match(local, /corrige le bug/);
});

/* ================================================= 3. persistance de la clé === */

/** Faux `MashFlowNative` : le miroir vit en mémoire, comme les SharedPreferences. */
function fakeBridge(store = { json: null }) {
  return {
    store,
    info: () => JSON.stringify({ native: true, versionName: '1.0.1', versionCode: 10001 }),
    readSettings: () => store.json || '',
    writeSettings: (payload) => {
      const parsed = JSON.parse(payload);
      store.json = JSON.stringify({ savedAt: parsed.savedAt, settings: parsed.settings });
      return true;
    },
    clearSettings: () => {
      store.json = null;
      return true;
    },
  };
}

function createMiniDom() {
  class MiniNode {
    constructor(tag = '') {
      this.tagName = String(tag).toUpperCase();
      this.children = [];
      this.parentNode = null;
      this.attributes = {};
      this.dataset = {};
      this.style = {};
      this.listeners = new Map();
      this._text = '';
      this.value = '';
      this.type = 'text';
      this.placeholder = '';
      this.disabled = false;
      this.hidden = false;
      this.selected = false;
      this.className = '';
      this.id = '';
      const self = this;
      this.classList = {
        toggle(cls, force) {
          const set = new Set(self.className.split(/\s+/).filter(Boolean));
          const add = force === undefined ? !set.has(cls) : Boolean(force);
          if (add) set.add(cls);
          else set.delete(cls);
          self.className = [...set].join(' ');
        },
        add(cls) { this.toggle(cls, true); },
        remove(cls) { this.toggle(cls, false); },
        contains(cls) { return self.className.split(/\s+/).includes(cls); },
      };
    }
    get isConnected() {
      let cur = this;
      while (cur) {
        if (cur.id === 'screen' || cur.tagName === 'DOCUMENT') return true;
        cur = cur.parentNode;
      }
      return false;
    }
    get textContent() {
      if (this.tagName === '#TEXT') return this._text;
      return this._text + this.children.map((c) => c.textContent).join('');
    }
    set textContent(v) {
      this.children = [];
      this._text = String(v == null ? '' : v);
    }
    set innerHTML(v) {
      this._text = String(v == null ? '' : v);
    }
    get firstChild() { return this.children[0] || null; }
    appendChild(child) {
      if (!child) return child;
      child.parentNode = this;
      this.children.push(child);
      if (this.tagName === 'SELECT' && child.tagName === 'OPTION' && (child.selected || !this.value)) {
        this.value = child.value;
      }
      return child;
    }
    append(...nodes) {
      for (const n of nodes) {
        if (typeof n === 'string') {
          const t = new MiniNode('#text');
          t._text = n;
          this.appendChild(t);
        } else if (n) {
          this.appendChild(n);
        }
      }
    }
    removeChild(child) {
      this.children = this.children.filter((c) => c !== child);
    }
    setAttribute(k, v) {
      this.attributes[k] = String(v);
      if (k === 'id') this.id = String(v);
      if (k === 'class') this.className = String(v);
      if (k === 'type') this.type = String(v);
      if (k === 'placeholder') this.placeholder = String(v);
      if (k === 'value') this.value = String(v);
      if (k === 'selected') this.selected = Boolean(v);
    }
    getAttribute(k) { return this.attributes[k] ?? null; }
    removeAttribute(k) { delete this.attributes[k]; }
    addEventListener(type, fn) {
      const list = this.listeners.get(type) || [];
      list.push(fn);
      this.listeners.set(type, list);
    }
    removeEventListener(type, fn) {
      const list = this.listeners.get(type) || [];
      this.listeners.set(type, list.filter((f) => f !== fn));
    }
    dispatchEvent(ev) {
      const list = this.listeners.get(ev.type) || [];
      for (const fn of list) fn.call(this, { ...ev, target: this, currentTarget: this });
      return true;
    }
    querySelectorAll(selector) {
      const tags = selector.split(',').map((s) => s.trim().toUpperCase());
      const out = [];
      const walk = (n) => {
        for (const c of n.children) {
          if (tags.includes(c.tagName)) out.push(c);
          walk(c);
        }
      };
      walk(this);
      return out;
    }
    querySelector(selector) { return this.querySelectorAll(selector)[0] || null; }
  }
  const screen = new MiniNode('div');
  screen.id = 'screen';
  const docRoot = new MiniNode('document');
  docRoot.appendChild(screen);
  const store = new Map();
  const localStorage = {
    getItem: (k) => (store.has(k) ? store.get(k) : null),
    setItem: (k, v) => store.set(k, String(v)),
    removeItem: (k) => store.delete(k),
    clear: () => store.clear(),
  };
  const document = {
    documentElement: new MiniNode('html'),
    createElement: (tag) => new MiniNode(tag),
    createTextNode: (txt) => { const n = new MiniNode('#text'); n._text = String(txt); return n; },
    getElementById: (id) => (id === 'screen' ? screen : null),
    querySelector: () => null,
    querySelectorAll: (sel) => docRoot.querySelectorAll(sel),
  };
  const win = {
    document,
    localStorage,
    location: { origin: 'http://127.0.0.1:47821', href: 'http://127.0.0.1:47821/' },
    navigator: { userAgent: 'node' },
    Node: MiniNode,
    HTMLElement: MiniNode,
    Event,
    CustomEvent,
    MouseEvent: Event,
    addEventListener: () => {},
    removeEventListener: () => {},
  };
  return { window: win };
}

/** Installe un DOM minimal (localStorage + pont natif) puis restaure tout. */
function boot({ bridge = null, stored = null } = {}) {
  const dom = JSDOM
    ? new JSDOM('<!doctype html><html><body><div id="screen"></div></body></html>', {
        url: 'http://127.0.0.1:47821/',
      })
    : createMiniDom();
  const saved = {};
  const keys = ['window', 'document', 'navigator', 'localStorage', 'HTMLElement', 'Node', 'Event', 'MouseEvent', 'CustomEvent'];
  for (const key of keys) {
    saved[key] = { had: key in globalThis, value: globalThis[key] };
    if (dom.window[key] !== undefined) {
      Object.defineProperty(globalThis, key, { value: dom.window[key], configurable: true, writable: true, enumerable: true });
    }
  }
  Object.defineProperty(globalThis, 'window', { value: dom.window, configurable: true, writable: true, enumerable: true });
  Object.defineProperty(globalThis, 'document', { value: dom.window.document, configurable: true, writable: true, enumerable: true });
  if (bridge) dom.window.MashFlowNative = bridge;
  if (stored !== null) dom.window.localStorage.setItem('mashflow.mobile.settings.v1', JSON.stringify(stored));

  return {
    window: dom.window,
    document: dom.window.document,
    restore() {
      for (const [key, prev] of Object.entries(saved)) {
        if (!prev.had) delete globalThis[key];
        else Object.defineProperty(globalThis, key, { value: prev.value, configurable: true, writable: true, enumerable: true });
      }
    },
  };
}

test('clé API : elle survit à une mise à jour d’APK (WebView vidé, miroir natif intact)', async () => {
  const { window, restore } = boot({ bridge: fakeBridge() });
  try {
    const state = await import(`../app/js/lib/state.js?mirror=${Math.random()}`);
    const saved = state.saveSettings({ ...state.defaultSettings(), aiApiKey: 'AIzaKEEP', githubToken: 'ghp_KEEP' });
    assert.ok(saved.savedAt > 0);

    // Simule la mise à jour : le WebView repart d'un localStorage vide.
    window.localStorage.clear();
    const after = state.loadSettings();
    assert.equal(after.aiApiKey, 'AIzaKEEP', 'la clé IA est récupérée depuis le miroir natif');
    assert.equal(after.githubToken, 'ghp_KEEP');
    assert.ok(window.localStorage.getItem('mashflow.mobile.settings.v1'), 'le localStorage est réparé');

    // ... et le miroir natif est lui aussi réparé si c'est le localStorage qui gagne.
    assert.ok(window.MashFlowNative.store.json.includes('AIzaKEEP'));
  } finally {
    restore();
  }
});

test('clé API : écrite dans les deux magasins, sans réécriture inutile au démarrage', async () => {
  const { window, restore } = boot({ bridge: fakeBridge() });
  try {
    const state = await import(`../app/js/lib/state.js?fresh=${Math.random()}`);
    state.saveSettings({ ...state.defaultSettings(), aiApiKey: 'k-1' });

    // 2e démarrage : les deux copies sont identiques ⇒ aucune écriture.
    let writes = 0;
    const setItem = window.localStorage.setItem.bind(window.localStorage);
    window.localStorage.setItem = (...args) => {
      writes += 1;
      return setItem(...args);
    };
    const native = window.MashFlowNative;
    let nativeWrites = 0;
    const persist = native.writeSettings;
    native.writeSettings = (payload) => {
      nativeWrites += 1;
      return persist(payload);
    };

    const again = state.loadSettings();
    assert.equal(again.aiApiKey, 'k-1');
    assert.equal(writes, 0, 'aucune réécriture du localStorage quand tout est cohérent');
    assert.equal(nativeWrites, 0, 'aucune réécriture du miroir natif quand tout est cohérent');

    // La copie la plus récente gagne (ici le natif).
    window.localStorage.setItem(
      'mashflow.mobile.settings.v1',
      JSON.stringify({ ...state.defaultSettings(), aiApiKey: 'vieux', savedAt: 1 }),
    );
    native.writeSettings(JSON.stringify({ savedAt: Date.now(), settings: { ...state.defaultSettings(), aiApiKey: 'recent' } }));
    assert.equal(state.loadSettings().aiApiKey, 'recent');

    // La clé peut être effacée.
    assert.equal(state.aiKey({ aiApiKey: '  k  ' }), 'k', 'clé nettoyée des espaces');
    native.clearSettings();
    window.localStorage.clear();
    assert.equal(state.loadSettings().aiApiKey, '', 'effacement réel');
  } finally {
    restore();
  }
});

/* ============================================ 4. les deux champs dans l'UI === */

test('réglages : la clé IA se saisit sur le téléphone et se persiste', async () => {
  const { window, document, restore } = boot();
  try {
    const settingsScreen = await import('../app/js/ui/screens/settings.js');
    const calls = [];
    const app = {
      mode: 'github',
      settings: { ...(await import('../app/js/lib/state.js')).defaultSettings() },
      navigate: () => {},
      connect: async () => false,
      setSettings(patch, opts = {}) {
        calls.push({ patch, opts });
        Object.assign(app.settings, patch);
      },
    };

    const root = settingsScreen.render(app);
    document.getElementById('screen').append(root);

    const keyField = [...root.querySelectorAll('input')].find((i) => i.type === 'password' && /AIza|sk-/.test(i.placeholder || ''));
    assert.ok(keyField, 'un champ masqué dédié à la clé API existe');

    keyField.value = ' AIza-NOUVELLE\n';
    keyField.dispatchEvent(new window.Event('change', { bubbles: true }));
    const last = calls.at(-1);
    assert.equal(last.patch.aiApiKey, 'AIza-NOUVELLE', 'la clé est nettoyée des espaces/retours');
    assert.equal(last.opts.silent, true, 'saisir la clé ne reconstruit pas l’écran');
    assert.equal(keyField.isConnected, true);

    // Le fournisseur et le modèle sont réglables (select + champ texte).
    const provider = [...root.querySelectorAll('select')].find((s) => s.value === 'gemini');
    assert.ok(provider, 'sélecteur de fournisseur IA présent');
    provider.value = 'openai';
    provider.dispatchEvent(new window.Event('change', { bubbles: true }));
    assert.equal(calls.at(-1).patch.aiProvider, 'openai');

    // Section mise à jour : la version installée est affichée, pas une valeur inventée.
    assert.match(root.textContent, /1\.0\.1|version/i, 'section mise à jour visible');
  } finally {
    restore();
  }
});
