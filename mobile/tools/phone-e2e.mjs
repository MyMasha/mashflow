/**
 * Vérification END-TO-END des trois corrections, sur le téléphone réel, via le
 * protocole DevTools (CDP) du WebView :
 *
 *   1. la clé API de l'IA se saisit dans Réglages et survit à un effacement du
 *      `localStorage` + à un redémarrage complet de l'app (miroir natif) ;
 *   2. l'auto-update compare la version installée au NOM du fichier
 *      `version-X.Y.Z` du dépôt (jamais à son contenu) ;
 *   3. la version installée remonte bien du pont natif.
 *
 * Usage (l'app doit tourner avec le WebView debug) :
 *   powershell -File tools/phone-e2e.ps1            # fait tout (relance + forward)
 *   node tools/phone-e2e.mjs [endpoint]              # si le forward existe déjà
 *
 * Le script restaure la clé API d'origine à la fin : il ne laisse rien derrière.
 */

import { execFileSync } from 'node:child_process';

const endpoint = (process.argv[2] || 'http://127.0.0.1:9222').replace(/\/+$/, '');
const SERIAL = process.env.MASHFLOW_SERIAL || '54140DLAQ0023E';
const PKG = 'com.novatool.mashflow';
const TEST_KEY = 'AIzaE2E-selftest-0000';
const KEY_SELECTOR = 'input[placeholder^="AIza"]';

const results = [];
function check(name, ok, detail = '') {
  results.push({ name, ok: Boolean(ok), detail: String(detail ?? '') });
  console.log(`${ok ? 'OK  ' : 'FAIL'} ${name}${detail ? ` — ${detail}` : ''}`);
}
function skip(name, why) {
  results.push({ name, ok: true, detail: `ignoré (${why})` });
  console.log(`--   ${name} — ignoré (${why})`);
}

/* --------------------------------------------------------------- adb / CDP --- */

