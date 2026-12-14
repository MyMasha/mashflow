/* MashFlow Mobile — bootstrap, router, shell wiring.
 *
 * Two execution modes, decided at runtime:
 *   PC      the desktop harness is running and bridge.py is up -> live stream,
 *           conversation events, remote control, sending prompts.
 *   GitHub  PC unreachable -> the app works through the GitHub REST API and the
 *           mashflow-agent workflow running on GitHub Actions.
 */

import { iconEl, el, clear, append, toast as domToast, openSheet, closeSheet, qs, syncAppInert, focusFirstIn } from './ui/dom.js';
import { iconSVG } from './lib/icons.js';
import { t, setLanguage, relTime } from './lib/i18n.js';
import { debounce } from './lib/format.js';
import {
  loadSettings,
  saveSettings as persistSettings,
  applyTheme,
  resolveBridgeUrl,
  MODES,
  loadRecent,
  logAppError,
} from './lib/state.js';
import { PcClient, probeBridge } from './lib/pc-client.js';
import { GitHubClient, parseRepo } from './lib/github-client.js';
import { normalizeConversation, sortConversations } from './lib/events.js';
import * as updater from './lib/updater.js';
import { onUpdateEvent } from './lib/native.js';

import * as HomeScreen from './ui/screens/home.js';
import * as ChatScreen from './ui/screens/chat.js';
import * as HistoryScreen from './ui/screens/history.js';
import * as LiveScreen from './ui/screens/live.js';
import * as GitHubScreen from './ui/screens/github.js';
import * as CustomizeScreen from './ui/screens/customize.js';
import * as SettingsScreen from './ui/screens/settings.js';
import { openPanel, destroy as destroyPanel } from './ui/panel.js';

/* ------------------------------------------------------------------ app --- */

const bootState = { started: false };
let connectGen = 0;

export const app = {
  settings: loadSettings(),
  mode: 'github',           // resolved: 'pc' | 'github'
  pc: null,                 // PcClient when connected
  pcHealth: null,
  gh: null,                 // GitHubClient
  conversations: [],        // PC conversations (normalized)
  currentId: '',            // opened conversation
  online: typeof navigator === 'undefined' ? true : navigator.onLine !== false,
  screen: null,
  screenName: '',
  ci: null,                 // GitHub Actions context { repo, branch }

  /**
   * Persiste les réglages SANS détruire l'écran courant (sinon le brouillon du
   * composer, le focus et le scroll étaient perdus à chaque réglage).
   *   rerender: 'shell' -> barre, tabbar, drawer seulement
   *   rerender: 'route' -> reconstruit l'écran (utile quand les libellés changent)
   */
  setSettings(patch, { silent = false, rerender = 'shell' } = {}) {
    const before = app.settings;
    app.settings = persistSettings({ ...app.settings, ...patch });
    if ('theme' in patch && before.theme !== app.settings.theme) applyTheme(app.settings.theme);
    if ('language' in patch && before.language !== app.settings.language) {
      setLanguage(app.settings.language);
      rerender = 'route';
    }
    app.rebuildClients();
    if (!silent) domToast(t('settings.saved'), 'ok', 1600);
    if (rerender === 'route') {
      renderShell();
      route({ force: true });
    } else {
      renderShell();
    }
    return app.settings;
  },

  updateSettings(patch, opts = { silent: true }) {
    return app.setSettings(patch, opts);
  },

  rebuildClients() {
    const s = app.settings;
    app.gh = new GitHubClient({ token: s.githubToken || '' });
    const repo = parseRepo(s.githubRepo || '');
    app.ci = repo ? { repo: s.githubRepo, branch: s.githubBranch || 'main' } : null;
    if (app.pc) app.pc.setToken(s.bridgeToken || '');
  },

  async connect({ quiet = false } = {}) {
    const myGen = ++connectGen;
    const modeBtn = qs('#btn-mode');
    if (modeBtn) modeBtn.disabled = true;
    try {
      const s = app.settings;
      if (s.mode === MODES.GITHUB) {
        if (app.pc && typeof app.pc.destroy === 'function') app.pc.destroy();
        app.pc = null;
        app.pcHealth = null;
        setMode('github');
        return false;
      }
      const base = resolveBridgeUrl(s);
      const probe = await probeBridge(base, s.bridgeToken);
      if (myGen !== connectGen) return false;
      if (probe) {
        if (app.pc && typeof app.pc.destroy === 'function') app.pc.destroy();
        app.pc = new PcClient({ baseUrl: base, token: s.bridgeToken || '' });
        app.pcHealth = probe.health;
        setMode('pc');
        await refreshConversations({ quiet: true }).catch(() => {});
        if (myGen !== connectGen) return false;
        if (!quiet) domToast(`${t('common.pcOnline')} — ${probe.health.host || base}`, 'ok', 2600);
        return true;
      }
      if (app.pc && typeof app.pc.destroy === 'function') app.pc.destroy();
      app.pc = null;
      app.pcHealth = null;
      setMode('github');
      if (!quiet) domToast(t('common.pcOffline'), 'error', 3000);
      return false;
    } finally {
      if (modeBtn && myGen === connectGen) modeBtn.disabled = false;
    }
  },

  navigate(hash) {
    if (location.hash === hash) route({ force: true });
    else location.hash = hash;
  },

  openDrawer: () => openDrawer(),
  closeDrawer: () => closeDrawer(),
  openPanel: (tab) => openPanel(app, tab),
  refreshConversations: (opts) => refreshConversations(opts),
};

