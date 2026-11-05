/* MashFlow Mobile service worker — app shell cache.
 * Network-only for the API (never cached), stale-while-revalidate for the
 * shell so the phone still opens when the bridge restarts. */

const VERSION = 'mashflow-mobile-v2';

/* Every file the runtime can ask for. `tests/e2e.mjs` cross-checks this list
 * against app/js/** and `tests/pwa.audit.test.mjs` against the disk. */
const SHELL = [
  './',
  './index.html',
  './manifest.webmanifest',
  './css/tokens.css',
  './css/app.css',
  './js/main.js',
  './js/lib/icons.js',
  './js/lib/format.js',
  './js/lib/state.js',
  './js/lib/events.js',
  './js/lib/i18n.js',
  './js/lib/pc-client.js',
  './js/lib/github-client.js',
  './js/lib/ai.js',
  './js/lib/native.js',
  './js/lib/updater.js',
  './js/ui/dom.js',
  './js/ui/panel.js',
  './js/ui/screens/home.js',
  './js/ui/screens/chat.js',
  './js/ui/screens/history.js',
  './js/ui/screens/live.js',
  './js/ui/screens/github.js',
  './js/ui/screens/customize.js',
  './js/ui/screens/settings.js',
  './assets/android-chrome-192x192.png',
  './assets/android-chrome-512x512.png',
  './assets/maskable-512.png',
  './assets/apple-touch-icon.png',
  './assets/favicon-16x16.png',
  './assets/favicon-32x32.png',
  './assets/favicon.ico',
  './assets/favicon.svg',
];

/* Precache entry by entry.
 * `cache.addAll()` is atomic: a single 404 rejected the whole batch and the app
 * shipped with an EMPTY cache, silently (the .catch() swallowed it). One
 * failure now only skips that one entry. */
async function precache() {
  const cache = await caches.open(VERSION);
  let ok = 0;
  let failed = 0;
  await Promise.all(
    SHELL.map(async (url) => {
      try {
        // `reload` bypasses the HTTP cache: we want the fresh copy at install
        await cache.add(new Request(url, { cache: 'reload' }));
        ok += 1;
      } catch (err) {
        failed += 1;
        console.warn('[sw] precache miss', url, err && err.message);
      }
    }),
  );
  return { ok, failed };
}

self.addEventListener('install', (event) => {
  event.waitUntil(precache().then(() => self.skipWaiting()));
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== VERSION).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

/* The page can promote a waiting worker without a full reload
 * (main.js: reg.waiting.postMessage('SKIP_WAITING') on an update prompt). */
self.addEventListener('message', (event) => {
  const data = event.data;
  const type = typeof data === 'string' ? data : data && data.type;
  if (type === 'SKIP_WAITING') self.skipWaiting();
});

self.addEventListener('fetch', (event) => {
  const req = event.request;
  if (req.method !== 'GET') return;
  const url = new URL(req.url);

  // 1. live data — the bridge API and the GitHub API are NEVER cached:
  //    an explicit `no-store` fetch, no cache lookup, no stale fallback.
  if (url.pathname === '/api' || url.pathname.startsWith('/api/') || url.hostname === 'api.github.com') {
    event.respondWith(fetch(new Request(req, { cache: 'no-store' })));
    return;
  }

  // 2. anything cross-origin (avatars, badges, docs) — straight to the network
  if (url.origin !== self.location.origin) return;

  // 3. app shell — stale-while-revalidate, index.html as the offline entry
  event.respondWith(
    (async () => {
      const cache = await caches.open(VERSION);
      const cached = await cache.match(req);
      const network = fetch(req)
        .then((res) => {
          if (res && res.ok) cache.put(req, res.clone()).catch(() => undefined);
          return res;
        })
        .catch(async () => {
          if (cached) return cached;
          if (req.mode === 'navigate') {
            const shell = await cache.match('./index.html');
            if (shell) return shell;
          }
          throw new Error('offline');
        });
      return cached || network;
    })(),
  );
});
