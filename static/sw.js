// The build pins pages, scripts, WASM and small reference tables to one release.
const cacheName = 'accreto-__REVISION__';
const files = new Set(__OFFLINE_FILES__);

self.addEventListener('install', event => {
  // A failed download leaves the previous worker and its complete cache intact.
  event.waitUntil((async () => {
    const cache = await caches.open(cacheName);
    // Reuse the browser's immutable downloads, including the WASM module.
    const requests = [...files].map(path => /\.[a-f0-9]{10}\./.test(path)
      ? path : new Request(path, { cache: 'no-cache' }));
    await cache.addAll(requests);
  })());
});

// Let running simulations finish on their own version unless the user clicks Reload.
self.addEventListener('message', event => {
  if (event.data?.type === 'SKIP_WAITING') {
    self.skipWaiting();
  }
});

self.addEventListener('activate', event => {
  event.waitUntil((async () => {
    const keys = await caches.keys();
    await Promise.all(keys.filter(k => k.startsWith('accreto-') && k !== cacheName).map(k => caches.delete(k)));
    await self.clients.claim();
  })());
});

self.addEventListener('fetch', event => {
  const { request } = event;
  if (request.method !== 'GET') return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;

  // Reuse one document for every seed without storing simulation URLs.
  let path = url.pathname;
  if (request.mode === 'navigate') {
    path = path.replace(/(?:\.html|\/)$/, '') || '/';
    if (path === '/index') path = '/';
  }
  if (!files.has(path)) return;
  event.respondWith(caches.match(path, { cacheName })
    .catch(() => undefined)
    .then(hit => hit || fetch(request)));
});