function setMode(mode) {
  if (app.mode === mode) {
    updateStatusChrome();
    return;
  }
  app.mode = mode;
  updateStatusChrome();
  renderShell();
}

export async function refreshConversations({ quiet = false } = {}) {
  const localList = loadRecent().map((r) => normalizeConversation(r.id, r));
  if (app.mode !== 'pc' || !app.pc) {
    app.conversations = sortConversations(localList);
    renderShell();
    return app.conversations;
  }
  try {
    const data = await app.pc.conversations();
    const list = Array.isArray(data) ? data : (data && data.conversations) || [];
    const pcConvs = list.map((item) => normalizeConversation(item.id || item.conv_id, item.meta || item));
    const seen = new Set(pcConvs.map((c) => c.id));
    const merged = [...pcConvs, ...localList.filter((c) => !seen.has(c.id))];
    app.conversations = sortConversations(merged);
  } catch (err) {
    if (!quiet) domToast(`${t('common.error')}: ${err.message}`, 'error');
    app.conversations = sortConversations(localList);
  }
  renderShell();
  return app.conversations;
}

/* --------------------------------------------------------------- router --- */

const chatTitle = () => (app.conversations.find((c) => c.id === app.currentId) || {}).title || t('nav.chat');

const SCREENS = {
  home: { mod: ChatScreen, title: chatTitle, tab: 'chat' },
  chat: { mod: ChatScreen, title: chatTitle, tab: 'chat' },
  project: { mod: HistoryScreen, title: () => t('nav.project'), tab: 'project' },
  history: { mod: HistoryScreen, title: () => t('nav.project'), tab: 'project' },
  live: { mod: LiveScreen, title: () => t('live.title'), tab: 'project' },
  github: { mod: GitHubScreen, title: () => t('gh.title'), tab: 'project' },
  customize: { mod: CustomizeScreen, title: () => t('nav.customize'), tab: 'project' },
  settings: { mod: SettingsScreen, title: () => t('settings.title'), tab: 'settings' },
};

