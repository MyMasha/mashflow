/* Local settings + persisted UI state. No DOM, no fetch.
 *
 * DOUBLE PERSISTANCE (correctif « la clé API disparaît entre deux versions ») :
 * les réglages sont écrits à la fois dans le `localStorage` du WebView et dans
 * le miroir natif Android (`native.js` → SharedPreferences + fichier). Le
 * `localStorage` est indexé par ORIGINE : quand la coquille loopback bascule sur
 * un port de repli (47822-47825) parce que 47821 est pris, l'origine change et
 * le `localStorage` est vide — jeton GitHub et clé API compris. Le miroir natif
 * n'a pas cette fragilité. Chaque écriture est horodatée (`savedAt`) et, au
 * démarrage, la copie la PLUS RÉCENTE gagne puis répare l'autre.
 */

import { readMirror, writeMirror } from './native.js';

const KEY = 'mashflow.mobile.settings.v1';

/** Fournisseurs d'IA proposés dans les Réglages. */
export const AI_PROVIDERS = ['gemini', 'openai', 'anthropic', 'deepseek', 'kimi', 'mimo', 'openrouter', 'custom'];

/** Endpoints par défaut — la clé API saisie sur le téléphone est utilisée ici. */
export const AI_ENDPOINTS = {
  gemini: 'https://generativelanguage.googleapis.com/v1beta',
  openai: 'https://api.openai.com/v1',
  anthropic: 'https://api.anthropic.com/v1',
  deepseek: 'https://api.deepseek.com/v1',
  kimi: 'https://api.moonshot.ai/v1',
  mimo: 'https://api.xiaomimimo.com/v1',
  openrouter: 'https://openrouter.ai/api/v1',
  custom: '',
};

/** Modèle par défaut par fournisseur (l'utilisateur peut le changer). */
export const AI_DEFAULT_MODELS = {
  gemini: 'gemini-2.0-flash',
  openai: 'gpt-4o-mini',
  anthropic: 'claude-3-5-haiku-latest',
  deepseek: 'deepseek-chat',
  kimi: 'kimi-k2.5',
  mimo: 'mimo-v2-flash',
  openrouter: 'anthropic/claude-sonnet-4',
  custom: '',
};

export const MODES = { AUTO: 'auto', PC: 'pc', GITHUB: 'github' };
export const CURRENT_SCHEMA_VERSION = 2;

export function defaultSettings() {
  return {
    schemaVersion: CURRENT_SCHEMA_VERSION,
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

    // --- clé API de l'IA (saisie sur le téléphone) ---
    aiProvider: 'gemini',       // gemini | openai | anthropic | custom
    aiApiKey: '',               // jamais journalisée, jamais envoyée au bridge
    aiModel: '',                // vide = modèle par défaut du fournisseur
    aiBaseUrl: '',              // vide = endpoint du fournisseur (custom: requis)
    aiEnhance: true,            // ✨ du composer : réécrit le prompt via l'IA

    // --- mises à jour de l'APK (fichier `version-X.Y.Z` du dépôt) ---
    updateRepo: 'MyMasha/mashflow',
    updateBranch: 'mobile',
    updatePrefix: 'version-',
    autoCheckUpdates: true,
    lastUpdateCheck: 0,         // epoch ms du dernier contrôle
    skippedUpdate: '',          // version que l'utilisateur a choisi d'ignorer

    // --- agent preferences (mirrors the desktop composer pills) ---
    model: '',
    provider: '',
    effort: 'medium',           // auto | none | low | medium | high | max
    reasoningEffort: 'auto',    // routage automatique par défaut (modifiable dans Settings)
    agentMode: 'code',          // code | architect | debug | autonomous | fast

    // --- shell ---
    theme: 'dark',              // dark | light
    language: 'fr',
    streamFps: 6,               // screen streaming target
    streamQuality: 60,          // JPEG quality
    streamScale: 70,            // % of the capture size

    savedAt: 0,                 // epoch ms de la dernière écriture (0 = inconnu)
  };
}

function getStorage() {
  try {
    if (typeof window !== 'undefined' && window.localStorage) return window.localStorage;
    if (typeof localStorage !== 'undefined' && localStorage) return localStorage;
  } catch {
    /* ignore */
  }
  return null;
}

const SECRET_KEYS = ['aiApiKey', 'githubToken', 'bridgeToken'];
const LEGACY_KEYS = ['mashflow.mobile.settings', 'mashflow.settings'];

