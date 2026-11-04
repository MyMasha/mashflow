/* MashFlow Mobile service worker — app shell cache.
 * Network-first for the API (never cached), stale-while-revalidate for the
 * shell so the phone still opens when the bridge restarts. */

const VERSION = 'mashflow-mobile-v1';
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
  './assets/apple-touch-icon.png',
  './assets/favicon-32x32.png',
];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(VERSION)
      .then((cache) => cache.addAll(SHELL).catch(() => undefined))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== VERSION).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener('fetch', (event) => {
  const req = event.request;
  if (req.method !== 'GET') return;
  const url = new URL(req.url);

  // never cache the bridge API (live data) or GitHub API
  if (url.pathname.startsWith('/api/') || url.hostname.endsWith('github.com') || url.hostname === 'api.github.com') return;

  if (url.origin !== self.location.origin) return; // images/badges: straight to network

  event.respondWith(
    caches.match(req).then((cached) => {
      const network = fetch(req)
        .then((res) => {
          if (res && res.ok) {
            const copy = res.clone();
            caches.open(VERSION).then((cache) => cache.put(req, copy)).catch(() => undefined);
          }
          return res;
        })
        .catch(() => cached || caches.match('./index.html'));
      return cached || network;
    }),
  );
});
