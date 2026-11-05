/**
 * Vérifie le rendu réel de l'app MashFlow dans le WebView du téléphone, via le
 * protocole DevTools (CDP) exposé par le WebView debug.
 *
 *   adb forward tcp:9222 localabstract:webview_devtools_remote_<pid>
 *   node tools/phone-dom-check.mjs [http://127.0.0.1:9222]
 *
 * Affiche l'URL chargée, le titre, et l'état du DOM (onglets, composer, mode,
 * couleur de fond, erreurs JS). Sort en code 1 si le rendu n'est pas conforme.
 */

const endpoint = process.argv[2] || 'http://127.0.0.1:9222';

const EXPRESSION = `JSON.stringify({
  url: location.href,
  title: document.title,
  readyState: document.readyState,
  lang: document.documentElement.lang,
  theme: document.documentElement.getAttribute('data-theme'),
  bg: getComputedStyle(document.body).backgroundColor,
  tabs: document.querySelectorAll('#tabbar .tabbar__item').length,
  tabLabels: [...document.querySelectorAll('#tabbar .tabbar__item')].map(n => n.textContent.trim()),
  drawerRows: document.querySelectorAll('#drawer-body .navrow').length,
  homeComposer: !!document.querySelector('#screen .composer textarea'),
  homeHeading: (document.querySelector('#screen .home__hello h1') || {}).textContent || '',
  brand: (document.querySelector('#bar-brand') || {}).textContent || '',
  tokensGold: getComputedStyle(document.documentElement).getPropertyValue('--primary').trim(),
  tokensBg: getComputedStyle(document.documentElement).getPropertyValue('--background').trim(),
  shell: getComputedStyle(document.documentElement).getPropertyValue('--sidebar-w').trim(),
  appModule: typeof window.__mashflow !== 'undefined' || !!document.querySelector('#tabbar'),
  sw: !!(navigator.serviceWorker && navigator.serviceWorker.controller),
  errors: window.__mashflowErrors || []
})`;

async function listTargets() {
  const res = await fetch(`${endpoint}/json/list`);
  if (!res.ok) throw new Error(`CDP /json/list -> ${res.status}`);
  return res.json();
}

function evaluate(wsUrl, expression) {
  return new Promise((resolve, reject) => {
    const socket = new WebSocket(wsUrl);
    const timer = setTimeout(() => {
      try {
        socket.close();
      } catch {}
      reject(new Error('timeout CDP'));
    }, 15000);

    socket.addEventListener('open', () => {
      socket.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression, returnByValue: true, awaitPromise: true } }));
    });
    socket.addEventListener('message', (event) => {
      const msg = JSON.parse(String(event.data));
      if (msg.id !== 1) return;
      clearTimeout(timer);
      socket.close();
      if (msg.error) return reject(new Error(JSON.stringify(msg.error)));
      resolve(msg.result);
    });
    socket.addEventListener('error', (err) => {
      clearTimeout(timer);
      reject(new Error(`websocket: ${err.message || 'erreur'}`));
    });
  });
}

try {
  const targets = await listTargets();
  const page = targets.find((t) => (t.type === 'page' && /127\.0\.0\.1|localhost|mashflow/i.test(t.url || ''))) || targets[0];
  if (!page) throw new Error('aucune page WebView exposée');

  const result = await evaluate(page.webSocketDebuggerUrl, EXPRESSION);
  const raw = result && result.result && result.result.value;
  if (!raw) throw new Error(`réponse CDP inattendue: ${JSON.stringify(result).slice(0, 300)}`);
  const state = JSON.parse(raw);

  const checks = [
    ['page chargée', /index\.html/.test(state.url) || state.readyState === 'complete', state.url],
    ['titre MashFlow', state.title === 'MashFlow', state.title],
    ['5 onglets', state.tabs === 5, state.tabLabels.join(' · ')],
    ['drawer', state.drawerRows >= 4, `${state.drawerRows} entrées`],
    ['composer accueil', state.homeComposer === true, state.homeHeading],
    ['thème sombre', state.theme === 'dark' && /rgb\(24, 24, 24\)/.test(state.bg), `fond ${state.bg}`],
    ['tokens desktop', state.tokensGold === '#C9B974' && state.shell === '262px', `or ${state.tokensGold} · sidebar ${state.shell} · fond ${state.tokensBg}`],
    ['aucune erreur JS', !state.errors || state.errors.length === 0, `${(state.errors || []).length} erreur(s)`],
  ];

  const width = Math.max(...checks.map((c) => c[0].length)) + 2;
  console.log('\nMashFlow sur le téléphone — état du WebView');
  console.log('-'.repeat(width + 52));
  for (const [label, ok, detail] of checks) {
    console.log(`${ok ? '✔' : '✖'} ${label.padEnd(width)} ${detail}`);
  }
  console.log('-'.repeat(width + 52));
  console.log(`mode affiché : ${state.brand.trim()}`);
  const failed = checks.filter((c) => !c[1]).length;
  console.log(failed ? `${failed} contrôle(s) en échec` : 'RENDU CONFORME');
  process.exitCode = failed ? 1 : 0;
} catch (err) {
  console.error(`✖ ${err.message}`);
  process.exitCode = 1;
}
