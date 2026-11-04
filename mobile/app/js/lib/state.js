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
  if (!isBrowser) return base;
  try {
    const raw = window.localStorage.getItem(KEY);
    if (!raw) return base;
    const parsed = JSON.parse(raw);
    return { ...base, ...(parsed && typeof parsed === 'object' ? parsed : {}) };
  } catch {
    return base;
  }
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
  if (settings && settings.bridgeUrl) return String(settings.bridgeUrl).replace(/\/+$/, '');
  if (typeof window !== 'undefined' && window.location) {
    return window.location.origin;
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