function parseHash() {
  const raw = (location.hash || '#/home').replace(/^#\/?/, '');
  const [pathPart, query] = raw.split('?');
  const params = new URLSearchParams(query || '');
  if (pathPart && pathPart.startsWith('c/')) {
    const cid = decodeURIComponent(pathPart.slice(2));
    if (cid && !params.get('id')) params.set('id', cid);
    return { name: 'chat', params };
  }
  return { name: pathPart || 'home', params };
}

export function route({ force = false } = {}) {
  const { name, params } = parseHash();
  // hash inconnu (#/nope, casse, tentative de traversée) : on revient sur
  // l'accueil, sinon l'écran rendu ne correspondait à aucun onglet actif
  if (!SCREENS[name]) {
    if (location.hash && location.hash !== '#/home') history.replaceState(null, '', '#/home');
    return route({ force: true });
  }
  const entry = SCREENS[name];
  const nextId = name === 'chat' || name === 'home' ? params.get('id') || '' : app.currentId;
  const sameRoute = app.screenName === name && app.currentId === nextId;
  if (name === 'chat' || name === 'home') app.currentId = nextId;

  if (!force && sameRoute && !params.get('id')) return;
  if (app.screen && typeof app.screen.destroy === 'function') {
    try {
      app.screen.destroy();
    } catch {
      /* ignore */
    }
  }
  destroyPanel();
  app.screenName = name;
  // une navigation ferme toujours les surcouches (tiroir, feuille, palette)
  closeDrawer();
  closePalette();

  const host = qs('#screen');
  if (!host) return;
  clear(host);
  host.scrollTop = 0;
  host.className = 'screen';

  const titleNode = qs('#bar-title');
  if (titleNode) {
    clear(titleNode);
    append(titleNode, [entry.title()]);
  }

  let node = null;
  try {
    node = entry.mod.render(app, params);
  } catch (err) {
    console.error(err);
    logAppError({ source: `route:${name}`, message: err && err.message ? err.message : String(err), stack: err && err.stack ? err.stack : '' });
    node = el(
      'div',
      { class: 'screen--pad' },
      el('div', { class: 'banner banner--red' }, `${t('common.error')}: ${err.message}`),
    );
  }
  if (node) append(host, [node]);
  app.screen = entry.mod;
  updateStatusChrome();
  renderDrawer();
  renderTabbar(name, params);
  // après reconstruction le focus retombait sur <body> : on le rend au conteneur
  try {
    host.focus({ preventScroll: true });
  } catch {
    /* ignore */
  }
}

/* ----------------------------------------------------------------- shell --- */

function updateStatusChrome() {
  const brand = qs('#bar-brand');
  if (brand) {
    clear(brand);
    append(brand, [
      el('span', {
        class: `dot ${app.mode === 'pc' ? 'dot--ok' : 'dot--idle'}`,
        style: { width: '7px', height: '7px' },
      }),
      el('span', { text: app.mode === 'pc' ? t('common.pcOnline') : t('common.githubMode') }),
    ]);
  }
  const modeBtn = qs('#btn-mode');
  if (modeBtn) {
    clear(modeBtn);
    append(modeBtn, [el('span', { class: 'icon', html: iconSVG(app.mode === 'pc' ? 'monitor' : 'github', 18) })]);
    modeBtn.title = app.mode === 'pc' ? t('common.pcOnline') : t('common.githubMode');
    modeBtn.setAttribute('aria-label', modeBtn.title);
  }
}

function renderTabbar(name, params) {
  const bar = qs('#tabbar');
  if (!bar) return;
  clear(bar);
  const items = [
    { id: 'chat', icon: 'message-square', label: t('nav.chat'), hash: '#/chat', match: ['home', 'chat'] },
    { id: 'project', icon: 'folder', label: t('nav.project'), hash: '#/history', match: ['history', 'project', 'live', 'github', 'customize'] },
    { id: 'settings', icon: 'settings', label: t('nav.settings'), hash: '#/settings', match: ['settings'] },
  ];
  for (const it of items) {
    const active = it.match.includes(name);
    const btn = el(
      'button',
      {
        class: 'tabbar__item',
        // `tab` sert aussi au CSS (pastille de mise à jour) et aux tests.
        dataset: { active: String(active), tab: it.id },
        onclick: () => app.navigate(it.hash),
        'aria-label': it.label,
      },
      iconEl(it.icon, 21),
      el('span', { text: it.label }),
    );
    bar.appendChild(btn);
  }
}

export function renderShell() {
  renderDrawer();
  updateStatusChrome();
  const { name, params } = parseHash();
  renderTabbar(name, params);
}

function renderDrawer() {
  const body = qs('#drawer-body');
  const foot = qs('#drawer-foot');
  if (!body || !foot) return;
  const { name } = parseHash();
  clear(body);
  clear(foot);

  body.appendChild(
    el(
      'button',
      {
        class: 'navrow navrow--new',
        onclick: () => {
          closeDrawer();
          app.currentId = '';
          app.navigate('#/chat');
        },
      },
      iconEl('plus', 18),
      el('span', { class: 'navrow__label', text: t('nav.new') }),
    ),
  );

  const nav = [
    { id: 'history', icon: 'history', label: t('history.title'), hash: '#/history' },
    { id: 'live', icon: 'monitor', label: t('live.title'), hash: '#/live' },
    { id: 'github', icon: 'github', label: t('gh.title'), hash: '#/github' },
    { id: 'customize', icon: 'toolbox', label: t('nav.customize'), hash: '#/customize' },
  ];
  for (const item of nav) {
    body.appendChild(
      el(
        'button',
        {
          class: 'navrow',
          dataset: { active: String(name === item.id) },
          onclick: () => {
            closeDrawer();
            app.navigate(item.hash);
          },
        },
        iconEl(item.icon, 18),
        el('span', { class: 'navrow__label', text: item.label }),
      ),
    );
  }

  body.appendChild(el('div', { class: 'drawer__section', text: t('nav.conversations') }));
  const list = (app.conversations || []).slice(0, 30);
  if (!list.length) {
    body.appendChild(el('div', { class: 'dim', style: { padding: '8px 12px', fontSize: '12.5px' }, text: t('nav.noConversations') }));
  } else {
    const byProject = new Map();
    for (const conv of list) {
      const proj = conv.workingDir || (app.settings && app.settings.githubRepo) || 'MashFlow';
      if (!byProject.has(proj)) byProject.set(proj, []);
      byProject.get(proj).push(conv);
    }
    for (const [proj, convs] of byProject.entries()) {
      const shortProj = proj.split(/[\\/]/).filter(Boolean).pop() || proj;
      const isGh = /^[\w.-]+\/[\w.-]+$/.test(proj) && !proj.includes(':') && !proj.startsWith('/');
      const group = el(
        'div',
        { class: 'drawer-project-group', dataset: { projectGroup: proj } },
        el(
          'div',
          { class: 'drawer-project-head' },
          iconEl(isGh ? 'github' : 'folder', 13),
          el('span', { class: 'drawer-project-head__name', text: isGh ? proj : shortProj }),
          el('span', { class: 'badge', text: String(convs.length) }),
        ),
      );
      for (const conv of convs) {
        group.appendChild(
          el(
            'button',
            {
              class: 'convcard',
              dataset: { active: String(app.currentId === conv.id) },
              onclick: () => {
                closeDrawer();
                app.navigate(`#/chat?id=${encodeURIComponent(conv.id)}`);
              },
            },
            el(
              'div',
              { class: 'convcard__top' },
              el('span', { class: `dot dot--${conv.status === 'error' ? 'error' : conv.status === 'running' ? 'ok pulse' : 'idle'}`, style: { width: '6px', height: '6px' } }),
              el('span', { class: 'convcard__title', text: conv.title }),
            ),
            el(
              'div',
              { class: 'convcard__meta' },
              el('span', { text: relTime(conv.updatedAt) || '—' }),
              conv.workingDir
                ? el(
                    'span',
                    { class: 'convcard__folder' },
                    iconEl('folder', 12),
                    el('span', { text: shortProj }),
                  )
                : null,
            ),
          ),
        );
      }
      body.appendChild(group);
    }
  }

  const pendingUpdate = typeof document !== 'undefined' ? document.documentElement.dataset.update || '' : '';
  if (pendingUpdate) {
    foot.appendChild(
      el(
        'button',
        {
          type: 'button',
          class: 'drawer-update-banner',
          dataset: { testid: 'drawer-update-banner' },
          onclick: () => {
            closeDrawer();
            app.navigate('#/settings');
          },
        },
        iconEl('refresh', 15),
        el(
          'div',
          { style: { flex: '1', minWidth: 0, textAlign: 'left' } },
          el('div', { style: { fontWeight: '600', fontSize: '12.5px' }, text: `Mise à jour Mobile v${pendingUpdate}` }),
          el('div', { class: 'dim', style: { fontSize: '11px' }, text: 'Toucher pour installer l’APK' }),
        ),
      ),
    );
  }

  foot.appendChild(
    el(
      'button',
      {
        class: 'navrow',
        dataset: { active: String(name === 'settings') },
        onclick: () => {
          closeDrawer();
          app.navigate('#/settings');
        },
      },
      iconEl('settings', 18),
      el('span', { class: 'navrow__label', text: t('nav.settings') }),
      el('span', { class: 'badge mono', text: `v${updater.localVersion()}` }),
      el('span', { class: `dot ${app.mode === 'pc' ? 'dot--ok' : 'dot--gold'}` }),
    ),
  );
}

/* ---------------------------------------------------------------- drawer --- */

let drawerPrevFocus = null;

export function openDrawer() {
  const drawer = qs('#drawer');
  const scrim = qs('#scrim');
  const btn = qs('#btn-drawer');
  if (!drawer) return;
  if (drawer.dataset.open !== 'true') {
    drawerPrevFocus = typeof document !== 'undefined' ? document.activeElement || null : null;
  }
  drawer.setAttribute('role', 'dialog');
  drawer.setAttribute('aria-modal', 'true');
  drawer.dataset.open = 'true';
  if (scrim) {
    scrim.dataset.for = 'drawer';
    scrim.dataset.open = 'true';
  }
  if (btn) btn.setAttribute('aria-expanded', 'true');
  syncAppInert();
  focusFirstIn(drawer);
}

export function closeDrawer() {
  const drawer = qs('#drawer');
  const scrim = qs('#scrim');
  const btn = qs('#btn-drawer');
  if (!drawer) return;
  const wasOpen = drawer.dataset.open === 'true';
  drawer.dataset.open = 'false';
  if (scrim && (!scrim.dataset.for || scrim.dataset.for === 'drawer')) {
    scrim.dataset.open = 'false';
  }
  if (btn) btn.setAttribute('aria-expanded', 'false');
  const prev = drawerPrevFocus;
  drawerPrevFocus = null;
  syncAppInert();
  if (wasOpen && prev && typeof prev.focus === 'function' && prev.isConnected !== false) {
    try {
      prev.focus({ preventScroll: true });
    } catch {
      /* ignore */
    }
  }
}

/* --------------------------------------------------------------- palette --- */

const PALETTE_ACTIONS = () => {
  const convMap = new Map();
  for (const c of app.conversations || []) {
    if (c && c.id) convMap.set(c.id, c);
  }
  for (const r of loadRecent()) {
    if (r && r.id && !convMap.has(r.id)) convMap.set(r.id, normalizeConversation(r.id, r));
  }
  const convActions = [...convMap.values()].slice(0, 40).map((c) => {
    const msgText = Array.isArray(c.messages) ? c.messages.map((m) => m.content || '').join(' ') : '';
    const label = c.workingDir ? `${c.title || t('history.task')} (${c.workingDir})` : c.title || t('history.task');
    return {
      group: t('nav.project'),
      icon: 'message-square',
      label,
      searchText: `${label} ${t('nav.project')} ${c.title || ''} ${c.workingDir || ''} ${c.preview || ''} ${msgText}`.toLowerCase(),
      run: () => app.navigate(`#/chat?id=${encodeURIComponent(c.id)}`),
    };
  });
  const baseActions = [
    { group: t('nav.chat'), icon: 'message-square', label: t('nav.new'), run: () => { app.currentId = ''; app.navigate('#/chat'); } },
    { group: t('nav.project'), icon: 'folder', label: t('nav.project') + ' — ' + t('history.title'), run: () => app.navigate('#/history') },
    { group: t('nav.project'), icon: 'monitor', label: t('live.title'), run: () => app.navigate('#/live') },
    { group: t('nav.project'), icon: 'github', label: t('gh.title'), run: () => app.navigate('#/github') },
    { group: t('nav.project'), icon: 'toolbox', label: t('nav.customize'), run: () => app.navigate('#/customize') },
    ...convActions,
    { group: t('nav.settings'), icon: 'settings', label: t('settings.title'), run: () => app.navigate('#/settings') },
    { group: t('nav.settings'), icon: 'refresh', label: t('common.pcOnline') + ' / ' + t('settings.testPc'), run: () => app.connect({ quiet: false }) },
    { group: t('nav.settings'), icon: 'panel', label: t('panel.context'), run: () => openPanel(app, 'context') },
    { group: t('nav.settings'), icon: 'folder', label: t('panel.files'), run: () => openPanel(app, 'files') },
    { group: t('nav.settings'), icon: 'terminal', label: t('panel.terminal'), run: () => openPanel(app, 'terminal') },
    { group: t('nav.settings'), icon: 'users', label: t('panel.agents'), run: () => openPanel(app, 'agents') },
    { group: t('nav.settings'), icon: 'git-commit', label: t('panel.review'), run: () => openPanel(app, 'review') },
  ];
  return baseActions.map((a) => ({
    ...a,
    searchText: a.searchText || `${a.label || ''} ${a.group || ''}`.toLowerCase(),
  }));
};

let paletteIndex = 0;
let paletteItems = [];
let paletteIndexCache = [];
let palettePrevFocus = null;
let paletteDebouncedRender = null;

function showPaletteScrim() {
  removePaletteScrim();
  if (typeof document === 'undefined' || !document.body) return;
  const scrim = el('div', {
    class: 'scrim',
    id: 'palette-scrim',
    dataset: { open: 'true', for: 'palette' },
    'aria-hidden': 'true',
    onclick: () => closePalette(),
  });
  document.body.appendChild(scrim);
}

function removePaletteScrim() {
  if (typeof document === 'undefined') return;
  const existing = document.getElementById('palette-scrim');
  if (existing) existing.remove();
}

function renderPalette(query = '') {
  const list = qs('#palette-list');
  if (!list) return;
  clear(list);
  const q = query.trim().toLowerCase();
  const source = paletteIndexCache.length ? paletteIndexCache : PALETTE_ACTIONS();
  paletteItems = source.filter((a) => !q || a.searchText.includes(q));
  paletteIndex = 0;
  if (!paletteItems.length) {
    list.appendChild(
      el(
        'div',
        { class: 'empty' },
        el('div', { class: 'empty__title', text: t('palette.empty') }),
        el('div', { text: t('palette.emptyHint') }),
      ),
    );
    return;
  }
  let group = '';
  paletteItems.forEach((action, i) => {
    if (action.group !== group) {
      group = action.group;
      list.appendChild(el('div', { class: 'palette__group', text: group }));
    }
    list.appendChild(
      el(
        'button',
        {
          class: 'palette__item',
          dataset: { sel: String(i === 0) },
          onclick: () => runPalette(i),
          onmouseenter: () => selectPalette(i),
        },
        iconEl(action.icon, 16),
        el('span', { text: action.label }),
      ),
    );
  });
}

function selectPalette(i) {
  paletteIndex = i;
  const list = qs('#palette-list');
  if (!list) return;
  [...list.querySelectorAll('.palette__item')].forEach((n, idx) => {
    n.dataset.sel = String(idx === paletteIndex);
  });
}

function runPalette(i) {
  const action = paletteItems[i];
  closePalette();
  if (action) action.run();
}

export function openPalette() {
  const node = qs('#palette');
  if (!node) return;
  if (node.dataset.open !== 'true') {
    palettePrevFocus = typeof document !== 'undefined' ? document.activeElement || null : null;
  }
  node.setAttribute('role', 'dialog');
  node.setAttribute('aria-modal', 'true');
  node.dataset.open = 'true';
  paletteIndexCache = PALETTE_ACTIONS();
  showPaletteScrim();
  syncAppInert();
  const input = qs('#palette-input');
  if (input) {
    input.value = '';
    try {
      input.focus({ preventScroll: true });
    } catch {
      /* ignore */
    }
    setTimeout(() => {
      if (node.dataset.open === 'true') {
        try {
          input.focus({ preventScroll: true });
        } catch {
          /* ignore */
        }
      }
    }, 30);
  } else {
    focusFirstIn(node);
  }
  renderPalette('');
}

export function closePalette() {
  const node = qs('#palette');
  if (!node) return;
  const wasOpen = node.dataset.open === 'true';
  node.dataset.open = 'false';
  if (paletteDebouncedRender && typeof paletteDebouncedRender.cancel === 'function') {
    paletteDebouncedRender.cancel();
  }
  removePaletteScrim();
  const prev = palettePrevFocus;
  palettePrevFocus = null;
  syncAppInert();
  if (wasOpen && prev && typeof prev.focus === 'function' && prev.isConnected !== false) {
    try {
      prev.focus({ preventScroll: true });
    } catch {
      /* ignore */
    }
  }
}

/* --------------------------------------------------------------- PIN lock --- */

let pinLocked = false;

export function isAppLocked() {
  return Boolean(pinLocked && document.getElementById('pin-lock')?.dataset.open === 'true');
}

export function showPinLock() {
  const configuredPin = String((app.settings && app.settings.appLockPin) || '').trim();
  if (!configuredPin || typeof document === 'undefined' || !document.body) return false;
  let overlay = document.getElementById('pin-lock');
  if (overlay && overlay.dataset.open === 'true') return true;
  if (overlay) overlay.remove();

  pinLocked = true;
  const prevFocus = document.activeElement || null;
  const errorBox = el('div', { class: 'pin-lock__error', dataset: { testid: 'pin-lock-error' }, role: 'alert' });
  const pinInput = el('input', {
    class: 'input',
    type: 'password',
    inputmode: 'numeric',
    autocomplete: 'off',
    maxlength: '8',
    placeholder: 'Code PIN',
    'aria-label': 'Code PIN',
    dataset: { testid: 'pin-lock-input' },
  });

  const attemptUnlock = () => {
    const expected = String((app.settings && app.settings.appLockPin) || '').trim();
    if (!expected || pinInput.value.trim() === expected) {
      pinLocked = false;
      overlay.dataset.open = 'false';
      overlay.remove();
      syncAppInert();
      if (prevFocus && typeof prevFocus.focus === 'function' && prevFocus.isConnected !== false) {
        try {
          prevFocus.focus({ preventScroll: true });
        } catch {
          /* ignore */
        }
      }
      return true;
    }
    errorBox.textContent = 'Code PIN incorrect. Réessaie.';
    pinInput.value = '';
    try {
      pinInput.focus();
    } catch {
      /* ignore */
    }
    return false;
  };

  pinInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      attemptUnlock();
    }
  });

  const unlockBtn = el(
    'button',
    {
      type: 'button',
      class: 'btn btn--primary btn--block',
      dataset: { testid: 'pin-lock-submit' },
      onclick: () => attemptUnlock(),
    },
    iconEl('lock', 15),
    el('span', { text: 'Déverrouiller' }),
  );

  overlay = el(
    'div',
    {
      id: 'pin-lock',
      class: 'pin-lock',
      role: 'dialog',
      'aria-modal': 'true',
      'aria-label': 'Verrouillage par code PIN',
      dataset: { open: 'true', testid: 'pin-lock-overlay' },
      tabindex: '-1',
    },
    el(
      'div',
      { class: 'pin-lock__card' },
      el(
        'div',
        { class: 'row', style: { gap: '8px', alignItems: 'center' } },
        iconEl('lock', 20),
        el('strong', { style: { fontSize: 'var(--text-lg)' }, text: 'MashFlow verrouillé' }),
      ),
      el('div', { class: 'dim', style: { fontSize: 'var(--text-sm)' }, text: 'Saisis ton code PIN pour accéder à l’application.' }),
      pinInput,
      errorBox,
      unlockBtn,
    ),
  );

  document.body.appendChild(overlay);
  syncAppInert();
  focusFirstIn(overlay);
  return true;
}

