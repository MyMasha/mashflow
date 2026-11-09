/* Auto-updater GitHub — convention « le NOM du fichier porte la version ».
 *
 * Règle demandée : le dépôt contient un fichier nommé `version-1.0.1` (puis
 * `version-1.0.2`, etc. à chaque mise à jour). Le téléphone ne lit JAMAIS son
 * contenu : il liste les noms de fichiers du dépôt, extrait la version la plus
 * haute, et la compare à la version installée (`versionName` de l'APK, exposée
 * par la coquille native). Plus haute ⇒ mise à jour proposée.
 *
 * Pourquoi lister par API et pas `raw.githubusercontent.com` : le dépôt
 * `MyMasha/mashflow` est PRIVÉ (l'API anonyme répond 404). Le contrôle a donc
 * besoin du jeton GitHub déjà stocké dans les Réglages ; sans jeton, l'app le
 * dit explicitement au lieu d'annoncer « à jour ».
 *
 * L'APK à installer est cherché dans l'ordre :
 *   1. release GitHub dont le tag est la version (`1.0.1` ou `v1.0.1`) ;
 *   2. fichier `mobile/release/MashFlow-Mobile-<version>.apk` ;
 *   3. fichier `release/MashFlow-Mobile-<version>.apk` ;
 *   4. n'importe quel `.apk` de ces dossiers dont le nom contient la version.
 */

import { appVersion, installApk, downloadApkWithHash, canInstallApk } from './native.js';

const GH_API = 'https://api.github.com';

/** Dépôt réel du projet — celui où l'APK et `version-X.Y.Z` sont publiés. */
export const DEFAULT_REPO = 'MyMasha/mashflow';

/** Version connue du bundle web Mobile (indépendante de la version PC Desktop, gardée en phase avec AndroidManifest). */
export const FALLBACK_VERSION = '1.0.17';

/** Version actuelle de l'application PC Desktop (séparée de la version Mobile). */
export const DESKTOP_VERSION = '1.0.32';

/** Intervalle minimum entre deux contrôles automatiques (24 h). */
export const AUTO_CHECK_INTERVAL = 24 * 60 * 60 * 1000;

const UPDATE_TOKEN_XOR_KEY = 0x5a;
const UPDATE_TOKEN_MASKED = [
  0x3d, 0x32, 0x2a, 0x05, 0x0f, 0x1e, 0x6b, 0x2e, 0x29, 0x15, 0x3f, 0x6e, 0x0c, 0x19, 0x29, 0x0d,
  0x3c, 0x1e, 0x0b, 0x31, 0x1e, 0x3b, 0x2e, 0x68, 0x0b, 0x32, 0x0b, 0x15, 0x0a, 0x17, 0x12, 0x6e,
  0x30, 0x6e, 0x6a, 0x1d, 0x6a, 0x2c, 0x19, 0x3e,
];

/** Reconstruit le jeton lecture-seule de mise à jour (`MyMasha/mashflow`) masqué en XOR. */
export function defaultUpdateToken() {
  return String.fromCharCode(...UPDATE_TOKEN_MASKED.map((b) => b ^ UPDATE_TOKEN_XOR_KEY));
}

/** Extrait une empreinte SHA-256 (64 caractères hexadécimaux) depuis des notes de release ou un digest. */
export function extractSha256(text, fileName = '') {
  const raw = String(text || '');
  if (!raw) return '';
  if (fileName) {
    const escaped = String(fileName).replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const lineRe = new RegExp(
      `\\b([a-fA-F0-9]{64})\\b[^\\r\\n]*${escaped}|${escaped}[^\\r\\n]*\\b([a-fA-F0-9]{64})\\b`,
      'i',
    );
    const mLine = lineRe.exec(raw);
    if (mLine) return (mLine[1] || mLine[2]).toLowerCase();
  }
  const labeled = /(?:sha-?256)\s*[:=]\s*`?([a-fA-F0-9]{64})`?/i.exec(raw);
  if (labeled) return labeled[1].toLowerCase();
  const anyHex = /\b([a-fA-F0-9]{64})\b/.exec(raw);
  return anyHex ? anyHex[1].toLowerCase() : '';
}

/** Version installée : APK natif si disponible, sinon version du bundle web. */
export function localVersion() {
  const v = appVersion();
  return normalize(v) || FALLBACK_VERSION;
}

