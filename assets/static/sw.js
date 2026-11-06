const CACHE_NAME = 'safracafe-v2';
const ASSETS_TO_CACHE = [
  '/',
  '/static/manifest.json',
  '/static/icon.png',
  'https://cdn.tailwindcss.com',
  '/static/vendor/htmx-1.9.10.min.js',
  '/static/vendor/json-enc-1.9.10.js',
  '/static/vendor/alpine-3.13.3.min.js',
  '/static/vendor/chart-4.5.1.min.js'
];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches.open(CACHE_NAME).then((cache) => {
      return cache.addAll(ASSETS_TO_CACHE);
    })
  );
});

self.addEventListener('fetch', (event) => {
  if (event.request.method === 'GET') {
    event.respondWith(
      caches.match(event.request).then((response) => {
        return response || fetch(event.request).then((fetchRes) => {
          return caches.open(CACHE_NAME).then((cache) => {
            // Só faz cache de coisas vitais e requests do static
            if(event.request.url.includes('/static/')) {
               cache.put(event.request, fetchRes.clone());
            }
            return fetchRes;
          });
        });
      }).catch(() => {
        // Se falhar e for navegação, retorna a raiz do PWA (shell)
        if(event.request.mode === 'navigate') {
           return caches.match('/');
        }
      })
    );
  }
});
