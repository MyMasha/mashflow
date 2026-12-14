/* Pont natif de la coquille Android (`MashFlowNative` dans MainActivity.java).
 *
 * Pourquoi ce fichier existe — trois douleurs constatées sur le téléphone :
 *
 *   1. PERTE DES RÉGLAGES ENTRE DEUX VERSIONS. Tout vivait dans le
 *      `localStorage` du WebView, qui est indexé par ORIGINE. Or l'app est
 *      servie par un serveur loopback : si le port 47821 est occupé au
 *      démarrage, la coquille bascule sur 47822-47825 et l'origine change —
 *      donc le `localStorage` est vide, jeton GitHub et clé API compris. Un
 *      « effacer les données » d'Android ou une WebView réinitialisée produit
 *      le même effet. Le miroir natif (SharedPreferences + fichier JSON dans
 *      `getFilesDir()`) n'est, lui, lié ni à l'origine ni au WebView : il
 *      survit aux mises à jour de l'APK, au changement de port et au nettoyage
 *      du cache WebView.
 *
 *   2. PAS DE CLÉ API IA. La clé doit pouvoir être saisie et conservée hors du
 *      `localStorage` (voir 1) — c'est ce même miroir qui la porte.
 *
 *   3. MISE À JOUR SANS STORE. Installer un APK demande une Intent système :
 *      impossible depuis le WebView, d'où `installApk(url, version)`, qui
 *      télécharge puis ouvre l'installeur.
 *
 * Règle d'or : TOUT est facultatif. Sur le web (PWA servie par bridge.py) il
 * n'y a pas de pont natif ; chaque fonction retombe alors proprement sur un
 * `localStorage`/`navigator.clipboard` ou sur un no-op. Aucun test node ne doit
 * avoir besoin d'Android.
 */

const NATIVE_GLOBAL = 'MashFlowNative';

/** Nom d'événement émis par la coquille pendant un téléchargement d'APK. */
export const UPDATE_EVENT = 'mashflow:update';
export const NETWORK_EVENT = 'mashflow:network-changed';

/** Le pont natif, ou `null` (web, jsdom, node). */
export function bridge() {
  try {
    if (typeof window === 'undefined') return null;
    const b = window[NATIVE_GLOBAL];
    return b && typeof b === 'object' ? b : null;
  } catch {
    return null;
  }
}

export function isNative() {
  return bridge() !== null;
}

function call(name, ...args) {
  const b = bridge();
  if (!b || typeof b[name] !== 'function') return null;
  try {
    return b[name](...args);
  } catch {
    return null;
  }
}

/* ------------------------------------------------------------- app info --- */

/**
 * Identité de l'APK installé : `{ versionName, versionCode, packageName, sdk,
 * device }`. `null` sur le web.
 *
 * C'est la SEULE source de vérité pour « quelle version est installée » :
 * `build-apk.ps1` écrit `android:versionName` dans le manifeste, et
 * l'auto-updater compare ce numéro au nom du fichier `version-X.Y.Z` du dépôt.
 */
export function info() {
  const raw = call('info');
  if (!raw || typeof raw !== 'string') return null;
  try {
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === 'object' ? parsed : null;
  } catch {
    return null;
  }
}

/** `versionName` de l'APK ('' sur le web). */
export function appVersion() {
  const i = info();
  return i && typeof i.versionName === 'string' ? i.versionName : '';
}

/* ---------------------------------------------------- miroir des réglages --- */

/**
 * Réglages écrits par le pont natif : `{ savedAt: number, settings: object }`,
 * ou `null`. Utilisé par `state.js` pour arbitrer entre `localStorage` et le
 * miroir (le plus récent gagne).
 */
export function readMirror() {
  const raw = call('readSettings');
  if (!raw || typeof raw !== 'string') return null;
  let parsed = null;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return null;
  const savedAt = Math.round(Number(parsed.savedAt));
  const settings = parsed.settings;
  if (!settings || typeof settings !== 'object' || Array.isArray(settings)) return null;
  return { savedAt: Number.isFinite(savedAt) ? savedAt : 0, settings };
}

/** Écrit le miroir natif. `false` s'il n'y a pas de pont (web) ou en cas d'échec. */
export function writeMirror(settings, savedAt = Date.now()) {
  const b = bridge();
  if (!b || typeof b.writeSettings !== 'function' || !settings) return false;
  try {
    b.writeSettings(JSON.stringify({ savedAt, settings }));
    return true;
  } catch {
    return false;
  }
}

export function clearMirror() {
  return call('clearSettings') !== null;
}

/* ---------------------------------------------------------- presse-papiers --- */

/** Copie via Android (fiable même sans focus) puis `navigator.clipboard`. */
export function copyText(text) {
  const value = String(text == null ? '' : text);
  if (!value) return false;
  if (call('copyText', value) !== null) return true;
  try {
    if (typeof navigator !== 'undefined' && navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(value).catch(() => {});
      return true;
    }
  } catch {
    /* pas de presse-papiers : l'utilisateur copie à la main */
  }
  return false;
}

/** Colle : Android d'abord, `navigator.clipboard` ensuite, sinon ''. */
export function readClipboardText() {
  const raw = call('readText');
  if (typeof raw === 'string') return raw;
  return '';
}

/* -------------------------------------------------------------- mises à jour --- */

/** L'utilisateur a-t-il autorisé « installer des applications inconnues » ? */
export function canInstallApk() {
  const v = call('canInstallApk');
  // Sans pont on ne peut pas installer : c'est une PWA dans un navigateur.
  if (v === null || v === undefined) return false;
  return v === true || v === 'true';
}