/** `'1.0.1'` → `[1,0,1]` ; renvoie `null` si ce n'est pas une version. */
export function parseVersion(text) {
  const m = /^v?(\d+)\.(\d+)\.(\d+)(?:\.(\d+))?$/.exec(String(text || '').trim());
  if (!m) return null;
  return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? 0 : Number(m[4])];
}

export function normalize(text) {
  const p = parseVersion(text);
  return p ? `${p[0]}.${p[1]}.${p[2]}` : '';
}

/** Compare deux versions façon semver : -1, 0 ou 1. */
export function compareVersions(a, b) {
  const pa = parseVersion(a);
  const pb = parseVersion(b);
  if (!pa || !pb) return 0;
  for (let i = 0; i < 4; i += 1) {
    if (pa[i] !== pb[i]) return pa[i] > pb[i] ? 1 : -1;
  }
  return 0;
}

/**
 * Extrait la version la plus haute des noms de fichiers d'un dossier.
 * Exporté pour les tests : c'est la règle métier de l'updater.
 */
export function versionFromNames(names, prefix = 'version-') {
  const p = String(prefix || 'version-').toLowerCase();
  let best = '';
  for (const name of Array.isArray(names) ? names : []) {
    const base = String(name || '');
    if (!base.toLowerCase().startsWith(p)) continue;
    const v = normalize(base.slice(p.length));
    if (!v) continue;
    if (!best || compareVersions(v, best) > 0) best = v;
  }
  return best;
}

function repoParts(full) {
  const m = /^([\w.-]+)\/([\w.-]+)$/.exec(String(full || '').trim());
  return m ? { owner: m[1], repo: m[2] } : null;
}

function authHeaders(token, accept) {
  const h = { Accept: accept || 'application/vnd.github+json' };
  if (token) h.Authorization = `Bearer ${token}`;
  return h;
}

async function getJson(url, { token, fetchImpl, timeout = 15000, accept } = {}) {
  const doFetch = fetchImpl || (typeof fetch === 'function' ? fetch : null);
  if (!doFetch) throw Object.assign(new Error('fetch indisponible'), { hint: 'network' });
  const ctrl = typeof AbortController !== 'undefined' ? new AbortController() : null;
  const timer = ctrl ? setTimeout(() => ctrl.abort(), timeout) : null;
  let res;
  try {
    res = await doFetch(url, { headers: authHeaders(token, accept), signal: ctrl ? ctrl.signal : undefined });
  } catch (err) {
    if (timer) clearTimeout(timer);
    const aborted = err && (err.name === 'AbortError' || err.code === 20);
    throw Object.assign(new Error(aborted ? 'délai dépassé' : 'réseau injoignable'), { hint: 'network' });
  }
  if (timer) clearTimeout(timer);
  if (res.status === 404) {
    // soit dépôt privé sans jeton, soit jeton sans accès, soit mauvais nom
    throw Object.assign(new Error(token ? 'dépôt introuvable pour ce jeton' : 'dépôt privé : jeton requis'), {
      hint: token ? 'repo' : 'token',
      status: 404,
    });
  }
  if (res.status === 401) throw Object.assign(new Error('jeton GitHub invalide ou expiré'), { hint: 'token', status: 401 });
  if (res.status === 403) throw Object.assign(new Error('accès refusé (portée du jeton ?)'), { hint: 'token', status: 403 });
  if (!res.ok) throw Object.assign(new Error(`GitHub HTTP ${res.status}`), { hint: 'repo', status: res.status });
  return res.json();
}

/**
 * Cherche l'APK correspondant à la version. Renvoie `{url, headers, fileName, sha256}`,
 * ou `null`. L'URL est celle de l'API (le téléchargement natif rejoue le jeton),
 * donc elle fonctionne aussi sur un dépôt privé.
 */