function adb(...args) {
  return execFileSync('adb', ['-s', SERIAL, ...args], { encoding: 'utf8' }).trim();
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function forward(pid) {
  try {
    adb('forward', '--remove', 'tcp:9222');
  } catch {
    /* pas de forward existant */
  }
  adb('forward', 'tcp:9222', `localabstract:webview_devtools_remote_${pid}`);
}

async function targets() {
  const res = await fetch(`${endpoint}/json/list`);
  if (!res.ok) throw new Error(`CDP /json/list -> ${res.status}`);
  return res.json();
}

function evaluate(wsUrl, expression, timeout = 25000) {
  return new Promise((resolve, reject) => {
    const socket = new WebSocket(wsUrl);
    const timer = setTimeout(() => {
      try {
        socket.close();
      } catch {
        /* ignore */
      }
      reject(new Error('timeout CDP'));
    }, timeout);

    socket.addEventListener('open', () => {
      socket.send(
        JSON.stringify({
          id: 1,
          method: 'Runtime.evaluate',
          params: { expression, returnByValue: true, awaitPromise: true, userGesture: true },
        }),
      );
    });
    socket.addEventListener('message', (event) => {
      let msg = null;
      try {
        msg = JSON.parse(event.data);
      } catch {
        return;
      }
      if (!msg || msg.id !== 1) return;
      clearTimeout(timer);
      try {
        socket.close();
      } catch {
        /* ignore */
      }
      if (msg.error) return reject(new Error(msg.error.message || 'erreur CDP'));
      const res = msg.result || {};
      if (res.exceptionDetails) {
        const d = res.exceptionDetails;
        return reject(new Error(d.exception?.description || d.text || 'exception dans la page'));
      }
      resolve(res.result ? res.result.value : null);
    });
    socket.addEventListener('error', () => {
      clearTimeout(timer);
      reject(new Error('WebSocket CDP en erreur'));
    });
  });
}

/** Attend qu'une page WebView exposée réponde, puis renvoie son URL WS. */
async function waitForPage(attempts = 40) {
  let last = '';
  for (let i = 0; i < attempts; i += 1) {
    try {
      const list = await targets();
      const page =
        list.find((t) => t.type === 'page' && /127\.0\.0\.1|localhost|mashflow/i.test(t.url || '')) ||
        list.find((t) => t.type === 'page');
      if (page && page.webSocketDebuggerUrl) return page.webSocketDebuggerUrl;
      last = 'aucune page';
    } catch (err) {
      last = err.message;
    }
    await sleep(500);
  }
  throw new Error(`WebView injoignable sur ${endpoint} (${last})`);
}

/** Petit utilitaire : enveloppe l'expression dans une fonction async. */
const run = (ws, body) => evaluate(ws, `(async () => { ${body} })()`);

/** Attend qu'une condition JS devienne vraie (le rendu est asynchrone). */
async function waitInPage(ws, expr, attempts = 30) {
  for (let i = 0; i < attempts; i += 1) {
    const ok = await run(ws, `return Boolean(${expr});`);
    if (ok) return true;
    await sleep(250);
  }
  return false;
}

/* ------------------------------------------------------------------- phases --- */

async function phaseVersion(ws) {
  const info = await run(
    ws,
    `const mod = await import('/js/lib/native.js');
     return { info: mod.info(), native: mod.isNative(), version: mod.appVersion() };`,
  );
  const version = info?.info?.versionName || '';
  check('pont natif présent', info?.native, info?.native ? 'MashFlowNative' : 'absent');
  check('version installée lisible', /^\d+\.\d+\.\d+$/.test(version), version || '(vide)');
  check('versionCode cohérent', Number(info?.info?.versionCode) > 0, String(info?.info?.versionCode ?? ''));
  return version;
}

async function phaseUpdater(ws, version) {
  const out = await run(
    ws,
    `const upd = await import('/js/lib/updater.js');

     // Un faux GitHub qui imite la VRAIE arborescence du dépôt :
     //   version-X.Y.Z à la racine        + APK dans mobile/release/
     // Seuls les NOMS de fichiers sont lus par l'app (jamais leur contenu).
     const entry = (name) => ({
       name,
       type: 'file',
       url: 'https://api.github.com/fake/' + name,
       download_url: 'https://raw.example/' + name,
     });
     const stub = (versionName) => async (url) => {
       if (url.includes('/releases/tags/')) throw Object.assign(new Error('404 release absente'), { status: 404 });
       let names = ['README.md'];
       if (url.includes('/contents/mobile/release')) names = ['MashFlow-Mobile-' + versionName + '.apk'];
       else if (url.includes('/contents/mobile')) names = [versionName];
       else names = ['README.md', versionName];
       return { ok: true, status: 200, json: async () => names.map(entry) };
     };
     const settings = {
       updateRepo: upd.DEFAULT_REPO, updateBranch: 'mobile', updatePrefix: 'version-', githubToken: 'x',
     };

     const newer = await upd.checkForUpdate(settings, { fetchImpl: stub('version-9.9.9') });
     const same  = await upd.checkForUpdate(settings, { fetchImpl: stub('version-' + upd.localVersion()) });
     const older = await upd.checkForUpdate(settings, { fetchImpl: stub('version-0.0.1') });
     const noVer = await upd.checkForUpdate(settings, { fetchImpl: async (url) => ({ ok: true, status: 200, json: async () => [entry('README.md')] }) });

     // Listing réel (sans corps de fichier) : l'APK doit être trouvé dans mobile/release
     const apkShape = newer && newer.apk ? Object.keys(newer.apk) : [];

     // le contenu du fichier n'est jamais lu : un listing sans corps suffit
     const parse = { a: upd.parseVersion('1.0.10'), b: upd.parseVersion('nope') };
     const cmp = upd.compareVersions ? { up: upd.compareVersions('1.0.2', '1.0.1'), eq: upd.compareVersions('1.0.1', '1.0.1'), down: upd.compareVersions('1.0.0', '1.0.1') } : null;

     // chemin réseau réel (dépôt privé, sans jeton) : doit renvoyer un hint explicite
     let live = null;
     try {
       live = await upd.checkForUpdate({ updateRepo: upd.DEFAULT_REPO, updateBranch: 'mobile', githubToken: '' }, { timeout: 12000 });
     } catch (err) { live = { ok: false, error: String(err && err.message), hint: err && err.hint }; }

     return { local: upd.localVersion(), fallback: upd.FALLBACK_VERSION, newer, same, older, noVer, apkShape, parse, cmp, live };`,
  );

  check('version locale = version APK', out.local === version, `${out.local} / APK ${version}`);
  check('FALLBACK_VERSION aligné sur le manifeste', out.fallback === version, `${out.fallback} / APK ${version}`);
  check(
    'version plus récente détectée (nom du fichier)',
    out.newer?.ok && out.newer.updateAvailable === true && out.newer.remote === '9.9.9',
    `remote=${out.newer?.remote} dispo=${out.newer?.updateAvailable}`,
  );
  check(
    'APK associé à la version publiée',
    Boolean(out.newer?.apk && /9\.9\.9/.test(out.newer.apk.fileName || out.newer.apk.name || '')),
    out.newer?.apk ? out.newer.apk.fileName || out.newer.apk.name : 'aucun',
  );
  check(
    'APK téléchargeable (URL + en-têtes)',
    Boolean(out.newer?.apk?.url) && Boolean(out.newer?.apk?.headers?.Accept),
    out.newer?.apk ? `${out.newer.apk.url} · Accept=${out.newer.apk.headers.Accept}` : 'aucun',
  );
  check(
    'même version → pas de mise à jour',
    out.same?.ok && out.same.updateAvailable === false,
    `remote=${out.same?.remote} dispo=${out.same?.updateAvailable}`,
  );
  check(
    'version plus ancienne → pas de rétrogradation',
    out.older?.ok && out.older.updateAvailable === false,
    `remote=${out.older?.remote} dispo=${out.older?.updateAvailable}`,
  );
  check(
    'aucun fichier de version → message explicite',
    out.noVer?.ok === false && /aucun fichier/.test(out.noVer?.error || ''),
    out.noVer?.error || '',
  );
  check('parseVersion gère 1.0.10', Array.isArray(out.parse?.a) && out.parse.a[2] === 10, JSON.stringify(out.parse?.a));
  check('parseVersion rejette le bruit', out.parse?.b === null, String(out.parse?.b));
  if (out.cmp) {
    check(
      'compareVersions ordonne correctement',
      out.cmp.up > 0 && out.cmp.eq === 0 && out.cmp.down < 0,
      JSON.stringify(out.cmp),
    );
  }
  // dépôt privé : sans jeton l'app doit DIRE pourquoi, jamais « à jour »
  const liveOk =
    out.live?.ok === false && ['token', 'repo', 'network'].includes(out.live.hint) && out.live.updateAvailable !== false;
  check('dépôt privé sans jeton → erreur explicite', liveOk, `hint=${out.live?.hint} err=${out.live?.error || ''}`);
}

async function phaseSettingsUi(ws) {
  await run(ws, `location.hash = '#/settings'; return true;`);
  const ready = await waitInPage(ws, `document.querySelector('${KEY_SELECTOR}') !== null`);
  check('écran Réglages rendu', ready);
  if (!ready) return {};

  const ui = await run(
    ws,
    `const el = document.querySelector('${KEY_SELECTOR}');
     const labels = [...document.querySelectorAll('.field__label')].map((n) => n.textContent.trim());
     const buttons = [...document.querySelectorAll('button')].map((n) => n.textContent.trim());
     const providerSelect = [...document.querySelectorAll('select')].find(
       (n) => [...n.options].some((o) => o.value === 'gemini'),
     );
     const wrap = el ? (el.closest('.field') || el.parentElement) : null;
     return {
       type: el ? el.type : '',
       placeholder: el ? el.placeholder : '',
       autocomplete: el ? el.getAttribute('autocomplete') : '',
       sectionLabels: labels,
       buttons,
       providers: providerSelect ? [...providerSelect.options].map((o) => o.value) : null,
       parent: wrap ? wrap.textContent.slice(0, 200) : '',
     };`,
  );

  check('champ clé API présent', Boolean(ui.type), `type=${ui.type} placeholder=${ui.placeholder}`);
  check('clé masquée par défaut', ui.type === 'password', ui.type);
  check('clavier sans correcteur (autocomplete off)', ui.autocomplete === 'off', ui.autocomplete);
  const providers = ui.providers || [];
  check(
    'choix du fournisseur IA exposé',
    ['gemini', 'openai', 'anthropic', 'custom'].every((p) => providers.includes(p)),
    providers.join(','),
  );
  check(
    'bouton de test de la clé',
    (ui.buttons || []).some((b) => /test|vérifier|verifier/i.test(b)),
    (ui.buttons || []).slice(0, 8).join(' | '),
  );
  return ui;
}

async function phaseKeyPersist(ws) {
  const written = await run(
    ws,
    `const node = document.querySelector('${KEY_SELECTOR}');
     if (!node) return { ok: false, why: 'champ absent' };
     node.value = '${TEST_KEY}';
     node.dispatchEvent(new Event('change', { bubbles: true }));
     await new Promise((r) => setTimeout(r, 700));
     const native = (await import('/js/lib/native.js')).bridge();
     const mirror = native && native.readSettings ? native.readSettings() : '';
     const lsKey = Object.keys(localStorage).find((k) => /settings|mashflow/i.test(k));
     const ls = lsKey ? localStorage.getItem(lsKey) : '';
     const { app } = await import('/js/main.js');
     return {
       ok: true,
       inMemory: app.settings.aiApiKey,
       inLocalStorage: ls.includes('${TEST_KEY}'),
       inMirror: mirror.includes('${TEST_KEY}'),
       mirrorLength: mirror.length,
       lsKey: lsKey || '',
     };`,
  );

  check('clé prise en compte sans reconstruire l\'écran', written.ok, written.why || '');
  check('clé en mémoire', written.inMemory === TEST_KEY, written.inMemory === TEST_KEY ? 'ok' : 'absente');
  check('clé dans le localStorage', written.inLocalStorage, written.lsKey || 'clé inconnue');
  check('clé dans le miroir natif', written.inMirror, `${written.mirrorLength} octets`);
}

async function phaseSurviveWipe(ws) {
  // Simule ce qui arrive lors d'une mise à jour d'APK : nouveau port → nouvelle
  // origine → localStorage vide. Le miroir natif doit restaurer la clé.
  await run(ws, `localStorage.clear(); location.reload(); return true;`);
  await sleep(1200);
  const ready = await waitInPage(ws, `document.querySelector('#tabbar, #screen') !== null`);
  check('app rechargée après effacement du localStorage', ready);
  const after = await run(
    ws,
    `const { app } = await import('/js/main.js');
     const node = document.querySelector('${KEY_SELECTOR}');
     return { key: app.settings.aiApiKey, field: node ? node.value : null, stored: localStorage.length };`,
  );
  check('clé restaurée par le miroir natif', after.key === TEST_KEY, after.key === TEST_KEY ? 'ok' : `« ${after.key} »`);

  await run(ws, `location.hash = '#/settings'; return true;`);
  await waitInPage(ws, `document.querySelector('${KEY_SELECTOR}') !== null`);
  const ui = await run(ws, `const n = document.querySelector('${KEY_SELECTOR}'); return n ? n.value : null;`);
  check('champ pré-rempli après restauration', ui === TEST_KEY, ui === TEST_KEY ? 'ok' : `« ${ui} »`);
}

async function phaseRestart() {
  adb('shell', 'am', 'force-stop', PKG);
  await sleep(800);
  adb('shell', 'am', 'start', '--ez', 'webview_debug', 'true', '-n', `${PKG}/.MainActivity`);
  await sleep(2500);
  const pid = adb('shell', 'pidof', PKG).replace(/\s+/g, '');
  if (!pid) throw new Error('app non redémarrée');
  forward(pid);
  const ws = await waitForPage();
  const ready = await waitInPage(ws, `document.querySelector('#tabbar, #screen') !== null`);
  check('app relancée à froid', ready);

  await run(ws, `location.hash = '#/settings'; return true;`);
  await waitInPage(ws, `document.querySelector('${KEY_SELECTOR}') !== null`);
  const after = await run(
    ws,
    `const { app } = await import('/js/main.js');
     const node = document.querySelector('${KEY_SELECTOR}');
     const native = (await import('/js/lib/native.js')).bridge();
     return { key: app.settings.aiApiKey, field: node ? node.value : null, mirror: native.readSettings().includes('${TEST_KEY}') };`,
  );
  check('clé survivante après redémarrage de l\'app', after.key === TEST_KEY, after.key === TEST_KEY ? 'ok' : `« ${after.key} »`);
  check('champ affiché avec la clé', after.field === TEST_KEY, after.field === TEST_KEY ? 'ok' : `« ${after.field} »`);
  check('miroir natif toujours porteur', after.mirror);
  return ws;
}

async function phaseCleanup(ws, restoreKey) {
  const res = await run(
    ws,
    `const { app } = await import('/js/main.js');
     const node = document.querySelector('${KEY_SELECTOR}');
     app.setSettings({ aiApiKey: ${JSON.stringify(restoreKey || '')} }, { silent: true, rerender: 'route' });
     await new Promise((r) => setTimeout(r, 500));
     const native = (await import('/js/lib/native.js')).bridge();
     return { key: app.settings.aiApiKey, mirror: native.readSettings().includes(${JSON.stringify(TEST_KEY)}) };`,
  );
  check('clé de test retirée (état rendu)', res.key === (restoreKey || ''), `« ${res.key} »`);
  check('aucune trace de la clé de test dans le miroir', !res.mirror);
}

/* --------------------------------------------------------------------- main --- */

(async () => {
  console.log(`MashFlow Mobile — vérification end-to-end sur ${SERIAL}\n`);
  const pid = adb('shell', 'pidof', PKG).replace(/\s+/g, '');
  if (!pid) throw new Error(`app non démarrée (${PKG}) — lancer tools/phone-e2e.ps1`);
  forward(pid);

  let ws = await waitForPage();

  // clé d'origine, pour restauration en fin de test
  const before = await run(ws, `const { app } = await import('/js/main.js'); return app.settings.aiApiKey || '';`);

  const version = await phaseVersion(ws);
  await phaseUpdater(ws, version);
  await phaseSettingsUi(ws);
  await phaseKeyPersist(ws);
  await phaseSurviveWipe(ws);
  ws = await phaseRestart();
  await phaseCleanup(ws, before);

  const failed = results.filter((r) => !r.ok);
  console.log('\n' + '-'.repeat(64));
  if (failed.length) {
    console.log(`${failed.length} contrôle(s) en échec sur ${results.length}`);
    process.exitCode = 1;
  } else {
    console.log(`TOUT EST VERT — ${results.length} contrôles`);
  }
})().catch((err) => {
  console.error(`\n✖ ${err.message}`);
  process.exitCode = 1;
});