function wirePinLockVisibility() {
  if (typeof document === 'undefined' || typeof document.addEventListener !== 'function') return;
  let wasHidden = false;
  document.addEventListener('visibilitychange', () => {
    const hasPin = Boolean(String((app.settings && app.settings.appLockPin) || '').trim());
    if (!hasPin) {
      wasHidden = false;
      return;
    }
    if (document.hidden) {
      wasHidden = true;
    } else if (wasHidden) {
      wasHidden = false;
      showPinLock();
    }
  });
}

/* ------------------------------------------------------------------ boot --- */

function wireShell() {
  // router: any hash change (link, back button, programmatic navigate)
  window.addEventListener('hashchange', () => route({ force: true }));

  qs('#btn-drawer')?.addEventListener('click', openDrawer);
  qs('#btn-drawer-close')?.addEventListener('click', closeDrawer);
  const dc = qs('#btn-drawer-close');
  if (dc) { clear(dc); append(dc, [el('span', { class: 'icon', html: iconSVG('x', 18) })]); }
  const bd = qs('#btn-drawer');
  if (bd) { clear(bd); append(bd, [el('span', { class: 'icon', html: iconSVG('menu', 20) })]); }
  const bp = qs('#btn-palette');
  if (bp) { clear(bp); append(bp, [el('span', { class: 'icon', html: iconSVG('search', 18) })]); }
  const pc = qs('#palette-close');
  if (pc) { clear(pc); append(pc, [el('span', { class: 'icon', html: iconSVG('x', 16) })]); }
  const pi = qs('#palette-ico');
  if (pi) { clear(pi); append(pi, [el('span', { class: 'icon', html: iconSVG('search', 16) })]); }
  const sc = qs('#sheet-close');
  if (sc) { clear(sc); append(sc, [el('span', { class: 'icon', html: iconSVG('x', 16) })]); }

  qs('#btn-palette')?.addEventListener('click', openPalette);
  qs('#palette-close')?.addEventListener('click', closePalette);
  const sheetClose = qs('#sheet-close');
  if (sheetClose && !sheetClose._sheetWired) {
    sheetClose._sheetWired = true;
    sheetClose.addEventListener('click', closeSheet);
  }
  // un seul gestionnaire pour le fond : il ferme tiroir, feuille et palette
  qs('#scrim')?.addEventListener('click', () => {
    closeDrawer();
    closePalette();
    closeSheet();
  });

  qs('#btn-mode')?.addEventListener('click', async () => {
    const modeBtn = qs('#btn-mode');
    if (modeBtn && modeBtn.disabled) return;
    // cycle auto -> pc -> github -> auto (un mode forcé n'était jamais réversible)
    const order = [MODES.AUTO, MODES.PC, MODES.GITHUB];
    const idx = Math.max(0, order.indexOf(app.settings.mode));
    const next = order[(idx + 1) % order.length];
    app.settings = persistSettings({ ...app.settings, mode: next });
    const prevMode = app.mode;
    const ok = await app.connect({ quiet: true }).catch(() => false);
    const label = { auto: t('settings.modeAuto'), pc: t('settings.modePc'), github: t('settings.modeGithub') }[next] || next;
    domToast(`${label} — ${ok ? t('common.pcOnline') : t('common.githubMode')}`, ok ? 'ok' : 'info', 2400);
    if (app.mode !== prevMode) route({ force: true });
  });

  qs('#btn-panel')?.addEventListener('click', () => openPanel(app, 'context'));

  const paletteInput = qs('#palette-input');
  if (paletteInput) {
    paletteInput.setAttribute('placeholder', t('palette.placeholder'));
    paletteDebouncedRender = debounce((val) => renderPalette(val), 120);
    paletteInput.addEventListener('input', (e) => paletteDebouncedRender(e.target.value));
    paletteInput.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') closePalette();
      else if (e.key === 'ArrowDown') {
        e.preventDefault();
        selectPalette(Math.min(paletteIndex + 1, paletteItems.length - 1));
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        selectPalette(Math.max(paletteIndex - 1, 0));
      } else if (e.key === 'Enter') {
        e.preventDefault();
        runPalette(paletteIndex);
      }
    });
  }

  document.addEventListener('keydown', (e) => {
    if (isAppLocked()) return;
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      openPalette();
    } else if (e.key === 'Escape') {
      closePalette();
      closeSheet();
      closeDrawer();
    }
  });

  window.addEventListener('online', () => {
    app.online = true;
    const prevMode = app.mode;
    app.connect({ quiet: true })
      .then(() => {
        if (app.mode !== prevMode) route({ force: true });
      })
      .catch(() => {});
  });
  window.addEventListener('offline', () => {
    app.online = false;
    domToast(t('common.offline'), 'error', 3000);
  });

  // #90: Journal d'erreurs local (Crash Reporter)
  window.addEventListener('error', (ev) => {
    logAppError({
      source: 'window.error',
      message: (ev && ev.message) || 'Runtime error',
      stack: (ev && ev.error && ev.error.stack) || '',
    });
  });
  window.addEventListener('unhandledrejection', (ev) => {
    const reason = ev && ev.reason;
    logAppError({
      source: 'unhandledrejection',
      message: (reason && reason.message) || String(reason || 'Unhandled promise rejection'),
      stack: (reason && reason.stack) || '',
    });
  });

  wireKeyboardInset();
  wireBackButton();
  wirePinLockVisibility();
  startHeartbeat();
}