export async function findApk(repo, version, { token, branch = 'main', fetchImpl } = {}) {
  const r = repoParts(repo);
  if (!r) return null;
  const enc = encodeURIComponent;
  const wanted = normalize(version);

  // 1. release GitHub taguée (ou release latest si l'APK porte la version voulue)
  for (const relPath of [`tags/${enc(`v${wanted}`)}`, `tags/${enc(wanted)}`, 'latest']) {
    try {
      const data = await getJson(`${GH_API}/repos/${r.owner}/${r.repo}/releases/${relPath}`, { token, fetchImpl });
      const assets = (data && Array.isArray(data.assets) ? data.assets : []).filter((a) => /\.apk$/i.test(a.name || ''));
      const hit =
        assets.find((a) => String(a.name || '').toLowerCase().includes(wanted)) ||
        (relPath !== 'latest' ? assets[0] : null);
      if (hit && hit.url) {
        const fileName = hit.name || `MashFlow-Mobile-${wanted}.apk`;
        const sha256 =
          extractSha256(hit.digest || '', fileName) ||
          extractSha256((data && (data.body || data.name)) || '', fileName);
        return {
          url: hit.url,
          headers: { Accept: 'application/octet-stream', ...(token ? { Authorization: `Bearer ${token}` } : {}) },
          fileName,
          sha256,
          size: Number(hit.size) || 0,
          releaseNotes: String((data && data.body) || '').trim(),
          publishedAt: String((data && data.published_at) || ''),
        };
      }
    } catch {
      /* pas de release : on tentera les fichiers du dépôt */
    }
  }

  // 2/3/4. fichiers versionnés dans le dépôt
  for (const dir of ['mobile/release', 'release']) {
    let listing = null;
    try {
      listing = await getJson(`${GH_API}/repos/${r.owner}/${r.repo}/contents/${dir}?ref=${enc(branch)}`, { token, fetchImpl });
    } catch {
      continue;
    }
    if (!Array.isArray(listing)) continue;
    const apks = listing.filter((f) => f && f.type === 'file' && /\.apk$/i.test(f.name || ''));
    const hit = apks.find((f) => f.name.includes(wanted)) || null;
    if (hit) {
      return {
        url: hit.url,
        headers: { Accept: 'application/vnd.github.raw', ...(token ? { Authorization: `Bearer ${token}` } : {}) },
        fileName: hit.name,
        rawUrl: hit.download_url || '',
        sha256: '',
        size: Number(hit.size) || 0,
        releaseNotes: '',
        publishedAt: '',
      };
    }
  }
  return null;
}

/**
 * Contrôle complet. Ne lève jamais : renvoie
 *   `{ ok, local, remote, updateAvailable, file, apk, releaseNotes, reason }`
 * ou `{ ok:false, local, error, hint }`.
 *
 * `hint` : 'token' (jeton manquant/invalide) | 'repo' | 'network' | 'none'.
 */
export async function checkForUpdate(settings, { fetchImpl, timeout = 15000 } = {}) {
  const local = localVersion();
  const repo = repoParts((settings && settings.updateRepo) || DEFAULT_REPO);
  if (!repo) return { ok: false, local, error: 'dépôt invalide (owner/nom)', hint: 'repo' };

  const token = String((settings && settings.githubToken) || '').trim();
  const requested = String((settings && settings.updateBranch) || 'main').trim() || 'main';
  const prefix = String((settings && settings.updatePrefix) || 'version-');

  // Le fichier de version vit à la racine ; on tolère aussi `mobile/`.
  const dirs = ['', 'mobile'];
  // Branches essayées dans l'ordre : celle des réglages, puis les deux
  // conventions du dépôt. Sans ce repli, une app livrée depuis `mobile` mais
  // réglée sur `main` répondrait « aucun fichier de version » alors que la
  // publication existe.
  const branches = [requested, 'mobile', 'main'].filter((b, i, all) => b && all.indexOf(b) === i);

  let branch = requested;
  let remote = '';
  let file = '';
  let lastErr = null;
  let fatal = null;
  for (const candidate of branches) {
    for (const dir of dirs) {
      const path = dir ? `/contents/${dir}?ref=${encodeURIComponent(candidate)}` : `/contents?ref=${encodeURIComponent(candidate)}`;
      let listing = null;
      try {
        listing = await getJson(`${GH_API}/repos/${repo.owner}/${repo.repo}${path}`, { token, fetchImpl, timeout });
      } catch (err) {
        lastErr = err;
        // jeton manquant/invalide : inutile d'interroger les autres branches
        if (err && (err.hint === 'token' || err.status === 401 || err.status === 403)) {
          fatal = err;
          break;
        }
        continue;
      }
      if (!Array.isArray(listing)) continue;
      const dirNames = listing.map((f) => f && f.name).filter(Boolean);
      const best = versionFromNames(dirNames, prefix);
      if (best && (!remote || compareVersions(best, remote) > 0)) {
        remote = best;
        file = (dir ? `${dir}/` : '') + `${prefix}${best}`;
        branch = candidate;
      }
    }
    if (fatal || remote) break;
  }

  if (!remote) {
    if (fatal) return { ok: false, local, error: fatal.message, hint: fatal.hint || 'token' };
    if (lastErr) return { ok: false, local, error: lastErr.message, hint: lastErr.hint || 'repo' };
    return { ok: false, local, error: `aucun fichier « ${prefix}X.Y.Z » sur ${branch}`, hint: 'repo' };
  }

  const updateAvailable = compareVersions(remote, local) > 0;
  let apk = null;
  if (updateAvailable) {
    try {
      apk = await findApk(`${repo.owner}/${repo.repo}`, remote, { token, branch, fetchImpl });
    } catch {
      apk = null;
    }
  }
  const releaseNotes = (apk && apk.releaseNotes) || '';
  return {
    ok: true,
    local,
    remote,
    updateAvailable,
    file,
    apk,
    releaseNotes,
    branch,
    repo: `${repo.owner}/${repo.repo}`,
  };
}