/** Horodatage d'écriture d'une copie de réglages (0 = inconnu). */
function savedAtOf(obj) {
  const n = Math.round(Number(obj && obj.savedAt));
  return Number.isFinite(n) && n > 0 ? n : 0;
}

function parseStoredSettings(raw) {
  if (!raw || typeof raw !== 'string') return null;
  let parsed = null;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return null;
  return parsed;
}

/** Écrit les réglages dans les DEUX magasins (localStorage + miroir natif). */
function persistBoth(settings, savedAt) {
  const stamp = savedAt || Date.now();
  const payload = { ...settings, savedAt: stamp };
  const storage = getStorage();
  if (storage) {
    try {
      storage.setItem(KEY, JSON.stringify(payload));
    } catch {
      /* quota / mode privé : le miroir natif prend le relais */
    }
  }
  writeMirror(payload, stamp);
  return stamp;
}

/**
 * Réglages courants : la copie la plus récente entre `localStorage` et le
 * miroir natif, puis réparation du magasin perdant.
 *
 * Sans ça, un repli de port au démarrage (ou un WebView nettoyé) rendait un
 * `localStorage` vide alors que le miroir natif contenait encore la clé API.
 */
export function loadSettings() {
  const base = defaultSettings();
  // aucun choix persisté : on suit le thème du système
  if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    try {
      if (window.matchMedia('(prefers-color-scheme: light)').matches) base.theme = 'light';
    } catch {
      /* ignore */
    }
  }
  const storage = getStorage();
  if (!storage && typeof window === 'undefined') return base;

  let fromLocal = null;
  if (storage) {
    try {
      fromLocal = parseStoredSettings(storage.getItem(KEY));
      if (!fromLocal) {
        for (const legacyKey of LEGACY_KEYS) {
          const candidate = parseStoredSettings(storage.getItem(legacyKey));
          if (candidate) {
            fromLocal = candidate;
            break;
          }
        }
      }
    } catch {
      fromLocal = null;
    }
  }
  const mirror = readMirror();
  const fromNative = mirror && mirror.settings ? { ...mirror.settings, savedAt: mirror.savedAt } : null;

  let chosen = null;
  let fallback = null;
  if (fromLocal && fromNative) {
    if (savedAtOf(fromLocal) >= savedAtOf(fromNative)) {
      chosen = fromLocal;
      fallback = fromNative;
    } else {
      chosen = fromNative;
      fallback = fromLocal;
    }
  } else {
    chosen = fromLocal || fromNative;
  }
  if (!chosen) return base;

  const merged = { ...base, ...chosen };
  // Si la copie gagnante n'a jamais été horodatée (savedAt === 0, ex. migration
  // de schéma ou stockage partiel), on préserve les clés non vides de l'autre copie.
  if (fallback && savedAtOf(chosen) === 0) {
    for (const k of SECRET_KEYS) {
      if ((!merged[k] || !String(merged[k]).trim()) && fallback[k] && String(fallback[k]).trim()) {
        merged[k] = fallback[k];
      }
    }
  }

  const clean = sanitizeSettings(merged);

  // Réparation : les deux copies partagent désormais le même contenu, donc un
  // futur repli de port ou un nettoyage WebView ne peut plus « perdre la clé ».
  // Comparaison par contenu (et non par identité d'objet) : sinon on réécrivait
  // le stockage à chaque démarrage.
  if (!sameSettings(fromLocal, fromNative)) {
    const stamp = savedAtOf(chosen) || Date.now();
    persistBoth(clean, stamp);
    clean.savedAt = stamp;
  }
  return clean;
}

/** Deux copies de réglages portent-elles exactement le même contenu ? */
function sameSettings(a, b) {
  if (!a || !b) return !a && !b;
  try {
    return JSON.stringify(a) === JSON.stringify(b);
  } catch {
    return false;
  }
}

export const EFFORTS = ['auto', 'none', 'low', 'medium', 'high', 'max'];
const AGENT_MODES = ['code', 'architect', 'debug', 'autonomous', 'fast'];
const THEMES = ['dark', 'light'];
const LANGS = ['fr', 'en'];

/** Migration douce des réglages v1 -> v2 sans perte de clés. */
export function migrateSettings(raw) {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return {};
  const migrated = { ...raw };
  const version = Number(migrated.schemaVersion) || 1;
  if (version < 2) {
    if (!migrated.aiApiKey && typeof migrated.apiKey === 'string') {
      migrated.aiApiKey = migrated.apiKey;
    }
    if (!migrated.githubToken && typeof migrated.token === 'string') {
      migrated.githubToken = migrated.token;
    }
    if (!migrated.bridgeUrl && typeof migrated.pcUrl === 'string') {
      migrated.bridgeUrl = migrated.pcUrl;
    }
    migrated.schemaVersion = CURRENT_SCHEMA_VERSION;
  }
  return migrated;
}