/**
 * Le clavier virtuel ne redimensionne pas toujours le layout viewport (Chrome
 * Android « resizes-visual », iOS Safari) : on publie la hauteur du clavier dans
 * `--kb`, consommée par le composer, le bouton « aller en bas » et les toasts.
 */
function wireKeyboardInset() {
  const vv = typeof window !== 'undefined' ? window.visualViewport : null;
  if (!vv || typeof document === 'undefined') return;
  let raf = null;
  const sync = () => {
    if (raf) return;
    const run = () => {
      raf = null;
      const inset = Math.max(0, Math.round(window.innerHeight - vv.height - vv.offsetTop));
      document.documentElement.style.setProperty('--kb', `${inset}px`);
    };
    raf = typeof requestAnimationFrame === 'function' ? requestAnimationFrame(run) : setTimeout(run, 16);
    if (raf && typeof raf.unref === 'function') raf.unref();
  };
  vv.addEventListener('resize', sync, { passive: true });
  vv.addEventListener('scroll', sync, { passive: true });
  window.addEventListener('orientationchange', sync, { passive: true });
  sync();
}

/**
 * Bouton retour Android : referme d'abord la palette, la feuille, le tiroir ou
 * un menu/sidebar d'écran actif (l'app quittait brutalement alors qu'un panneau
 * était ouvert). Exposé à la WebView via `window.mashflowBack()`.
 */