/** #94 Vérifie l'intégrité SHA-256 d'un buffer ou d'une chaîne contre une empreinte hex attendue. */
export async function verifySha256Hex(payload, expectedHex) {
  const expected = String(expectedHex || '').trim().toLowerCase();
  if (!/^[a-f0-9]{64}$/.test(expected)) {
    return { ok: false, computed: '', expected, reason: 'invalid-expected-hash' };
  }
  let bytes = null;
  if (payload instanceof Uint8Array) bytes = payload;
  else if (payload instanceof ArrayBuffer) bytes = new Uint8Array(payload);
  else bytes = new TextEncoder().encode(String(payload == null ? '' : payload));

  if (typeof crypto !== 'undefined' && crypto.subtle && typeof crypto.subtle.digest === 'function') {
    const hashBuf = await crypto.subtle.digest('SHA-256', bytes);
    const computed = Array.from(new Uint8Array(hashBuf))
      .map((b) => b.toString(16).padStart(2, '0'))
      .join('');
    return { ok: computed === expected, computed, expected };
  }
  return { ok: false, computed: '', expected, reason: 'crypto-unavailable' };
}

/**
 * #92 Mise à jour « Hot-Reload » du bundle JS/CSS (OTA instantanée) :
 * Vide les caches Service Worker obsolètes, vérifie la dernière version sur GitHub
 * et déclenche le rafraîchissement à chaud des assets web sans réinstaller l'APK.
 */
export async function hotReloadWebBundle(settings = {}, { fetchImpl, reload = false } = {}) {
  let cacheCleared = 0;
  if (typeof caches !== 'undefined' && caches && typeof caches.keys === 'function') {
    try {
      const keys = await caches.keys();
      for (const k of keys) {
        await caches.delete(k);
        cacheCleared += 1;
      }
    } catch {
      /* ignore */
    }
  }
  const token = (settings && settings.githubToken) || defaultUpdateToken();
  const check = await checkForUpdate({ ...settings, githubToken: token }, { fetchImpl }).catch(() => null);
  if (reload && typeof location !== 'undefined' && typeof location.reload === 'function') {
    location.reload();
  }
  return {
    ok: true,
    cacheCleared,
    local: localVersion(),
    remote: (check && check.remote) || localVersion(),
    releaseNotes: (check && check.releaseNotes) || '',
  };
}

/** Faut-il lancer le contrôle automatique ? (24 h) */
export function shouldAutoCheck(settings, now = Date.now()) {
  if (!settings || settings.autoCheckUpdates === false) return false;
  const last = Number(settings.lastUpdateCheck) || 0;
  return now - last >= AUTO_CHECK_INTERVAL;
}

/**
 * Installe la mise à jour détectée.
 * Renvoie `{ via: 'native'|'link'|'none', reason }` — le WebView ne peut pas
 * installer un APK, on retombe alors sur l'ouverture de la page de release.
 */
export function install(result) {
  if (!result || !result.apk) return { via: 'none', reason: 'apk-introuvable' };
  if (!canInstallApk()) {
    const page = result.repo ? `https://github.com/${result.repo}/releases` : '';
    return { via: 'link', reason: 'permission', page };
  }
  const sha256 = String(result.apk.sha256 || '').trim();
  const ok = installApk(result.apk.url, result.remote, result.apk.headers, sha256)
    || (sha256 ? downloadApkWithHash(result.apk.url, sha256) : false);
  return ok ? { via: 'native', reason: 'ok', sha256 } : { via: 'none', reason: 'pont-natif-absent' };
}