/** Never trust localStorage: a stringified "6" or a false enum breaks the shell. */
export function sanitizeSettings(input) {
  const migrated = migrateSettings(input);
  const s = { ...defaultSettings(), ...migrated };
  const str = (v) => (typeof v === 'string' ? v : v == null ? '' : String(v));
  const int = (v, fallback, min, max) => {
    const n = Math.round(Number(v));
    if (!Number.isFinite(n)) return fallback;
    return Math.min(max, Math.max(min, n));
  };
  const oneOf = (v, list, fallback) => (list.includes(v) ? v : fallback);
  return {
    schemaVersion: CURRENT_SCHEMA_VERSION,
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
    reasoningEffort: oneOf(s.reasoningEffort, EFFORTS, 'auto'),
    agentMode: oneOf(s.agentMode, AGENT_MODES, 'code'),
    aiProvider: oneOf(s.aiProvider, AI_PROVIDERS, 'gemini'),
    aiApiKey: str(s.aiApiKey).trim(),
    aiModel: str(s.aiModel).trim(),
    aiBaseUrl: str(s.aiBaseUrl).trim(),
    aiEnhance: s.aiEnhance !== false,
    updateRepo: str(s.updateRepo).trim() || 'MyMasha/mashflow',
    updateBranch: str(s.updateBranch).trim() || 'mobile',
    updatePrefix: str(s.updatePrefix).trim() || 'version-',
    autoCheckUpdates: s.autoCheckUpdates !== false,
    lastUpdateCheck: int(s.lastUpdateCheck, 0, 0, Number.MAX_SAFE_INTEGER),
    skippedUpdate: str(s.skippedUpdate).trim(),
    savedAt: int(s.savedAt, 0, 0, Number.MAX_SAFE_INTEGER),
    theme: oneOf(s.theme, THEMES, 'dark'),
    language: oneOf(s.language, LANGS, 'fr'),
    streamFps: int(s.streamFps, 6, 1, 20),
    streamQuality: int(s.streamQuality, 60, 10, 95),
    streamScale: int(s.streamScale, 70, 10, 100),
  };
}

/**
 * Persiste les réglages dans les deux magasins et renvoie l'objet horodaté.
 * `savedAt` sert d'arbitre au prochain démarrage (voir `loadSettings`).
 */
export function saveSettings(settings) {
  if (!settings || typeof settings !== 'object') return sanitizeSettings({});
  const stamp = Date.now();
  const clean = sanitizeSettings({ ...settings, savedAt: stamp });
  persistBoth(clean, stamp);
  return clean;
}

/* ------------------------------------------------- réglages : export/import --- */

/**
 * Réglages sérialisés pour survivre à un changement de téléphone.
 * `withSecrets: false` retire le jeton GitHub et la clé API.
 */
export function exportSettings(settings, { withSecrets = true } = {}) {
  const s = sanitizeSettings(settings || {});
  const out = { ...s };
  if (!withSecrets) {
    out.githubToken = '';
    out.aiApiKey = '';
    out.bridgeToken = '';
  }
  return JSON.stringify({ app: 'mashflow-mobile', kind: 'settings', exportedAt: new Date().toISOString(), settings: out }, null, 2);
}

/**
 * Lit un export (objet complet ou simple JSON de réglages) et renvoie les
 * réglages assainis, ou `null` si le texte n'est pas exploitable.
 */