function wireBackButton() {
  if (typeof window === 'undefined') return;
  window.mashflowBack = () => {
    if (isAppLocked()) return true;
    const paletteOpen = qs('#palette')?.dataset.open === 'true';
    const sheetOpen = qs('#sheet')?.dataset.open === 'true';
    const drawerOpen = qs('#drawer')?.dataset.open === 'true';
    if (paletteOpen) {
      closePalette();
      return true;
    }
    if (sheetOpen) {
      closeSheet();
      return true;
    }
    if (drawerOpen) {
      closeDrawer();
      return true;
    }
    if (app.screen && typeof app.screen.onBack === 'function' && app.screen.onBack()) {
      return true;
    }
    return false;
  };
}

/**
 * Sonde le bridge en arrière-plan quand on est en mode GitHub : sans ça, un PC
 * qui revient en ligne laissait l'app en mode GitHub jusqu'au prochain
 * lancement.
 */
let heartbeat = null;
function startHeartbeat() {
  if (heartbeat || typeof window === 'undefined') return;
  let delay = 20_000;
  const tick = async () => {
    if (app.mode !== 'pc' && app.online && app.settings.mode !== MODES.GITHUB) {
      const prevMode = app.mode;
      const ok = await app.connect({ quiet: true }).catch(() => false);
      if (ok) {
        delay = 20_000;
        if (app.mode !== prevMode) route({ force: true });
      } else {
        delay = Math.min(delay * 1.6, 120_000);
      }
    } else {
      delay = 20_000;
    }
    heartbeat = setTimeout(tick, delay);
    if (heartbeat && typeof heartbeat.unref === 'function') heartbeat.unref();
  };
  heartbeat = setTimeout(tick, delay);
  // unref : sous Node/jsdom (tests) un timer en attente ne doit pas bloquer la sortie
  if (heartbeat && typeof heartbeat.unref === 'function') heartbeat.unref();
}