/** Ouvre l'écran système « Installer des applications inconnues ». */
export function openInstallPermission() {
  return call('openInstallPermission') !== null;
}

/**
 * Télécharge l'APK avec vérification SHA-256 optionnelle si disponible dans NativeBridge.
 */
export function downloadApkWithHash(url, expectedSha256 = '') {
  const b = bridge();
  if (!b || !url) return false;
  const cleanUrl = String(url);
  const cleanSha = String(expectedSha256 || '').trim().toLowerCase();
  try {
    if (typeof b.downloadApkWithHash === 'function') {
      b.downloadApkWithHash(cleanUrl, cleanSha);
      return true;
    }
    if (typeof b.downloadApk === 'function') {
      b.downloadApk(cleanUrl);
      return true;
    }
    if (typeof b.installApk === 'function') {
      b.installApk(cleanUrl, '', '');
      return true;
    }
    return false;
  } catch {
    return false;
  }
}

/**
 * Télécharge l'APK puis ouvre l'installeur Android. La progression arrive par
 * l'événement `mashflow:update` sur `window` :
 *   { phase: 'download'|'ready'|'error', percent: 0-100, message, version }
 */
export function installApk(url, version = '', headers = null, expectedSha256 = '') {
  const b = bridge();
  if (!b || !url) return false;
  try {
    // Les en-têtes sont nécessaires pour un dépôt privé : le téléchargement
    // natif rejoue le jeton GitHub, le WebView n'a pas le droit d'écrire un APK.
    const hdrs = headers && typeof headers === 'object' ? headers : null;
    const hdrsJson = hdrs ? JSON.stringify(hdrs) : '';
    const cleanSha = String(expectedSha256 || '').trim().toLowerCase();
    if (cleanSha && typeof b.installApkWithHash === 'function') {
      b.installApkWithHash(String(url), String(version || ''), hdrsJson, cleanSha);
      return true;
    }
    if (cleanSha && typeof b.downloadApkWithHash === 'function' && !hdrsJson && !version) {
      b.downloadApkWithHash(String(url), cleanSha);
      return true;
    }
    if (typeof b.installApk === 'function') {
      b.installApk(String(url), String(version || ''), hdrsJson);
      return true;
    }
    if (typeof b.downloadApkWithHash === 'function') {
      b.downloadApkWithHash(String(url), cleanSha);
      return true;
    }
    if (typeof b.downloadApk === 'function') {
      b.downloadApk(String(url));
      return true;
    }
    return false;
  } catch {
    return false;
  }
}

/** Acquiert ou relâche le WakeLock natif (max 10 min) pendant un tour d'agent. */
export function setAgentRunning(running) {
  return call('setAgentRunning', Boolean(running)) !== null;
}

/** Récupère les logs de diagnostic WebView depuis le tampon circulaire natif. */
export function getDiagnosticLogs() {
  const raw = call('getDiagnosticLogs');
  return typeof raw === 'string' ? raw : '';
}

/** Vide le tampon circulaire de logs de diagnostic WebView. */
export function clearDiagnosticLogs() {
  return call('clearDiagnosticLogs') !== null;
}

/** S'abonne aux transitions réseau natives (`mashflow:network-changed`) et navigateur (`online`/`offline`). */
export function onNetworkChanged(handler) {
  if (typeof window === 'undefined' || typeof handler !== 'function') return () => {};
  const onNative = (event) => {
    const detail = (event && event.detail) || {};
    handler({ online: detail.online !== false });
  };
  const onOnline = () => handler({ online: true });
  const onOffline = () => handler({ online: false });
  window.addEventListener(NETWORK_EVENT, onNative);
  window.addEventListener('online', onOnline);
  window.addEventListener('offline', onOffline);
  return () => {
    window.removeEventListener(NETWORK_EVENT, onNative);
    window.removeEventListener('online', onOnline);
    window.removeEventListener('offline', onOffline);
  };
}

/**
 * S'abonne aux événements d'installation. Renvoie la fonction de désabonnement.
 * Sur le web il n'y a jamais d'événement : l'abonnement est inerte.
 */
export function onUpdateEvent(handler) {
  if (typeof window === 'undefined' || typeof handler !== 'function') return () => {};
  // `addEventListener` remet l'ÉVÉNEMENT, pas le payload : sans ce déballage le
  // handler recevait un CustomEvent ({isTrusted:false}) et lisait donc toujours
  // `undefined` — l'erreur native passait pour une progression à 0 %.
  const listener = (event) => handler((event && event.detail) || {});
  window.addEventListener(UPDATE_EVENT, listener);
  return () => window.removeEventListener(UPDATE_EVENT, listener);
}

/** Redémarre l'app (après un import de réglages ou une mise à jour). */
export function restartApp(delayMs = 250) {
  return call('restartApp', Math.max(0, Math.round(Number(delayMs) || 0))) !== null;
}

/** Ouvre une URL externe via l'Intent Android (`MashFlowNative.openExternalUrl`) ou `window.open` sur le web. */
export function openExternalUrl(url) {
  const clean = String(url || '').trim();
  if (!clean || !/^https?:\/\//i.test(clean)) return false;
  try {
    const parsed = new URL(clean);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return false;
  } catch {
    return false;
  }
  const nativeRes = call('openExternalUrl', clean);
  if (nativeRes === true || nativeRes === 'true') return true;
  if (typeof window !== 'undefined' && typeof window.open === 'function') {
    window.open(clean, '_blank', 'noopener');
    return true;
  }
  return false;
}

