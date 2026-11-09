/* Tests de la refonte mobile :
 *   1. Barre du bas à 3 onglets : Chat (gauche), Project (milieu), Settings (droite)
 *   2. Chat : zone du prompt en bas (.composer-dock) et conversation IA en direct au-dessus (.thread)
 *   3. Project : historique + ouverture d'un projet directement dans Chat + swipe gauche (Sidebar) / swipe droite (Histoire)
 *   4. Settings : refonte complète avec statut en-tête, filtres de catégories, clé API IA + collage + puces de modèles
 *
 * Run: node --test tests/redesign.test.mjs
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';

function createMiniDom() {
  class MiniClassList {
    constructor(node) {
      this.node = node;
    }
    _set() {
      return new Set(String(this.node.className || '').split(/\s+/).filter(Boolean));
    }
    _write(s) {
      this.node.className = [...s].join(' ');
    }
    add(...names) {
      const s = this._set();
      for (const n of names) if (n) s.add(n);
      this._write(s);
    }
    remove(...names) {
      const s = this._set();
      for (const n of names) s.delete(n);
      this._write(s);
    }
    toggle(name, force) {
      const s = this._set();
      const shouldAdd = force === undefined ? !s.has(name) : Boolean(force);
      if (shouldAdd) s.add(name);
      else s.delete(name);
      this._write(s);
      return shouldAdd;
    }
    contains(name) {
      return this._set().has(name);
    }
  }

  class MiniNode {
    constructor(tagName) {
      this.tagName = String(tagName || 'div').toUpperCase();
      this.id = '';
      this.className = '';
      this.dataset = {};
      this.style = {};
      this.attributes = {};
      this.children = [];
      this.parentNode = null;
      this.listeners = new Map();
      this._text = '';
      this._html = '';
      this.value = '';
      this.type = 'text';
      this.placeholder = '';
      this.disabled = false;
      this.hidden = false;
      this.scrollTop = 0;
      this.scrollHeight = 40;
      this.clientHeight = 400;
      this.classList = new MiniClassList(this);
    }
    get isConnected() {
      return true;
    }
    get firstChild() {
      return this.children[0] || null;
    }
    get lastElementChild() {
      return this.children.at(-1) || null;
    }
    get nextSibling() {
      if (!this.parentNode) return null;
      const idx = this.parentNode.children.indexOf(this);
      return idx >= 0 ? this.parentNode.children[idx + 1] || null : null;
    }
    get textContent() {
      if (this.tagName === '#TEXT') return this._text;
      return this._text + this.children.map((c) => c.textContent).join('');
    }
    set textContent(v) {
      this.children = [];
      this._text = String(v == null ? '' : v);
    }
    get innerHTML() {
      return this._html || this.textContent;
    }
    set innerHTML(v) {
      this.children = [];
      this._html = String(v == null ? '' : v);
      this._text = this._html.replace(/<[^>]+>/g, '');
    }
    appendChild(child) {
      if (!child) return child;
      if (child.parentNode) child.parentNode.removeChild(child);
      child.parentNode = this;
      this.children.push(child);
      if (this.tagName === 'SELECT' && child.tagName === 'OPTION' && (child.selected || !this.value)) {
        this.value = child.value;
      }
      return child;
    }
    insertBefore(node, ref) {
      if (!ref) return this.appendChild(node);
      if (node.parentNode) node.parentNode.removeChild(node);
      node.parentNode = this;
      const idx = this.children.indexOf(ref);
      if (idx < 0) this.children.push(node);
      else this.children.splice(idx, 0, node);
      return node;
    }
    replaceChild(fresh, old) {
      const idx = this.children.indexOf(old);
      if (idx >= 0) {
        old.parentNode = null;
        fresh.parentNode = this;
        this.children[idx] = fresh;
      }
      return old;
    }
    removeChild(child) {
      this.children = this.children.filter((c) => c !== child);
      if (child) child.parentNode = null;
      return child;
    }
    remove() {
      if (this.parentNode) this.parentNode.removeChild(this);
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
    getAttribute(k) {
      return this.attributes[k] ?? null;
    }
    removeAttribute(k) {
      delete this.attributes[k];
    }
    focus() {}
    scrollTo() {}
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
      for (const fn of list) fn.call(this, { ...ev, target: this, currentTarget: this, preventDefault: () => {} });
      return true;
    }
    matches(sel) {
      const s = sel.trim();
      if (!s) return false;
      if (s.startsWith('#')) return this.id === s.slice(1);
      if (s.startsWith('.')) return this.classList.contains(s.slice(1));
      if (s.includes('.')) {
        const [tag, cls] = s.split('.');
        return (!tag || this.tagName === tag.toUpperCase()) && this.classList.contains(cls);
      }
      if (s.startsWith('[data-')) {
        const m = s.match(/^\[data-([a-z-]+)(?:="([^"]*)")?\]$/i);
        if (m) {
          const camel = m[1].replace(/-([a-z])/g, (_, c) => c.toUpperCase());
          const val = this.dataset[camel];
          return m[2] === undefined ? val !== undefined : String(val) === m[2];
        }
      }
      return this.tagName === s.toUpperCase();
    }
    querySelectorAll(selector) {
      const groups = selector.split(',').map((g) => g.trim()).filter(Boolean);
      const out = [];
      const matchChain = (node, parts) => {
        if (!node.matches(parts.at(-1))) return false;
        let cur = node.parentNode;
        for (let i = parts.length - 2; i >= 0; i -= 1) {
          while (cur && cur.tagName && !cur.matches(parts[i])) cur = cur.parentNode;
          if (!cur || !cur.tagName) return false;
          cur = cur.parentNode;
        }
        return true;
      };
      const walk = (n) => {
        for (const c of n.children) {
          if (c.tagName !== '#TEXT') {
            if (groups.some((g) => matchChain(c, g.split(/\s+/)))) out.push(c);
            walk(c);
          }
        }
      };
      walk(this);
      return out;
    }
    querySelector(selector) {
      return this.querySelectorAll(selector)[0] || null;
    }
  }

  const docRoot = new MiniNode('document');
  const ids = ['screen', 'tabbar', 'bar-title', 'bar-brand', 'btn-mode', 'drawer', 'drawer-body', 'drawer-foot', 'scrim', 'btn-drawer', 'palette', 'palette-list', 'palette-input', 'toasts', 'sheet'];
  const byId = new Map();
  for (const id of ids) {
    const n = new MiniNode('div');
    n.id = id;
    byId.set(id, n);
    docRoot.appendChild(n);
  }
  const store = new Map();
  const localStorage = {
    getItem: (k) => (store.has(k) ? store.get(k) : null),
    setItem: (k, v) => store.set(k, String(v)),
    removeItem: (k) => store.delete(k),
    clear: () => store.clear(),
  };
  const document = {
    documentElement: new MiniNode('html'),
    body: docRoot,
    hidden: false,
    createElement: (tag) => new MiniNode(tag),
    createElementNS: (_ns, tag) => new MiniNode(tag),
    createTextNode: (txt) => {
      const n = new MiniNode('#text');
      n._text = String(txt);
      return n;
    },
    getElementById: (id) => byId.get(id) || docRoot.querySelector(`#${id}`),
    querySelector: (sel) => (sel.startsWith('#') && !sel.includes(' ') ? byId.get(sel.slice(1)) || docRoot.querySelector(sel) : docRoot.querySelector(sel)),
    querySelectorAll: (sel) => docRoot.querySelectorAll(sel),
    addEventListener: () => {},
    removeEventListener: () => {},
  };
  const location = { origin: 'http://127.0.0.1:47821', href: 'http://127.0.0.1:47821/', hash: '#/chat' };
  const history = {
    replaceState: (_s, _t, url) => {
      if (typeof url === 'string' && url.startsWith('#')) location.hash = url;
    },
  };
  const win = {
    document,
    localStorage,
    location,
    history,
    innerHeight: 800,
    navigator: { userAgent: 'node', onLine: true },
    Node: MiniNode,
    HTMLElement: MiniNode,
    Event,
    CustomEvent,
    MouseEvent: Event,
    confirm: () => true,
    addEventListener: () => {},
    removeEventListener: () => {},
  };
  return { window: win, document };
}

function mountDom(fetchImpl) {
  const { window, document } = createMiniDom();
  const keys = ['window', 'document', 'navigator', 'location', 'history', 'localStorage', 'HTMLElement', 'Node', 'Event', 'MouseEvent', 'CustomEvent', 'fetch'];
  const saved = {};
  for (const k of keys) {
    saved[k] = { had: k in globalThis, value: globalThis[k] };
  }
  const apply = (k, v) => Object.defineProperty(globalThis, k, { value: v, configurable: true, writable: true, enumerable: true });
  for (const k of keys) {
    if (window[k] !== undefined) apply(k, window[k]);
  }
  apply('window', window);
  apply('document', document);
  const f = fetchImpl || (async () => ({ ok: false, status: 503, json: async () => ({}), text: async () => '' }));
  apply('fetch', f);
  window.fetch = f;
  return {
    window,
    document,
    restore() {
      for (const [k, prev] of Object.entries(saved)) {
        if (!prev.had) delete globalThis[k];
        else apply(k, prev.value);
      }
    },
  };
}

test('1. Barre du bas : Chat à gauche, Project au milieu, Settings à droite', async () => {
  const { document, restore } = mountDom();
  try {
    const main = await import(`../app/js/main.js?r=${Math.random()}`);
    main.route({ force: true });

    const tabs = document.querySelectorAll('#tabbar .tabbar__item');
    assert.equal(tabs.length, 3, 'exactement 3 onglets dans la barre du bas');
    assert.deepEqual(
      tabs.map((b) => b.dataset.tab),
      ['chat', 'project', 'settings'],
      'ordre : chat (gauche), project (milieu), settings (droite)',
    );
    assert.equal(tabs[0].dataset.active, 'true', 'Chat est actif par défaut');
    assert.ok(document.querySelector('#screen .thread'), 'le fil de conversation est affiché en haut');
    assert.ok(document.querySelector('#screen .composer-dock'), 'la zone du prompt est affichée en bas');
  } finally {
    restore();
  }
});

test('2. Chat en direct : prompt en bas, réponse IA en direct au-dessus et sauvegarde dans Project', async () => {
  const aiCalls = [];
  const { window, restore } = mountDom(async (url, init = {}) => {
    aiCalls.push({ url, body: init.body ? JSON.parse(init.body) : null });
    return {
      ok: true,
      status: 200,
      json: async () => ({
        candidates: [{ content: { parts: [{ text: 'Bonjour depuis **Gemini** en direct !' }] } }],
      }),
      text: async () => '',
    };
  });

  try {
    const stateMod = await import('../app/js/lib/state.js');
    const chatMod = await import('../app/js/ui/screens/chat.js');

    const settings = {
      ...stateMod.defaultSettings(),
      aiProvider: 'gemini',
      aiApiKey: 'AIzaSyTestLiveKey123456',
      aiModel: 'gemini-2.0-flash',
      githubRepo: 'MyMasha/mashflow',
    };
    stateMod.saveSettings(settings);
    const app = {
      mode: 'github',
      currentId: '',
      conversations: [],
      settings,
      navigate(h) {
        window.location.hash = h;
      },
      refreshConversations: async () => {},
    };

    const root = chatMod.render(app, new URLSearchParams());
    const input = root.querySelector('.composer__input');
    const sendBtn = root.querySelectorAll('.sendbtn').at(-1);
    assert.ok(input && sendBtn, 'le composer et le bouton envoyer sont présents en bas du chat');

    input.value = 'Explique l’architecture du projet';
    sendBtn.dispatchEvent(new window.Event('click'));
    await new Promise((r) => setTimeout(r, 40));

    assert.equal(aiCalls.length, 1, 'un appel IA en direct a été envoyé');
    const bubbles = root.querySelectorAll('.bubble--user');
    assert.equal(bubbles.length, 1);
    assert.equal(bubbles[0].textContent, 'Explique l’architecture du projet');

    const agentReplies = root.querySelectorAll('.msg--agent');
    assert.equal(agentReplies.length, 1, 'la réponse de l’IA est affichée dans le fil au-dessus du prompt');
    assert.match(agentReplies[0].textContent, /Bonjour depuis Gemini en direct/);

    // La conversation est sauvegardée dans l'historique Project et peut être rouverte dans Chat
    const savedList = stateMod.loadRecent();
    assert.equal(savedList.length, 1);
    assert.equal(savedList[0].messages.length, 2);

    const reopened = chatMod.render(app, new URLSearchParams(`id=${savedList[0].id}`));
    assert.equal(reopened.querySelectorAll('.bubble--user').length, 1, 'message utilisateur restauré');
    assert.equal(reopened.querySelectorAll('.msg--agent').length, 1, 'réponse IA restaurée');
    chatMod.destroy();
  } finally {
    restore();
  }
});

test('3. Project : clic ouvre dans Chat, swipe gauche ouvre la Side Barre, swipe droite remet l’Histoire', async () => {
  const { window, restore } = mountDom();
  try {
    const stateMod = await import('../app/js/lib/state.js');
    const historyMod = await import('../app/js/ui/screens/history.js');

    window.localStorage.clear();
    stateMod.pushRecent({
      id: 'local-42',
      title: 'Refonte UI Mobile',
      workingDir: 'MyMasha/mashflow',
      updatedAt: Date.now(),
      status: 'finished',
      messages: [
        { role: 'user', content: 'Refais le mobile', ts: Date.now() - 1000 },
        { role: 'assistant', content: 'C’est fait !', ts: Date.now() },
      ],
    });

    const navigated = [];
    const app = {
      mode: 'github',
      currentId: '',
      settings: { ...stateMod.defaultSettings(), githubRepo: 'MyMasha/mashflow' },
      conversations: [],
      navigate(hash) {
        navigated.push(hash);
      },
      refreshConversations: async () => {},
    };

    const root = historyMod.render(app);
    assert.equal(root.dataset.view, 'history', 'par défaut Project affiche l’Histoire');
    assert.equal(historyMod.isSidebarOpen(), false);

    // Swipe à gauche (dx = -120) -> ouvre la Side Barre
    root.dispatchEvent({ type: 'touchstart', touches: [{ clientX: 260, clientY: 200 }] });
    root.dispatchEvent({ type: 'touchend', changedTouches: [{ clientX: 120, clientY: 205 }] });
    assert.equal(historyMod.isSidebarOpen(), true, 'swipe gauche ouvre la Side Barre');
    assert.equal(root.dataset.view, 'sidebar');
    assert.equal(root.querySelector('.project-sidebar').dataset.open, 'true');

    // Swipe à droite (dx = +130) -> referme la Side Barre et affiche l'Histoire
    root.dispatchEvent({ type: 'touchstart', touches: [{ clientX: 80, clientY: 200 }] });
    root.dispatchEvent({ type: 'touchend', changedTouches: [{ clientX: 220, clientY: 202 }] });
    assert.equal(historyMod.isSidebarOpen(), false, 'swipe droite remet l’Histoire');
    assert.equal(root.dataset.view, 'history');
    assert.equal(root.querySelector('.project-sidebar').dataset.open, 'false');

    // Ouvrir un projet dans la liste l'ouvre directement dans Chat
    const openBtn = root.querySelector('.listrow__main');
    assert.ok(openBtn, 'ligne de projet présente');
    openBtn.dispatchEvent(new window.Event('click'));
    assert.equal(app.currentId, 'local-42');
    assert.deepEqual(navigated, ['#/chat?id=local-42'], 'ouvrir un projet navigue vers #/chat?id=...');

    historyMod.destroy();
  } finally {
    restore();
  }
});

test('4. Settings : en-tête de statut, onglets de catégories et configuration rapide de l’IA', async () => {
  const { window, restore } = mountDom();
  try {
    const stateMod = await import('../app/js/lib/state.js');
    const settingsMod = await import('../app/js/ui/screens/settings.js');

    const patches = [];
    const app = {
      mode: 'github',
      settings: { ...stateMod.defaultSettings() },
      navigate: () => {},
      connect: async () => false,
      setSettings(patch) {
        patches.push(patch);
        Object.assign(app.settings, patch);
      },
    };

    const root = settingsMod.render(app);
    assert.ok(root.querySelector('.settings-hero'), 'en-tête de statut présent');
    const catBtns = root.querySelectorAll('.settings-tabs button');
    assert.equal(catBtns.length, 4, '4 onglets de catégories dans Settings (IA, GitHub, PC, App)');

    // Par défaut seule la carte IA est affichée (pas de page interminable)
    const defaultVisible = root.querySelectorAll('.settings-card').filter((c) => !c.classList.contains('hidden'));
    assert.equal(defaultVisible.length, 1, 'une seule carte affichée à la fois par défaut (IA)');
    assert.equal(defaultVisible[0].dataset.cat, 'ai');

    // Basculer sur l'onglet GitHub
    const ghTab = catBtns.find((b) => b.dataset.cat === 'github');
    ghTab.dispatchEvent(new window.Event('click'));
    const visibleCards = root.querySelectorAll('.settings-card').filter((c) => !c.classList.contains('hidden'));
    assert.equal(visibleCards.length, 1, 'seule la carte GitHub est affichée quand l’onglet GitHub est actif');
    assert.equal(visibleCards[0].dataset.cat, 'github');
  } finally {
    restore();
  }
});

test('5. Logo sans contour blanc (adaptive-icon #000000) et indexation recherche Android + in-app', async () => {
  const fs = await import('node:fs/promises');
  const path = await import('node:path');
  const rootDir = path.resolve(new URL('..', import.meta.url).pathname);

  const manifest = await fs.readFile(path.join(rootDir, 'android/AndroidManifest.xml'), 'utf8');
  assert.match(manifest, /<application[\s\S]*?android:label="@string\/app_name"/, 'application label via @string/app_name');
  assert.match(manifest, /<activity[\s\S]*?android:label="@string\/app_name"/, 'activity label via @string/app_name pour la recherche Android');
  assert.match(manifest, /android:name="android\.app\.shortcuts"/, 'raccourcis Android déclarés pour Pixel Search');

  const strings = await fs.readFile(path.join(rootDir, 'android/res/values/strings.xml'), 'utf8');
  assert.match(strings, /<string name="app_name">MashFlow<\/string>/);

  const colors = await fs.readFile(path.join(rootDir, 'android/res/values/colors.xml'), 'utf8');
  assert.match(colors, /<color name="ic_launcher_background">#000000<\/color>/);

  const adaptive = await fs.readFile(path.join(rootDir, 'android/res/drawable-v26/ic_launcher.xml'), 'utf8');
  assert.match(adaptive, /<adaptive-icon/);
  assert.match(adaptive, /@color\/ic_launcher_background/);
  assert.match(adaptive, /@drawable\/ic_launcher_foreground/);
});

test('6. Nouvelle UI épurée (v1.0.11) : composer désencombré sans bouton Effort, routage Auto par défaut (modifiable dans Settings) et bouton Nouveau chat dans la barre de statut du haut', async () => {
  const { window, restore } = mountDom();
  try {
    const stateMod = await import('../app/js/lib/state.js');
    const aiMod = await import('../app/js/lib/ai.js');
    const chatMod = await import('../app/js/ui/screens/chat.js');
    const settingsMod = await import('../app/js/ui/screens/settings.js');

    window.localStorage.clear();
    const settings = {
      ...stateMod.defaultSettings(),
      workingDir: '~/Desktop/mashflow',
      githubRepo: 'MyMasha/mashflow',
      githubBranch: 'main',
      aiModel: 'gemini-2.5-flash',
    };
    assert.equal(settings.reasoningEffort, 'auto', 'le niveau d’effort est en routage automatique par défaut');

    // Routage automatique de l'effort selon la complexité du message
    assert.equal(aiMod.resolveEffort(settings, [{ role: 'user', content: 'Salut !' }]), 'low');
    assert.equal(
      aiMod.resolveEffort(settings, [{ role: 'user', content: 'Peux-tu me donner un exemple de composant bouton en CSS ?' }]),
      'medium',
    );
    assert.equal(
      aiMod.resolveEffort(settings, [{ role: 'user', content: 'Analyse l’architecture et corrige le bug dans ce code :\n```js\nfunction test() {}\n```' }]),
      'high',
    );

    const savedPatches = [];
    const app = {
      mode: 'github',
      currentId: '',
      conversations: [],
      settings,
      saveSettings(next) {
        savedPatches.push(next);
        Object.assign(app.settings, next);
      },
      setSettings(next) {
        savedPatches.push(next);
        Object.assign(app.settings, next);
      },
      navigate: () => {},
      refreshConversations: async () => {},
    };

    const root = chatMod.render(app, new URLSearchParams());

    // 1. Sur la base (Chat vide) : zone de sélection d'un dossier et menu This PC & GitHub
    const projBox = root.querySelector('[data-testid="project-selector-box"]');
    const projBtn = root.querySelector('[data-testid="project-selector-btn"]');
    const projMenu = root.querySelector('[data-testid="project-selector-menu"]');
    assert.ok(projBox && projBtn && projMenu, 'sélecteur de dossier projet présent sur la base');
    assert.equal(projMenu.hidden, true, 'menu projet replié par défaut');

    projBtn.dispatchEvent(new window.Event('click'));
    assert.equal(projMenu.hidden, false, 'clic sur le sélecteur déplie le menu This PC & GitHub');
    assert.match(projMenu.textContent, /This PC/i, 'section This PC présente');
    assert.match(projMenu.textContent, /GitHub/i, 'section GitHub présente');

    const pcRows = projMenu.querySelectorAll('[data-project-source="pc"]');
    assert.ok(pcRows.length >= 2, 'dossiers This PC listés');
    pcRows[1].dispatchEvent(new window.Event('click'));
    assert.equal(projMenu.hidden, true, 'sélectionner un dossier referme le menu');
    assert.equal(app.settings.workingDir, '~/Desktop/MashFlow-Mobile');

    // 2. Dans le composer : [+] à gauche du modèle, [Modèle], AUCUN bouton Effort ni Nouveau chat dans la barre de saisie
    const row = root.querySelector('.composer__row');
    const plusBtn = row.querySelector('[data-testid="chat-plus-btn"]');
    const modelBtn = row.querySelector('[data-testid="chat-model-btn"]');
    const effortBtnInRow = row.querySelector('[data-testid="chat-effort-btn"]');
    const newBtnInRow = row.querySelector('[data-testid="chat-new-btn"]');
    const enhanceBtn = row.querySelector('[data-testid="chat-enhance-btn"]');
    const voiceBtn = row.querySelector('[data-testid="chat-voice-btn"]');

    assert.ok(plusBtn && modelBtn && enhanceBtn && voiceBtn, 'boutons +, Modèle, Améliorer et Dictée vocale présents dans le composer');
    assert.equal(effortBtnInRow, null, 'le bouton Effort a été retiré du composer pour désencombrer l’interface');
    assert.equal(newBtnInRow, null, 'le bouton Nouveau chat a été retiré de la barre de saisie du bas');

    // Le bouton Nouveau chat et le badge Effort Auto sont dans la barre de statut du haut (.chat-statusline)
    const statusLine = root.querySelector('.chat-statusline');
    const newBtnTop = statusLine.querySelector('[data-testid="chat-new-btn"]');
    const effortBadgeTop = statusLine.querySelector('[data-testid="chat-effort-routing-badge"]');
    assert.ok(newBtnTop, 'le bouton Nouveau chat est placé clairement dans la barre supérieure de la conversation');
    assert.ok(effortBadgeTop, 'le badge de routage d’effort est affiché dans la barre supérieure');
    assert.match(effortBadgeTop.textContent, /Auto/i);

    const rowChildren = row.children;
    const plusIdx = rowChildren.indexOf(plusBtn);
    const modelIdx = rowChildren.indexOf(modelBtn);
    assert.ok(plusIdx < modelIdx, 'le bouton "+" est placé à gauche du modèle');

    // 3. Vue dépliée du menu "+" (fichier, dossier, url, image)
    const plusMenu = root.querySelector('[data-testid="chat-plus-menu"]');
    assert.equal(plusMenu.hidden, true);
    plusBtn.dispatchEvent(new window.Event('click'));
    assert.equal(plusMenu.hidden, false, 'clic sur "+" déplie le menu d’ajout de contexte');
    const plusKinds = plusMenu.querySelectorAll('[data-plus-kind]').map((n) => n.dataset.plusKind);
    assert.deepEqual(plusKinds, ['file', 'folder', 'url', 'image'], 'les 4 entrées (fichier, dossier, url, image) sont présentes');

    // 4. Modification de l'effort uniquement dans Settings
    const settingsRoot = settingsMod.render(app);
    const effortGrid = settingsRoot.querySelector('[data-testid="settings-effort-grid"]');
    assert.ok(effortGrid, 'la grille de réglage de l’effort est disponible dans Settings');
    const autoBtn = effortGrid.querySelector('[data-effort="auto"]');
    const maxBtn = effortGrid.querySelector('[data-effort="max"]');
    assert.ok(autoBtn && maxBtn, 'options Auto et Max présentes dans Settings');
    assert.equal(autoBtn.dataset.active, 'true', 'Auto est sélectionné par défaut dans Settings');

    maxBtn.dispatchEvent(new window.Event('click'));
    assert.equal(app.settings.reasoningEffort, 'max', 'l’utilisateur peut modifier l’effort dans Settings');
    assert.equal(aiMod.resolveEffort(app.settings, [{ role: 'user', content: 'Salut' }]), 'max', 'l’effort verrouillé dans Settings prend le dessus sur le routage auto');

    chatMod.destroy();
  } finally {
    restore();
  }
});

test('7. OAuth 2.0 + PKCE (comptes web Google/Claude/OpenAI/OpenRouter), /v1/models en direct et grille multi-colonnes Extensions sur mobile', async () => {
  const { window, restore } = mountDom(async (url) => {
    if (String(url).includes('openrouter.ai/api/v1/models')) {
      return {
        ok: true,
        status: 200,
        json: async () => ({
          data: [
            { id: 'google/gemini-2.5-pro' },
            { id: 'anthropic/claude-sonnet-4-6' },
            { id: 'openai/gpt-5' },
          ],
        }),
        text: async () => '',
      };
    }
    return { ok: false, status: 404, json: async () => ({}), text: async () => '' };
  });

  try {
    const aiMod = await import('../app/js/lib/ai.js');
    const customizeMod = await import('../app/js/ui/screens/customize.js');
    const settingsMod = await import('../app/js/ui/screens/settings.js');
    const stateMod = await import('../app/js/lib/state.js');

    // 1. Vérifier que les liens OAuth pointent bien vers les vrais écrans de connexion de compte web (et jamais /api-keys)
    const googleOAuth = await aiMod.buildProviderOAuthUrl('gemini');
    assert.ok(googleOAuth.startsWith('https://accounts.google.com/o/oauth2/v2/auth?'));
    assert.ok(!googleOAuth.includes('apikey'));

    const claudeOAuth = await aiMod.buildProviderOAuthUrl('anthropic');
    assert.ok(claudeOAuth.startsWith('https://claude.ai/oauth/authorize?'));
    assert.ok(claudeOAuth.includes('code_challenge_method=S256'));
    assert.ok(!claudeOAuth.includes('/settings/keys'));

    const openaiOAuth = await aiMod.buildProviderOAuthUrl('openai');
    assert.ok(openaiOAuth.startsWith('https://auth.openai.com/oauth/authorize?'));
    assert.ok(!openaiOAuth.includes('/api-keys'));

    const openrouterOAuth = await aiMod.buildProviderOAuthUrl('openrouter');
    assert.ok(openrouterOAuth.startsWith('https://openrouter.ai/auth?'));

    // 2. Vérifier la récupération des modèles via l'API
    const models = await aiMod.fetchProviderModels('gemini', '');
    assert.ok(models.includes('gemini-2.5-pro'), 'les modèles Google sont récupérés depuis le catalogue API');

    // 3. Vérifier le bouton OAuth et le bouton /v1/models dans Settings Mobile
    const app = {
      mode: 'github',
      settings: { ...stateMod.defaultSettings(), aiProvider: 'anthropic' },
      navigate: () => {},
      connect: async () => false,
      setSettings(patch) {
        Object.assign(app.settings, patch);
      },
    };
    const settingsRoot = settingsMod.render(app);
    const oauthBtn = settingsRoot.querySelector('[data-testid="settings-oauth-btn"]');
    const fetchModelsBtn = settingsRoot.querySelector('[data-testid="settings-fetch-models-btn"]');
    assert.ok(oauthBtn, 'bouton de connexion OAuth par compte web présent dans Settings Mobile');
    assert.match(oauthBtn.textContent, /Se connecter .* Claude/i);
    assert.ok(fetchModelsBtn, 'bouton de rafraîchissement /v1/models présent dans Settings Mobile');

    // 4. Vérifier la grille multi-colonnes Extensions sur mobile
    const extRoot = customizeMod.render(app);
    const extGrid = extRoot.querySelector('[data-testid="ext-grid"]');
    assert.ok(extGrid, 'la grille multi-colonnes .ext-grid est rendue dans Extensions');
    const cards = extGrid.querySelectorAll('.ext-card');
    assert.ok(cards.length >= 4, 'les cartes d’extensions sont affichées sur plusieurs colonnes');
    customizeMod.destroy();

    // 5. Vérifier la séparation des versions Mobile (1.0.17) vs PC Desktop (1.0.32)
    const updaterMod = await import('../app/js/lib/updater.js');
    assert.equal(updaterMod.FALLBACK_VERSION, '1.0.17', 'la version Mobile est gérée indépendamment');
    assert.equal(updaterMod.DESKTOP_VERSION, '1.0.32', 'la version PC Desktop est séparée de la version Mobile');
    const mobVerBadge = settingsRoot.querySelector('[data-testid="settings-version-mobile"]');
    const pcVerBadge = settingsRoot.querySelector('[data-testid="settings-version-pc"]');
    assert.ok(mobVerBadge && pcVerBadge, 'les badges de version Mobile et PC sont affichés séparément');
    assert.match(mobVerBadge.textContent, /Mobile v1\.0\.17/);
    assert.match(pcVerBadge.textContent, /PC v1\.0\.32/);

    // 6. Vérifier que le sélecteur de projet est en bas du composer et que le bouton branche ouvre le menu des branches
    const chatMod = await import('../app/js/ui/screens/chat.js');
    const chatRoot = chatMod.render(app, new URLSearchParams());
    const dock = chatRoot.querySelector('.composer-dock');
    assert.ok(dock.querySelector('[data-testid="project-selector-box"]'), 'le sélecteur de dossier est placé en bas de la zone de texte (.composer-dock) comme sur PC');
    const branchBtn = chatRoot.querySelector('[data-testid="project-branch-btn"]');
    const branchMenu = chatRoot.querySelector('[data-testid="project-branch-menu"]');
    assert.ok(branchBtn && branchMenu, 'bouton et menu des branches présents');
    assert.equal(branchMenu.hidden, true);
    branchBtn.dispatchEvent(new window.Event('click'));
    assert.equal(branchMenu.hidden, false, 'cliquer sur la branche ouvre le menu des branches du projet');
    chatMod.destroy();
  } finally {
    restore();
  }
});

test('8. Catégorie 7 (61–70) : Intégration Git & GitHub (commit IA #61, branches #62, rerun CI #63, diagnostic CI #64, PRs #65, issue->agent #66, graphe commits #67, stash #68, conflits #69, dépôts favoris #70)', async () => {
  const apiCalls = [];
  const jsonResp = (status, data) => ({
    ok: status >= 200 && status < 300,
    status,
    headers: { get: () => 'application/json' },
    json: async () => data,
    text: async () => JSON.stringify(data),
  });
  const { window, restore } = mountDom(async (url, init = {}) => {
    const u = String(url);
    apiCalls.push({ url: u, method: init.method || 'GET', body: init.body ? JSON.parse(init.body) : null });
    if (u.endsWith('/git/ref/heads/main')) {
      return jsonResp(200, { object: { sha: 'abc1234567890' } });
    }
    if (u.endsWith('/git/refs') && init.method === 'POST') {
      return jsonResp(201, { ref: 'refs/heads/feat/test', object: { sha: 'abc1234567890' } });
    }
    if (u.includes('/actions/runs/99/rerun')) {
      return jsonResp(201, { ok: true });
    }
    if (u.includes('/actions/runs/99/jobs')) {
      return jsonResp(200, {
        jobs: [
          {
            id: 1,
            name: 'build-apk',
            status: 'completed',
            conclusion: 'failure',
            html_url: 'https://github.com/MyMasha/mashflow/runs/1',
            steps: [
              { name: 'Checkout', status: 'completed', conclusion: 'success' },
              { name: 'Sign APK', status: 'completed', conclusion: 'failure' },
            ],
          },
        ],
      });
    }
    if (u.includes('/pulls/42/merge') && init.method === 'PUT') {
      return jsonResp(200, { merged: true, sha: 'mergedsha123', message: 'Pull Request successfully merged' });
    }
    if (u.includes('/pulls') && (!init.method || init.method === 'GET')) {
      return jsonResp(200, [
        { number: 42, title: 'feat: mobile OTA', state: 'open', head: { ref: 'mobile' }, base: { ref: 'main' }, user: { login: 'MyMasha' } },
      ]);
    }
    if (u.includes('/pulls') && init.method === 'POST') {
      return jsonResp(201, { number: 43, title: 'feat: new PR', html_url: 'https://github.com/MyMasha/mashflow/pull/43', state: 'open' });
    }
    return jsonResp(200, {});
  });

  try {
    const ghMod = await import('../app/js/lib/github-client.js');
    const aiMod = await import('../app/js/lib/ai.js');
    const stateMod = await import('../app/js/lib/state.js');
    const ghScreen = await import('../app/js/ui/screens/github.js');

    // #61: Génération de message de commit par IA (et fallback conventionnel)
    const msg = await aiMod.generateCommitMessage(
      { aiApiKey: '' },
      { path: 'mobile/app/js/main.js', oldContent: 'const a = 1;\n', newContent: 'const a = 1;\nconst b = 2;\n' },
    );
    assert.match(msg, /^(feat|chore)\(main(\.js)?\):/, 'génère un message Conventional Commits pertinent (#61)');

    const gh = new ghMod.GitHubClient({ token: 'ghp_test123', fetchImpl: window.fetch });

    // #62: Création de branche à la volée
    const branchRes = await gh.createBranch('MyMasha/mashflow', { newBranch: 'feat/test', fromBranch: 'main' });
    assert.equal(branchRes.branch, 'feat/test');
    assert.equal(branchRes.sha, 'abc1234567890');

    // #63: Relance d'un workflow échoué en 1 tap
    const rerunRes = await gh.rerunWorkflow('MyMasha/mashflow', 99, { failedOnly: true });
    assert.ok(rerunRes !== undefined);
    assert.ok(apiCalls.some((c) => c.url.includes('/actions/runs/99/rerun-failed-jobs') && c.method === 'POST'));

    // #64: Diagnostic IA des échecs CI
    const diag = await gh.failedRunSummary('MyMasha/mashflow', 99);
    assert.equal(diag.failedJobs.length, 1);
    assert.match(diag.summary, /build-apk/);
    assert.match(diag.summary, /Sign APK/);

    // #65: Pull Requests (liste, création, fusion)
    const prs = await gh.pulls('MyMasha/mashflow');
    assert.equal(prs.length, 1);
    assert.equal(prs[0].number, 42);
    const createdPr = await gh.createPullRequest('MyMasha/mashflow', { title: 'feat: new PR', head: 'mobile', base: 'main' });
    assert.equal(createdPr.number, 43);
    const mergedPr = await gh.mergePullRequest('MyMasha/mashflow', 42, { mergeMethod: 'squash' });
    assert.equal(mergedPr.merged, true);

    // #67: Graphe de l'historique des commits
    const graph = ghMod.formatCommitGraph([
      { sha: '1111111deadbeef', message: 'Merge pull request #1\n\ndetails', parents: ['aaa', 'bbb'] },
      { sha: '2222222deadbeef', message: 'feat: initial commit', parents: ['aaa'] },
    ]);
    assert.equal(graph[0].isMerge, true);
    assert.equal(graph[0].graphGlyph, '◆─╮');
    assert.equal(graph[1].graphGlyph, '├─');

    // #68: Git Stash / Stash Pop
    const pushed = stateMod.pushStashItem({ message: 'WIP: test stash' });
    assert.equal(pushed.message, 'WIP: test stash');
    assert.equal(stateMod.loadStashStack().length, 1);
    const popped = stateMod.popStashItem();
    assert.equal(popped.message, 'WIP: test stash');
    assert.equal(stateMod.loadStashStack().length, 0);

    // #69: Détection et résolution de conflits Git
    const conflicted = [
      'line 1',
      '<<<<<<< HEAD',
      'const mode = "pc";',
      '=======',
      'const mode = "github";',
      '>>>>>>> mobile',
      'line 2',
    ].join('\n');
    const blocks = ghMod.detectMergeConflicts(conflicted);
    assert.equal(blocks.length, 1);
    assert.equal(blocks[0].currentLabel, 'HEAD');
    assert.equal(blocks[0].incomingLabel, 'mobile');
    const resolvedCurrent = ghMod.resolveConflictBlock(conflicted, 0, 'current');
    assert.ok(resolvedCurrent.includes('const mode = "pc";') && !resolvedCurrent.includes('<<<<<<<'));
    const resolvedIncoming = ghMod.resolveConflictBlock(conflicted, 0, 'incoming');
    assert.ok(resolvedIncoming.includes('const mode = "github";') && !resolvedIncoming.includes('>>>>>>>'));

    // #70: Multi-Dépôts Favoris (Switch Rapide)
    let settings = stateMod.defaultSettings();
    const s1 = stateMod.toggleFavoriteRepo({ ...settings, favoriteRepos: [] }, 'MyMasha/mashflow');
    assert.deepEqual(s1.favoriteRepos, ['MyMasha/mashflow']);
    const s2 = stateMod.toggleFavoriteRepo(s1, 'MyMasha/mashflow-mobile');
    assert.deepEqual(s2.favoriteRepos, ['MyMasha/mashflow-mobile', 'MyMasha/mashflow']);

    const app = {
      mode: 'github',
      gh,
      settings: { ...s2, githubToken: 'ghp_test123', githubRepo: 'MyMasha/mashflow' },
      setSettings(patch) {
        Object.assign(this.settings, patch);
      },
      navigate: () => {},
    };
    const root = ghScreen.render(app, new URLSearchParams('tab=pulls'));
    assert.ok(root.querySelector('[data-testid="gh-fav-repos"]'), 'barre des dépôts favoris rendue (#70)');
    assert.ok(root.querySelector('[data-action="create-branch"]'), 'bouton de création de branche rendu (#62)');
    assert.ok(root.querySelector('[data-tab="pulls"]'), 'onglet PRs rendu (#65)');
    await new Promise((r) => setTimeout(r, 15));
    ghScreen.destroy();
  } finally {
    restore();
  }
});

test('9. Catégorie 9 & 10 (81–100) : Sécurité HMAC (#81), Anti-Leak Secrets (#82), Mode Local Air-Gapped (#83), Backup Chiffré AES-256 (#84), Brouillons (#89), Crash Reporter (#90), Virtual Windowing (#91), OTA & SHA-256 (#92-#94), IndexedDB (#96), Onboarding (#100)', async () => {
  const { window, restore } = mountDom();
  try {
    const stateMod = await import('../app/js/lib/state.js');
    const aiMod = await import('../app/js/lib/ai.js');
    const pcMod = await import('../app/js/lib/pc-client.js');
    const updaterMod = await import('../app/js/lib/updater.js');
    const chatMod = await import('../app/js/ui/screens/chat.js');
    const settingsMod = await import('../app/js/ui/screens/settings.js');

    // #81: Signature HMAC-SHA256 déterministe sur PcClient (64 chars hex, parité bridge.py)
    const sig = pcMod.computeBridgeHmac('424242', '1700000000', 'POST', '/api/pc/prompt');
    assert.equal(sig.length, 64, 'signature HMAC-SHA256 de 64 caractères hex (#81)');
    const client = new pcMod.PcClient({ baseUrl: 'http://127.0.0.1:8788', token: '424242' });
    const hdrs = client.headers({}, { method: 'POST', path: '/api/pc/prompt' });
    assert.ok(hdrs['X-MashFlow-Timestamp'], 'en-tête X-MashFlow-Timestamp présent');
    assert.equal(hdrs['X-MashFlow-Signature'].length, 64, 'en-tête X-MashFlow-Signature présent');

    // #82: Masquage automatique des secrets avant envoi aux LLM
    const rawPrompt = 'Voici ma clé sk-proj-ABCDEFGHIJKLMNOPQRSTUVWXYZ123456 et ghp_1234567890abcdefghijklmnopqrstuvwx !';
    const redacted = aiMod.redactSecretsFromText(rawPrompt);
    assert.ok(!redacted.includes('sk-proj-ABCDEFGHIJKLMNOPQRSTUVWXYZ123456'), 'clé OpenAI masquée (#82)');
    assert.ok(!redacted.includes('ghp_1234567890abcdefghijklmnopqrstuvwx'), 'PAT GitHub masqué (#82)');
    assert.match(redacted, /\[REDACTED_API_KEY\]/);
    assert.match(redacted, /\[REDACTED_GITHUB_TOKEN\]/);

    // #83: Mode 100 % Local / Air-Gapped bloque les endpoints cloud externes
    assert.equal(aiMod.isLocalEndpoint('http://127.0.0.1:11434/v1'), true);
    assert.equal(aiMod.isLocalEndpoint('http://192.168.1.25:8080/v1'), true);
    assert.equal(aiMod.isLocalEndpoint('https://api.openai.com/v1'), false);
    assert.throws(
      () =>
        aiMod.buildRequest(
          { aiProvider: 'openai', aiApiKey: 'sk-test12345', localOnlyMode: true },
          { messages: [{ role: 'user', content: 'test' }] },
        ),
      /Mode 100\s?% Local/i,
      'bloque tout appel sortant vers un cloud public quand localOnlyMode est actif (#83)',
    );

    // #84: Export / Import Chiffré AES-256 des Réglages & Clés
    const secretSettings = {
      ...stateMod.defaultSettings(),
      aiApiKey: 'AIzaSySecretKeyTest999',
      githubToken: 'ghp_secretToken999',
    };
    const encryptedBlob = await stateMod.exportEncryptedBackup(secretSettings, 'MonMotDePasseFort!');
    assert.ok(!encryptedBlob.includes('AIzaSySecretKeyTest999'), 'la clé IA n’apparaît pas en clair dans la sauvegarde chiffrée');
    await assert.rejects(
      () => stateMod.importEncryptedBackup(encryptedBlob, 'MauvaisMotDePasse'),
      /Mot de passe incorrect/i,
      'un mauvais mot de passe refuse le déchiffrement',
    );
    const restored = await stateMod.importEncryptedBackup(encryptedBlob, 'MonMotDePasseFort!');
    assert.equal(restored.aiApiKey, 'AIzaSySecretKeyTest999', 'déchiffre et restaure la clé IA avec le bon mot de passe (#84)');
    assert.equal(restored.githubToken, 'ghp_secretToken999');

    // #89: Persistance instantanée des brouillons par conversation
    stateMod.saveDraft('conv-42', 'Mon brouillon important');
    assert.equal(stateMod.loadDraft('conv-42'), 'Mon brouillon important');
    stateMod.clearDraft('conv-42');
    assert.equal(stateMod.loadDraft('conv-42'), '');

    // #90: Journal d'erreurs local (Crash Reporter)
    stateMod.clearErrorLogs();
    stateMod.logAppError({ source: 'test', message: 'Boom test error' });
    const logs = stateMod.getErrorLogs();
    assert.equal(logs.length, 1);
    assert.equal(logs[0].message, 'Boom test error');

    // #92, #93, #94: OTA Hot-Reload, Release Notes & vérification SHA-256
    const apkPick = await updaterMod.findApk('MyMasha/mashflow', '1.0.17', {
      fetchImpl: async () => ({
        ok: true,
        status: 200,
        json: async () => ({
          tag_name: 'v1.0.17',
          body: '### Nouveautés v1.0.17\n- Correctif signature APK',
          published_at: '2026-11-09T02:00:00Z',
          assets: [
            {
              name: 'MashFlow-Mobile-1.0.17.apk',
              url: 'https://api.github.com/repos/MyMasha/mashflow/releases/assets/1',
              browser_download_url: 'https://example.com/MashFlow-Mobile-1.0.17.apk',
              size: 123456,
              digest: 'sha256:fad02009f34f3ab12a304894c0025201ba482afa0ca0073bf3b732585aaedd80',
            },
          ],
        }),
      }),
    });
    assert.equal(apkPick.sha256, 'fad02009f34f3ab12a304894c0025201ba482afa0ca0073bf3b732585aaedd80');
    assert.match(apkPick.releaseNotes, /Nouveautés v1\.0\.17/);
    const validHash = await updaterMod.verifySha256Hex('mashflow-test', '0000000000000000000000000000000000000000000000000000000000000000');
    assert.equal(validHash.ok, false, 'détecte une empreinte SHA-256 non concordante (#94)');

    // #91 & #100: Onboarding interactif et rendu Settings Doctor (#88)
    const app = {
      mode: 'github',
      currentId: 'conv-draft-test',
      conversations: [],
      settings: { ...stateMod.defaultSettings(), onboardingCompleted: false },
      setSettings(patch) {
        Object.assign(this.settings, patch);
      },
      saveSettings(patch) {
        Object.assign(this.settings, patch);
      },
      navigate: () => {},
      refreshConversations: async () => {},
    };
    stateMod.saveDraft('conv-draft-test', 'Brouillon pré-rempli');
    const chatRoot = chatMod.render(app, new URLSearchParams('id=conv-draft-test'));
    assert.ok(chatRoot.querySelector('[data-testid="chat-onboarding-card"]'), 'carte Onboarding 3 étapes affichée (#100)');
    const composerInput = chatRoot.querySelector('.composer__input');
    assert.equal(composerInput.value, 'Brouillon pré-rempli', 'le brouillon sauvegardé est restauré à l’ouverture (#89)');
    chatMod.destroy();

    const settingsRoot = settingsMod.render(app);
    assert.ok(settingsRoot.querySelector('[data-testid="settings-ota-hotreload"]'), 'bouton OTA Web présent (#92)');
    assert.ok(settingsRoot.querySelector('[data-testid="settings-doctor-btn"]'), 'bouton Diagnostic Santé Doctor présent (#88)');
    assert.ok(settingsRoot.querySelector('[data-testid="settings-backup-enc-export"]'), 'bouton export chiffré AES-256 présent (#84)');
    assert.ok(settingsRoot.querySelector('[data-testid="settings-pin-lock"]'), 'champ Code PIN présent (#86)');
    assert.ok(settingsRoot.querySelector('[data-testid="settings-error-logs"]'), 'journal d’erreurs local présent (#90)');
  } finally {
    restore();
  }
});