/**
 * Le service worker attend `SKIP_WAITING` : sans ça une mise à jour restait
 * inactive pendant des lancements (un correctif servi n'était jamais appliqué).
 */
function wireServiceWorker() {
  if (!('serviceWorker' in navigator) || location.protocol === 'file:') return;
  let reloading = false;
  navigator.serviceWorker.addEventListener('controllerchange', () => {
    if (reloading) return;
    reloading = true;
    location.reload();
  });
  navigator.serviceWorker
    .register('service-worker.js')
    .then((reg) => {
      if (reg.waiting) reg.waiting.postMessage({ type: 'SKIP_WAITING' });
      reg.addEventListener('updatefound', () => {
        const next = reg.installing;
        if (!next) return;
        next.addEventListener('statechange', () => {
          if (next.state === 'installed' && navigator.serviceWorker.controller) {
            next.postMessage({ type: 'SKIP_WAITING' });
          }
        });
      });
    })
    .catch(() => {
      /* offline cache is optional */
    });
}

/**
 * Contrôle de mise à jour automatique (une fois par 24 h, jamais bloquant).
 *
 * Convention demandée : le dépôt porte un fichier `version-1.0.1`, `version-1.0.2`…
 * dont SEUL LE NOM compte. Si le nom est plus récent que la version installée,
 * l'app prévient et laisse installer depuis les Réglages.
 */
