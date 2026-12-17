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
export const AI_PROVIDERS = ['gemini', 'openai', 'anthropic', 'deepseek', 'qwen', 'kimi', 'mimo', 'openrouter', 'custom'];

/** Endpoints par défaut — la clé API saisie sur le téléphone est utilisée ici. */
export const AI_ENDPOINTS = {
  gemini: 'https://generativelanguage.googleapis.com/v1beta',
  openai: 'https://api.openai.com/v1',
  anthropic: 'https://api.anthropic.com/v1',
  deepseek: 'https://api.deepseek.com/v1',
  qwen: 'https://dashscope-intl.aliyuncs.com/compatible-mode/v1',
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
  qwen: 'qwen4-max',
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
    githubOrgToken: '',
    githubRepo: '',             // owner/name
    githubBranch: 'main',
    favoriteRepos: ['MyMasha/mashflow'], // #70 multi-dépôts favoris rapides
    disabledExtensions: [],
    agentWorkflow: 'mashflow-agent.yml',
    agentEventType: 'mashflow-task',

    // --- clé API de l'IA (saisie sur le téléphone) ---
    aiProvider: 'gemini',       // gemini | openai | anthropic | custom
    aiApiKey: '',               // jamais journalisée, jamais envoyée au bridge
    aiModel: '',                // vide = modèle par défaut du fournisseur
    aiBaseUrl: '',              // vide = endpoint du fournisseur (custom: requis)
    aiEnhance: true,            // ✨ du composer : réécrit le prompt via l'IA

    // --- sécurité & confidentialité (#82, #83, #86, #100) ---
    secretRedaction: true,      // #82 masquage automatique des secrets avant envoi cloud
    localOnlyMode: false,       // #83 mode 100% local (Air-Gapped)
    appLockPin: '',             // #86 code PIN de verrouillage de l'application
    onboardingCompleted: false, // #100 guide de démarrage interactif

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

const SECRET_KEYS = ['aiApiKey', 'githubToken', 'githubOrgToken', 'bridgeToken', 'appLockPin'];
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
  const favList = Array.isArray(s.favoriteRepos)
    ? s.favoriteRepos.map((r) => str(r).trim()).filter((r) => /^[\w.-]+\/[\w.-]+$/.test(r))
    : ['MyMasha/mashflow'];
  const disabledExtList = Array.isArray(s.disabledExtensions)
    ? [...new Set(s.disabledExtensions.map((x) => str(x).trim()).filter(Boolean))].slice(0, 100)
    : [];
  return {
    schemaVersion: CURRENT_SCHEMA_VERSION,
    mode: oneOf(s.mode, [MODES.AUTO, MODES.PC, MODES.GITHUB], MODES.AUTO),
    bridgeUrl: str(s.bridgeUrl).trim(),
    bridgeToken: str(s.bridgeToken).trim(),
    autoConnect: s.autoConnect !== false,
    githubToken: str(s.githubToken).trim(),
    githubOrgToken: str(s.githubOrgToken).trim(),
    githubRepo: str(s.githubRepo).trim(),
    githubBranch: str(s.githubBranch).trim() || 'main',
    favoriteRepos: favList.length ? [...new Set(favList)].slice(0, 12) : ['MyMasha/mashflow'],
    disabledExtensions: disabledExtList,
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
    secretRedaction: s.secretRedaction !== false,
    localOnlyMode: Boolean(s.localOnlyMode),
    appLockPin: str(s.appLockPin).replace(/[^0-9]/g, '').slice(0, 8),
    onboardingCompleted: Boolean(s.onboardingCompleted),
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
 * `withSecrets: false` retire les jetons GitHub, la clé API, le jeton bridge et le code PIN.
 */
export function exportSettings(settings, { withSecrets = true } = {}) {
  const s = sanitizeSettings(settings || {});
  const out = { ...s };
  if (!withSecrets) {
    for (const k of SECRET_KEYS) {
      out[k] = '';
    }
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

/* ----------------------------------- #84 sauvegarde chiffrée (AES-GCM/PBKDF2) --- */

const BACKUP_PBKDF2_ITERATIONS = 600000;
const LEGACY_PBKDF2_ITERATIONS = 25000;

function bytesToB64(bytes) {
  let bin = '';
  for (let i = 0; i < bytes.length; i += 1) bin += String.fromCharCode(bytes[i]);
  if (typeof btoa === 'function') return btoa(bin);
  return Buffer.from(bytes).toString('base64');
}

function b64ToBytes(b64) {
  const clean = String(b64 || '').replace(/\s+/g, '');
  if (typeof atob === 'function') {
    const bin = atob(clean);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i += 1) out[i] = bin.charCodeAt(i);
    return out;
  }
  return new Uint8Array(Buffer.from(clean, 'base64'));
}

function requireWebCrypto() {
  if (
    typeof crypto === 'undefined' ||
    !crypto ||
    typeof crypto.getRandomValues !== 'function' ||
    !crypto.subtle ||
    typeof crypto.subtle.importKey !== 'function' ||
    typeof crypto.subtle.deriveKey !== 'function' ||
    typeof crypto.subtle.encrypt !== 'function' ||
    typeof crypto.subtle.decrypt !== 'function'
  ) {
    throw new Error(
      'Chiffrement WebCrypto indisponible dans ce contexte non sécurisé (crypto.subtle / getRandomValues requis en HTTPS ou localhost)',
    );
  }
  return crypto;
}

/**
 * #84 Exporte l'état complet (réglages + conversations récentes) chiffré par mot de passe.
 * Exige WebCrypto PBKDF2 (600 000 itérations) + AES-GCM 256 bits et un CSPRNG.
 */
export async function exportEncryptedBackup(settings, passphrase) {
  const pass = String(passphrase || '').trim();
  if (!pass) throw new Error('Mot de passe requis pour chiffrer la sauvegarde');
  const webCrypto = requireWebCrypto();
  const plainJson = JSON.stringify({
    app: 'mashflow-mobile',
    kind: 'encrypted-backup',
    version: 1,
    exportedAt: new Date().toISOString(),
    settings: sanitizeSettings(settings || loadSettings()),
    recent: loadRecent(),
  });
  const plainBytes = new TextEncoder().encode(plainJson);
  const salt = new Uint8Array(16);
  const iv = new Uint8Array(12);
  webCrypto.getRandomValues(salt);
  webCrypto.getRandomValues(iv);
  const baseKey = await webCrypto.subtle.importKey('raw', new TextEncoder().encode(pass), 'PBKDF2', false, ['deriveKey']);
  const aesKey = await webCrypto.subtle.deriveKey(
    { name: 'PBKDF2', salt, iterations: BACKUP_PBKDF2_ITERATIONS, hash: 'SHA-256' },
    baseKey,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt'],
  );
  const cipherBuf = await webCrypto.subtle.encrypt({ name: 'AES-GCM', iv }, aesKey, plainBytes);
  return JSON.stringify({
    app: 'mashflow-mobile',
    kind: 'encrypted-backup',
    alg: 'AES-GCM-PBKDF2',
    iterations: BACKUP_PBKDF2_ITERATIONS,
    salt: bytesToB64(salt),
    iv: bytesToB64(iv),
    ciphertext: bytesToB64(new Uint8Array(cipherBuf)),
  });
}

/**
 * #84 Déchiffre et valide une sauvegarde chiffrée créée par `exportEncryptedBackup`.
 */
export async function importEncryptedBackup(payloadText, passphrase) {
  const pass = String(passphrase || '').trim();
  if (!pass) throw new Error('Mot de passe requis');
  let env = null;
  try {
    env = JSON.parse(String(payloadText || ''));
  } catch {
    throw new Error('Format de sauvegarde chiffrée invalide');
  }
  if (!env || env.kind !== 'encrypted-backup' || !env.ciphertext) {
    throw new Error('Enveloppe de sauvegarde non reconnue');
  }
  if (env.alg !== 'AES-GCM-PBKDF2') {
    throw new Error('Algorithme de sauvegarde non sécurisé ou non pris en charge (AES-GCM-PBKDF2 requis)');
  }
  const webCrypto = requireWebCrypto();
  const iterations = env.iterations === undefined ? LEGACY_PBKDF2_ITERATIONS : Number(env.iterations);
  if (!Number.isInteger(iterations) || iterations < 10000 || iterations > 5000000) {
    throw new Error('Paramètre d’itérations PBKDF2 invalide');
  }
  let plainBytes = null;
  try {
    const salt = b64ToBytes(env.salt);
    const iv = b64ToBytes(env.iv);
    const cipher = b64ToBytes(env.ciphertext);
    const baseKey = await webCrypto.subtle.importKey('raw', new TextEncoder().encode(pass), 'PBKDF2', false, ['deriveKey']);
    const aesKey = await webCrypto.subtle.deriveKey(
      { name: 'PBKDF2', salt, iterations, hash: 'SHA-256' },
      baseKey,
      { name: 'AES-GCM', length: 256 },
      false,
      ['decrypt'],
    );
    const decBuf = await webCrypto.subtle.decrypt({ name: 'AES-GCM', iv }, aesKey, cipher);
    plainBytes = new Uint8Array(decBuf);
  } catch {
    throw new Error('Mot de passe incorrect ou sauvegarde altérée');
  }
  let decoded = null;
  try {
    decoded = JSON.parse(new TextDecoder().decode(plainBytes));
  } catch {
    throw new Error('Mot de passe incorrect');
  }
  if (!decoded || decoded.app !== 'mashflow-mobile' || !decoded.settings) {
    throw new Error('Mot de passe incorrect ou données invalides');
  }
  const cleanSettings = sanitizeSettings(decoded.settings);
  return {
    ...cleanSettings,
    settings: cleanSettings,
    recent: Array.isArray(decoded.recent) ? decoded.recent : [],
  };
}

/** #70 Bascule un dépôt dans la liste des dépôts favoris rapides. */
export function toggleFavoriteRepo(settings, repoFull) {
  const clean = String(repoFull || '').trim();
  if (!/^[\w.-]+\/[\w.-]+$/.test(clean)) return sanitizeSettings(settings || {});
  const cur = sanitizeSettings(settings || {});
  const list = Array.isArray(cur.favoriteRepos) ? [...cur.favoriteRepos] : [];
  const idx = list.indexOf(clean);
  if (idx >= 0) list.splice(idx, 1);
  else list.unshift(clean);
  return saveSettings({ ...cur, favoriteRepos: list.length ? list : ['MyMasha/mashflow'] });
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

/* ------------------------------------ #96 IndexedDB & historique massif --- */

const IDB_NAME = 'mashflow_mobile_db';
const IDB_STORE = 'conversations';
let memoryIdbStore = new Map();
let idbPromise = null;

function openIdb() {
  if (typeof indexedDB === 'undefined' || !indexedDB || typeof indexedDB.open !== 'function') {
    return Promise.resolve(null);
  }
  if (idbPromise) return idbPromise;
  idbPromise = new Promise((resolve) => {
    try {
      const req = indexedDB.open(IDB_NAME, 1);
      req.onupgradeneeded = () => {
        const db = req.result;
        if (db && !db.objectStoreNames.contains(IDB_STORE)) {
          db.createObjectStore(IDB_STORE, { keyPath: 'id' });
        }
      };
      req.onsuccess = () => {
        const db = req.result || null;
        if (!db) {
          idbPromise = null;
          resolve(null);
          return;
        }
        db.onclose = () => {
          idbPromise = null;
        };
        db.onversionchange = () => {
          try {
            db.close();
          } catch {
            /* ignore */
          }
          idbPromise = null;
        };
        resolve(db);
      };
      req.onerror = () => {
        idbPromise = null;
        resolve(null);
      };
    } catch {
      idbPromise = null;
      resolve(null);
    }
  });
  return idbPromise;
}

/** #96 Sauvegarde asynchrone d'une conversation dans IndexedDB (au-delà de la limite 5 Mo de localStorage). */
export async function idbSaveConversation(conv) {
  if (!conv || !conv.id) return false;
  const copy = { ...conv, updatedAt: conv.updatedAt || Date.now() };
  memoryIdbStore.set(copy.id, copy);
  const db = await openIdb();
  if (!db) return true;
  return new Promise((resolve) => {
    try {
      const tx = db.transaction(IDB_STORE, 'readwrite');
      tx.objectStore(IDB_STORE).put(copy);
      tx.oncomplete = () => resolve(true);
      tx.onerror = () => resolve(false);
    } catch {
      idbPromise = null;
      resolve(false);
    }
  });
}

/** #96 Charge toutes les conversations stockées dans IndexedDB (avec repli mémoire/localStorage). */
export async function idbLoadConversations() {
  const db = await openIdb();
  if (!db) {
    const fromLs = loadRecent();
    const merged = new Map();
    for (const item of fromLs) if (item && item.id) merged.set(item.id, item);
    for (const [k, v] of memoryIdbStore.entries()) merged.set(k, v);
    return [...merged.values()].sort((a, b) => (Number(b.updatedAt) || 0) - (Number(a.updatedAt) || 0));
  }
  return new Promise((resolve) => {
    try {
      const tx = db.transaction(IDB_STORE, 'readonly');
      const req = tx.objectStore(IDB_STORE).getAll();
      req.onsuccess = () => {
        const rows = Array.isArray(req.result) ? req.result : [];
        resolve(rows.sort((a, b) => (Number(b.updatedAt) || 0) - (Number(a.updatedAt) || 0)));
      };
      req.onerror = () => resolve(loadRecent());
    } catch {
      idbPromise = null;
      resolve(loadRecent());
    }
  });
}

/** #96 Supprime une conversation de IndexedDB. */
export async function idbDeleteConversation(id) {
  const cleanId = String(id || '').trim();
  if (!cleanId) return false;
  memoryIdbStore.delete(cleanId);
  const db = await openIdb();
  if (!db) return true;
  return new Promise((resolve) => {
    try {
      const tx = db.transaction(IDB_STORE, 'readwrite');
      tx.objectStore(IDB_STORE).delete(cleanId);
      tx.oncomplete = () => resolve(true);
      tx.onerror = () => resolve(false);
    } catch {
      idbPromise = null;
      resolve(false);
    }
  });
}

/* ---------------------------------------------------------------- prefs --- */

const RECENT_KEY = 'mashflow.mobile.recent.v1';

/** Extrait uniquement les métadonnées légères pour localStorage (sans copier `events` / `messages`). */
function toRecentMeta(entry) {
  if (!entry || typeof entry !== 'object') return null;
  const previewText =
    typeof entry.preview === 'string' && entry.preview
      ? entry.preview.slice(0, 200)
      : Array.isArray(entry.messages) && entry.messages.length
        ? String(
            entry.messages[entry.messages.length - 1]?.content ||
              entry.messages[entry.messages.length - 1]?.text ||
              '',
          ).slice(0, 200)
        : '';
  const meta = {
    id: entry.id,
    title: entry.title || '',
    updatedAt: entry.updatedAt || Date.now(),
    workingDir: entry.workingDir || '',
    status: entry.status || '',
    pinned: Boolean(entry.pinned),
    archived: Boolean(entry.archived),
    preview: previewText,
    model: entry.model || entry.llm_model || '',
  };
  if (entry.createdAt !== undefined) meta.createdAt = entry.createdAt;
  if (entry.source !== undefined) meta.source = entry.source;
  if (entry.llm_model !== undefined) meta.llm_model = entry.llm_model;
  if (entry.aiProvider !== undefined) meta.aiProvider = entry.aiProvider;
  if (entry.folder !== undefined) meta.folder = entry.folder;
  if (Array.isArray(entry.tags)) meta.tags = entry.tags;
  return meta;
}

export function loadRecent() {
  const storage = getStorage();
  if (!storage) return [...memoryIdbStore.values()];
  try {
    const raw = storage.getItem(RECENT_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    if (!Array.isArray(parsed)) return [];
    return parsed.map((r) => {
      if (r && r.id && memoryIdbStore.has(r.id)) {
        return { ...memoryIdbStore.get(r.id), ...r };
      }
      return r;
    });
  } catch {
    return [];
  }
}

export function getRecent(id) {
  if (!id) return null;
  return loadRecent().find((r) => r && r.id === id) || memoryIdbStore.get(id) || null;
}

export function pushRecent(entry) {
  if (!entry || !entry.id) return null;
  const current = loadRecent();
  const prev = current.find((r) => r && r.id === entry.id) || memoryIdbStore.get(entry.id) || {};
  const merged = { ...prev, ...entry };
  idbSaveConversation(merged).catch(() => {});
  const storage = getStorage();
  if (!storage) return merged;
  const list = current.filter((r) => r && r.id !== entry.id);
  list.unshift(merged);
  try {
    const lightweight = list.slice(0, 40).map(toRecentMeta).filter(Boolean);
    storage.setItem(RECENT_KEY, JSON.stringify(lightweight));
  } catch {
    /* localStorage plein : IndexedDB (#96) conserve l'intégralité */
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
  idbSaveConversation(list[idx]).catch(() => {});
  try {
    const lightweight = list.slice(0, 40).map(toRecentMeta).filter(Boolean);
    storage.setItem(RECENT_KEY, JSON.stringify(lightweight));
  } catch {
    /* ignore */
  }
  return list[idx];
}

export function removeRecent(id) {
  idbDeleteConversation(id).catch(() => {});
  const storage = getStorage();
  if (!storage || !id) return false;
  const list = loadRecent();
  const next = list.filter((r) => r && r.id !== id);
  try {
    storage.setItem(RECENT_KEY, JSON.stringify(next.map(toRecentMeta).filter(Boolean)));
  } catch {
    /* ignore */
  }
  return next.length !== list.length;
}

/* -------------------------- #89 Protection contre la perte de brouillon --- */

const DRAFT_PREFIX = 'mashflow.mobile.draft.';
const memoryDrafts = new Map();

export function saveDraft(convId, text) {
  const key = `${DRAFT_PREFIX}${String(convId || 'default').trim() || 'default'}`;
  const val = String(text == null ? '' : text);
  if (!val) {
    memoryDrafts.delete(key);
  } else {
    memoryDrafts.set(key, val);
  }
  const storage = getStorage();
  if (!storage) return val;
  try {
    if (!val) storage.removeItem(key);
    else storage.setItem(key, val);
  } catch {
    /* ignore */
  }
  return val;
}

export function loadDraft(convId) {
  const key = `${DRAFT_PREFIX}${String(convId || 'default').trim() || 'default'}`;
  const storage = getStorage();
  if (storage) {
    try {
      const val = storage.getItem(key);
      if (typeof val === 'string') return val;
    } catch {
      /* ignore */
    }
  }
  return memoryDrafts.get(key) || '';
}

export function clearDraft(convId) {
  return saveDraft(convId, '');
}

/* ------------------------------- #68 Pile de Stash Git local / mobile --- */

const STASH_KEY = 'mashflow.mobile.stash.v1';
let memoryStash = [];

export function loadStashStack() {
  const storage = getStorage();
  if (!storage) return [...memoryStash];
  try {
    const raw = storage.getItem(STASH_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [...memoryStash];
  }
}

export function pushStashItem({ repo = '', branch = 'main', path = '', content = '', message = '' } = {}) {
  const list = loadStashStack();
  const item = {
    id: `stash-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    repo: String(repo || ''),
    branch: String(branch || 'main'),
    path: String(path || ''),
    content: String(content || ''),
    message: String(message || `WIP on ${branch}: ${path || 'draft'}`),
    createdAt: Date.now(),
  };
  list.unshift(item);
  const trimmed = list.slice(0, 25);
  memoryStash = [...trimmed];
  const storage = getStorage();
  if (storage) {
    try {
      storage.setItem(STASH_KEY, JSON.stringify(trimmed));
    } catch {
      /* ignore */
    }
  }
  return item;
}

export function popStashItem() {
  const list = loadStashStack();
  if (!list.length) return null;
  const popped = list.shift();
  memoryStash = [...list];
  const storage = getStorage();
  if (storage) {
    try {
      storage.setItem(STASH_KEY, JSON.stringify(list));
    } catch {
      /* ignore */
    }
  }
  return popped;
}

/* --------------------- #90 Journal d'erreurs local consultable sur mobile --- */

const ERROR_LOG_KEY = 'mashflow.mobile.errlog.v1';
const MAX_ERROR_LOGS = 50;
let memoryErrorLogs = [];

export function logAppError(entry) {
  const rawMsg = typeof entry === 'string' ? entry : (entry && (entry.message || entry.error)) || 'Unknown error';
  // Redact obvious tokens from error log
  const safeMsg = String(rawMsg)
    .replace(/\b(sk-[A-Za-z0-9_-]{12,}|ghp_[A-Za-z0-9]{12,}|github_pat_[A-Za-z0-9_]{12,}|AIza[0-9A-Za-z_-]{20,})\b/g, '***REDACTED***')
    .slice(0, 400);
  const item = {
    id: `err-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    source: (entry && entry.source) || 'app',
    message: safeMsg,
    ts: (entry && entry.ts) || Date.now(),
  };
  const list = getErrorLogs();
  list.unshift(item);
  const trimmed = list.slice(0, MAX_ERROR_LOGS);
  memoryErrorLogs = [...trimmed];
  const storage = getStorage();
  if (storage) {
    try {
      storage.setItem(ERROR_LOG_KEY, JSON.stringify(trimmed));
    } catch {
      /* ignore */
    }
  }
  return item;
}

export function getErrorLogs() {
  const storage = getStorage();
  if (!storage) return [...memoryErrorLogs];
  try {
    const raw = storage.getItem(ERROR_LOG_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [...memoryErrorLogs];
  }
}

export function clearErrorLogs() {
  memoryErrorLogs = [];
  const storage = getStorage();
  if (storage) {
    try {
      storage.removeItem(ERROR_LOG_KEY);
    } catch {
      /* ignore */
    }
  }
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
