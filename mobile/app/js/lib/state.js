/* Local settings + persisted UI state (localStorage). No DOM, no fetch. */

const KEY = 'mashflow.mobile.settings.v1';

export const MODES = { AUTO: 'auto', PC: 'pc', GITHUB: 'github' };

export function defaultSettings() {
  return {
    // --- connection ---
    mode: MODES.AUTO,           // auto | pc | github
    bridgeUrl: '',              // e.g. http://192.168.1.24:8788 (empty = same origin)
    bridgeToken: '',            // pairing code printed by bridge.py
    autoConnect: true,

    // --- GitHub fallback ---
    githubToken: '',
    githubRepo: '',             // owner/name
    githubBranch: 'main',
    agentWorkflow: 'mashflow-agent.yml',
    agentEventType: 'mashflow-task',

    // --- agent preferences (mirrors the desktop composer pills) ---
    model: '',
    provider: '',
    effort: 'medium',           // none | low | medium | high | max
    agentMode: 'code',          // code | architect | debug | autonomous | fast

    // --- shell ---
    theme: 'dark',              // dark | light
    language: 'fr',
    streamFps: 6,               // screen streaming target
    streamQuality: 60,          // JPEG quality
    streamScale: 70,            // % of the capture size
  };
}

const isBrowser = typeof window !== 'undefined' && typeof window.localStorage !== 'undefined';

export function loadSettings() {
  const base = defaultSettings();
  // aucun choix persisté : on suit le thème du système
  if (isBrowser && typeof window.matchMedia === 'function') {
    try {
      if (window.matchMedia('(prefers-color-scheme: light)').matches) base.theme = 'light';
    } catch {
      /* ignore */
    }
  }
  if (!isBrowser) return base;
  let raw = null;
  try {
    raw = window.localStorage.getItem(KEY);
  } catch {
    return base;
  }
  if (!raw) return base;
  let parsed = null;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return base;
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return base;
  const merged = { ...base, ...parsed };
  return sanitizeSettings(merged);
}

const EFFORTS = ['none', 'low', 'medium', 'high', 'max'];
const AGENT_MODES = ['code', 'architect', 'debug', 'autonomous', 'fast'];
const THEMES = ['dark', 'light'];
const LANGS = ['fr', 'en'];

/** Never trust localStorage: a stringified "6" or a false enum breaks the shell. */
export function sanitizeSettings(input) {
  const s = { ...defaultSettings(), ...(input && typeof input === 'object' ? input : {}) };
  const str = (v) => (typeof v === 'string' ? v : v == null ? '' : String(v));
  const int = (v, fallback, min, max) => {
    const n = Math.round(Number(v));
    if (!Number.isFinite(n)) return fallback;
    return Math.min(max, Math.max(min, n));
  };
  const oneOf = (v, list, fallback) => (list.includes(v) ? v : fallback);
  return {
    ...s,
    mode: oneOf(s.mode, [MODES.AUTO, MODES.PC, MODES.GITHUB], MODES.AUTO),
    bridgeUrl: str(s.bridgeUrl).trim(),
    bridgeToken: str(s.bridgeToken).trim(),
    autoConnect: s.autoConnect !== false,
    githubToken: str(s.githubToken).trim(),
    githubRepo: str(s.githubRepo).trim(),
    githubBranch: str(s.githubBranch).trim() || 'main',
    agentWorkflow: str(s.agentWorkflow).trim() || 'mashflow-agent.yml',
    agentEventType: str(s.agentEventType).trim() || 'mashflow-task',
    model: str(s.model),
    provider: str(s.provider),
    effort: oneOf(s.effort, EFFORTS, 'medium'),
    agentMode: oneOf(s.agentMode, AGENT_MODES, 'code'),
    theme: oneOf(s.theme, THEMES, 'dark'),
    language: oneOf(s.language, LANGS, 'fr'),
    streamFps: int(s.streamFps, 6, 1, 20),
    streamQuality: int(s.streamQuality, 60, 10, 95),
    streamScale: int(s.streamScale, 70, 10, 100),
  };
}

export function saveSettings(settings) {
  if (!isBrowser) return settings;
  try {
    window.localStorage.setItem(KEY, JSON.stringify(settings));
  } catch {
    /* quota / private mode: settings stay in memory */
  }
  return settings;
}

export function patchSettings(patch) {
  const next = { ...loadSettings(), ...(patch || {}) };
  return saveSettings(next);
}

/* ---------------------------------------------------------------- prefs --- */

const RECENT_KEY = 'mashflow.mobile.recent.v1';

export function loadRecent() {
  if (!isBrowser) return [];
  try {
    const raw = window.localStorage.getItem(RECENT_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

export function pushRecent(entry) {
  if (!isBrowser || !entry || !entry.id) return;
  const list = loadRecent().filter((r) => r.id !== entry.id);
  list.unshift(entry);
  try {
    window.localStorage.setItem(RECENT_KEY, JSON.stringify(list.slice(0, 40)));
  } catch {
    /* ignore */
  }
}

/* ------------------------------------------------------------- helpers --- */

/** Default bridge URL: same origin when the PWA is served by bridge.py. */
export function resolveBridgeUrl(settings) {
  if (settings && settings.bridgeUrl) return String(settings.bridgeUrl).trim().replace(/\/+$/, '');
  if (typeof window !== 'undefined' && window.location) {
    const origin = window.location.origin;
    // file:// -> origin "null" : aucune sonde possible, on laisse le bridge vide
    if (!origin || origin === 'null') return '';
    return origin;
  }
  return '';
}

/** Stable device id used by the bridge to remember pairings. */
export function deviceId() {
  const k = 'mashflow.mobile.device.v1';
  if (!isBrowser) return 'node';
  let id = '';
  try {
    id = window.localStorage.getItem(k) || '';
    if (!id) {
      id = `m-${Math.random().toString(36).slice(2, 10)}`;
      window.localStorage.setItem(k, id);
    }
  } catch {
    id = 'm-anon';
  }
  return id;
}

export function applyTheme(theme) {
  if (typeof document === 'undefined') return;
  document.documentElement.setAttribute('data-theme', theme === 'light' ? 'light' : 'dark');
  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta) meta.setAttribute('content', theme === 'light' ? '#FAFAFA' : '#181818');
}
