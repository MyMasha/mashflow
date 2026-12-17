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
import { sha256Bytes } from './pc-client.js';

const GH_API = 'https://api.github.com';

/** Dépôt réel du projet — celui où l'APK et `version-X.Y.Z` sont publiés. */
export const DEFAULT_REPO = 'MyMasha/mashflow';

/** Version connue du bundle web Mobile (indépendante de la version PC Desktop, gardée en phase avec AndroidManifest). */
export const FALLBACK_VERSION = '1.0.18';

/** Version actuelle de l'application PC Desktop (séparée de la version Mobile). */
export const DESKTOP_VERSION = '1.0.0';

/** Intervalle minimum entre deux contrôles automatiques (24 h). */
export const AUTO_CHECK_INTERVAL = 24 * 60 * 60 * 1000;

/** Aucun jeton embarqué : utilise uniquement le jeton configuré par l'utilisateur ou les releases publiques. */
export function defaultUpdateToken() {
  return '';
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
  try {
    let res;
    try {
      res = await doFetch(url, { headers: authHeaders(token, accept), signal: ctrl ? ctrl.signal : undefined });
    } catch (err) {
      const aborted = err && (err.name === 'AbortError' || err.code === 20);
      throw Object.assign(new Error(aborted ? 'délai dépassé' : 'réseau injoignable'), { hint: 'network' });
    }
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
    try {
      return await res.json();
    } catch (err) {
      const aborted = err && (err.name === 'AbortError' || err.code === 20);
      if (aborted) {
        throw Object.assign(new Error('délai dépassé'), { hint: 'network' });
      }
      throw Object.assign(new Error('réponse JSON GitHub invalide'), { hint: 'repo', status: res.status });
    }
  } finally {
    if (timer) clearTimeout(timer);
  }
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
      if (hit && (hit.url || hit.browser_download_url)) {
        const fileName = hit.name || `MashFlow-Mobile-${wanted}.apk`;
        const sha256 =
          extractSha256(hit.digest || '', fileName) ||
          extractSha256((data && (data.body || data.name)) || '', fileName);
        const publicCdn = !token && hit.browser_download_url;
        return {
          url: publicCdn ? hit.browser_download_url : (hit.url || hit.browser_download_url),
          headers: publicCdn
            ? { Accept: 'application/octet-stream' }
            : { Accept: 'application/octet-stream', ...(token ? { Authorization: `Bearer ${token}` } : {}) },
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
  const digest = sha256Bytes(bytes);
  const computed = Array.from(digest)
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('');
  return { ok: computed === expected, computed, expected };
}

/**
 * Télécharge un asset/bundle de release et vérifie son empreinte SHA-256 via `verifySha256Hex`
 * lorsqu'un digest/checksum est fourni.
 */
export async function verifyReleaseAsset(asset, { fetchImpl, timeout = 20000 } = {}) {
  if (!asset || !asset.url) return { ok: false, reason: 'missing-asset' };
  const expected = extractSha256(asset.sha256 || asset.digest || '', asset.fileName || '');
  if (!expected) return { ok: true, skipped: true, reason: 'no-checksum' };
  const doFetch = fetchImpl || (typeof fetch === 'function' ? fetch : null);
  if (!doFetch) return { ok: false, reason: 'fetch-unavailable', expected };
  const ctrl = typeof AbortController !== 'undefined' ? new AbortController() : null;
  const timer = ctrl ? setTimeout(() => ctrl.abort(), timeout) : null;
  try {
    const res = await doFetch(asset.url, {
      headers: asset.headers || {},
      signal: ctrl ? ctrl.signal : undefined,
    });
    if (!res || !res.ok) {
      return { ok: false, reason: `http-${res ? res.status : 0}`, expected };
    }
    const buf = typeof res.arrayBuffer === 'function'
      ? new Uint8Array(await res.arrayBuffer())
      : new TextEncoder().encode(typeof res.text === 'function' ? await res.text() : '');
    return await verifySha256Hex(buf, expected);
  } catch (err) {
    const aborted = err && (err.name === 'AbortError' || err.code === 20);
    return { ok: false, reason: aborted ? 'timeout' : 'network-error', expected };
  } finally {
    if (timer) clearTimeout(timer);
  }
}

/**
 * #92 Mise à jour « Hot-Reload » du bundle JS/CSS (OTA instantanée) :
 * Vide les caches Service Worker obsolètes, vérifie la dernière version sur GitHub,
 * valide l'empreinte SHA-256 si un digest/checksum est présent dans la release ou le manifeste,
 * puis déclenche le rafraîchissement à chaud des assets web sans réinstaller l'APK.
 */
export async function hotReloadWebBundle(
  settings = {},
  { fetchImpl, reload = false, manifest = null, payload, timeout = 15000 } = {},
) {
  const token = String((settings && settings.githubToken) || '').trim();
  const check = await checkForUpdate({ ...settings, githubToken: token }, { fetchImpl, timeout }).catch(() => null);

  // Vérification SHA-256 si un manifeste/payload ou digest de release est disponible
  const manifestSha = extractSha256((manifest && (manifest.sha256 || manifest.digest)) || '', (manifest && manifest.fileName) || '');
  const releaseSha = extractSha256((check && check.apk && (check.apk.sha256 || check.apk.digest)) || '', (check && check.apk && check.apk.fileName) || '');
  const expectedSha = manifestSha || releaseSha;

  let verification = null;
  if (expectedSha && payload !== undefined) {
    verification = await verifySha256Hex(payload, expectedSha);
  } else if (manifest && manifest.url && expectedSha) {
    verification = await verifyReleaseAsset(
      {
        url: manifest.url,
        headers: manifest.headers || (token ? { Authorization: `Bearer ${token}` } : {}),
        sha256: expectedSha,
        fileName: manifest.fileName || '',
      },
      { fetchImpl, timeout },
    );
  }
  if (verification && !verification.ok) {
    return {
      ok: false,
      cacheCleared: 0,
      local: localVersion(),
      remote: (check && check.remote) || localVersion(),
      releaseNotes: (check && check.releaseNotes) || '',
      verification,
      error: 'vérification SHA-256 échouée',
    };
  }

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
  if (reload && typeof location !== 'undefined' && typeof location.reload === 'function') {
    location.reload();
  }
  return {
    ok: true,
    cacheCleared,
    local: localVersion(),
    remote: (check && check.remote) || localVersion(),
    releaseNotes: (check && check.releaseNotes) || '',
    ...(verification ? { verification } : {}),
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