async function autoCheckUpdate() {
  try {
    if (!updater.shouldAutoCheck(app.settings)) return;
    const token = app.settings.githubToken || updater.defaultUpdateToken();
    if (!token) return;
    const res = await updater.checkForUpdate({ ...app.settings, githubToken: token });
    if (!res || !res.ok) return;
    app.setSettings({ lastUpdateCheck: Date.now() }, { silent: true });
    if (!res.updateAvailable) return;
    domToast(t('settings.updateAvailable', { remote: res.remote, local: res.local }), 'info', 6000);
    // une pastille sur l'onglet Réglages, pour retrouver le bouton d'installation
    if (typeof document !== 'undefined') document.documentElement.dataset.update = res.remote;
  } catch {
    /* un contrôle de mise à jour ne doit jamais gêner le démarrage */
  }
}

async function boot() {
  if (bootState.started) return;
  bootState.started = true;
  applyTheme(app.settings.theme);
  setLanguage(app.settings.language);
  app.rebuildClients();
  wireShell();

  // service worker (installable PWA) — only on secure origins
  wireServiceWorker();

  // état de l'installation native de l'APK (téléchargement, progression)
  onUpdateEvent((detail) => {
    const d = detail || {};
    // Le pont natif (MainActivity.emitUpdateEvent) envoie `phase` :
    // download | ready | error. On tolère aussi l'ancien champ `state` pour ne
    // pas casser un APK plus vieux que l'app. Sans cette lecture, un échec de
    // téléchargement s'affichait comme une progression à 0 % (l'utilisateur ne
    // voyait jamais l'erreur) et la fin du téléchargement restait muette.
    const phase = String(d.phase || d.state || 'download');
    const pct = Math.max(0, Math.min(100, Math.round(Number(d.percent) || 0)));
    if (phase === 'error') {
      domToast(t('settings.updateError', { error: d.message || d.error || '?' }), 'error', 5000);
    } else if (phase === 'ready') {
      domToast(t('settings.updateReady'), 'ok', 6000);
    } else {
      domToast(t('settings.updateDownloading', { percent: pct }), 'info', 1600);
    }
  });

  route({ force: true });
  showPinLock();

  // Connexion PC non bloquante : ne reconstruit l'écran que si le mode change
  const initialMode = app.mode;
  app.connect({ quiet: true })
    .then(() => {
      if (app.mode !== initialMode) route({ force: true });
    })
    .catch(() => {});

  autoCheckUpdate();
}

if (typeof document !== 'undefined') {
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', boot);
  else boot();
}

export { SCREENS };
