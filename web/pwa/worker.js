// The build supplies offlinePage and the URLs needed to launch local play.
const cacheName = "overpip:" + offlinePage;

self.addEventListener("install", (event) => {
  event.waitUntil(caches.open(cacheName).then((cache) => cache.addAll([offlinePage, ...assets])));
});

self.addEventListener("activate", (event) => {
  event.waitUntil((async () => {
    for (const key of await caches.keys()) {
      if (key.startsWith("overpip:") && key !== cacheName) await caches.delete(key);
    }
    await self.clients.claim();
  })());
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== self.location.origin) return;

  if (request.mode === "navigate" && /^\/(?:|index\.html|local|rules|online|games\/[^/]+)$/.test(url.pathname)) {
    event.respondWith(fetch(request).catch(() => caches.match(offlinePage, { cacheName })));
  } else if (assets.includes(url.pathname)) {
    event.respondWith(caches.match(request, { cacheName }).then((hit) => hit || fetch(request)));
  }
});