export function importSettings(text) {
  if (!text || typeof text !== 'string') return null;
  let parsed = null;
  try {
    parsed = JSON.parse(text);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return null;
  const raw = parsed.settings && typeof parsed.settings === 'object' ? parsed.settings : parsed;
  const keys = Object.keys(raw);
  if (!keys.length) return null;
  // garde-fou : un JSON quelconque (réponse d'API, liste…) ne doit pas écraser
  // les réglages avec du bruit.
  const known = Object.keys(defaultSettings());
  if (!keys.some((k) => known.includes(k))) return null;
  return sanitizeSettings(raw);
}

/** Clé API de l'IA effectivement utilisable ('' si absente). */
export function aiKey(settings) {
  const s = settings || loadSettings();
  return String(s.aiApiKey || '').trim();
}

/** Base URL d'API pour le fournisseur courant (sans slash final). */
export function aiEndpoint(settings) {
  const s = settings || loadSettings();
  const custom = String(s.aiBaseUrl || '').trim();
  const base = custom || AI_ENDPOINTS[s.aiProvider] || '';
  return base.replace(/\/+$/, '');
}

/** Modèle utilisé pour le fournisseur courant. */
export function aiModelName(settings) {
  const s = settings || loadSettings();
  return String(s.aiModel || '').trim() || AI_DEFAULT_MODELS[s.aiProvider] || '';
}

export function patchSettings(patch) {
  const next = { ...loadSettings(), ...(patch || {}) };
  return saveSettings(next);
}

/* ---------------------------------------------------------------- prefs --- */

const RECENT_KEY = 'mashflow.mobile.recent.v1';

export function loadRecent() {
  const storage = getStorage();
  if (!storage) return [];
  try {
    const raw = storage.getItem(RECENT_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

export function getRecent(id) {
  if (!id) return null;
  return loadRecent().find((r) => r && r.id === id) || null;
}

export function pushRecent(entry) {
  const storage = getStorage();
  if (!storage || !entry || !entry.id) return null;
  const current = loadRecent();
  const prev = current.find((r) => r && r.id === entry.id) || {};
  const merged = { ...prev, ...entry };
  const list = current.filter((r) => r && r.id !== entry.id);
  list.unshift(merged);
  try {
    storage.setItem(RECENT_KEY, JSON.stringify(list.slice(0, 40)));
  } catch {
    /* ignore */
  }
  return merged;
}

export function updateRecent(id, patch) {
  const storage = getStorage();
  if (!storage || !id || !patch || typeof patch !== 'object') return null;
  const list = loadRecent();
  const idx = list.findIndex((r) => r && r.id === id);
  if (idx < 0) return null;
  list[idx] = { ...list[idx], ...patch };
  try {
    storage.setItem(RECENT_KEY, JSON.stringify(list.slice(0, 40)));
  } catch {
    /* ignore */
  }
  return list[idx];
}

export function removeRecent(id) {
  const storage = getStorage();
  if (!storage || !id) return false;
  const list = loadRecent();
  const next = list.filter((r) => r && r.id !== id);
  try {
    storage.setItem(RECENT_KEY, JSON.stringify(next));
  } catch {
    /* ignore */
  }
  return next.length !== list.length;
}

/* ------------------------------------------- file d'attente hors-ligne --- */

const OUTBOX_KEY = 'mashflow.mobile.outbox.v1';
const MAX_OUTBOX_ITEMS = 100;
let memoryOutbox = [];

/** Génère un identifiant d'idempotence unique (`X-Idempotency-Key`). */
export function generateIdempotencyKey() {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  return `idem-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

export function loadOutbox() {
  const storage = getStorage();
  if (!storage) return [...memoryOutbox];
  try {
    const raw = storage.getItem(OUTBOX_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [...memoryOutbox];
  }
}

function saveOutbox(list) {
  const clean = Array.isArray(list) ? list.slice(-MAX_OUTBOX_ITEMS) : [];
  memoryOutbox = [...clean];
  const storage = getStorage();
  if (!storage) return;
  try {
    storage.setItem(OUTBOX_KEY, JSON.stringify(clean));
  } catch {
    /* ignore */
  }
}

export function enqueueOutbox({ conversationId, text, submit = true, idempotencyKey } = {}) {
  const cleanText = String(text || '').trim();
  const convId = String(conversationId || '').trim();
  if (!convId || !cleanText) return null;
  const key = String(idempotencyKey || generateIdempotencyKey()).trim();
  const list = loadOutbox();
  const existing = list.find((item) => item && item.idempotencyKey === key);
  if (existing) return existing;
  const entry = {
    conversationId: convId,
    text: cleanText,
    submit: submit !== false,
    idempotencyKey: key,
    createdAt: Date.now(),
  };
  list.push(entry);
  saveOutbox(list);
  return entry;
}

export function removeOutboxItem(idempotencyKey) {
  const key = String(idempotencyKey || '').trim();
  if (!key) return false;
  const list = loadOutbox();
  const next = list.filter((item) => item && item.idempotencyKey !== key);
  saveOutbox(next);
  return next.length !== list.length;
}

export function clearOutbox() {
  saveOutbox([]);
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
  const storage = getStorage();
  if (!storage) return 'node';
  let id = '';
  try {
    id = storage.getItem(k) || '';
    if (!id) {
      id = `m-${Math.random().toString(36).slice(2, 10)}`;
      storage.setItem(k, id);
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
