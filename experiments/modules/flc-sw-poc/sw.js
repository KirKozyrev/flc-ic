// Isolated Gate 2 fixture. Keep the origin, URL and public representation fixed.
const revalidation = self.location.search === "?p04";
if (revalidation) importScripts("./revalidate.js");
const origin = "http://localhost:30001";
const map = origin + "/maps/server-test.png";
const cacheName = "flc-sw-poc-v1";
const counts = {received: 0, eligible: 0, hit: 0, missing: 0, metadata: 0, storageError: 0};
self.addEventListener("message", event => {
  if (revalidation) return;
  if (event.data === "flc-gate2-counts" && event.origin === origin) {
    event.ports[0]?.postMessage(counts);
  }
});

self.addEventListener("fetch", event => {
  if (revalidation) return;
  const request = event.request;
  if (request.url === map) counts.received++;
  if (self.location.origin !== origin || request.url !== map || request.method !== "GET" ||
      request.mode === "navigate" || request.headers.has("Range") ||
      request.headers.has("Authorization") || !["", "image"].includes(request.destination)) return;

  counts.eligible++;
  event.respondWith((async () => {
    let cached;
    try {
      cached = await caches.match(request, {cacheName});
    } catch {
      counts.storageError++;
      // Storage unavailable: let Fetch perform the original request.
    }
    const imported = cached?.type === "default" && (!cached.url || cached.url === map) &&
      cached.headers.get("ETag") === 'W/"1c0d-1a2bbf9401d"' &&
      ["cors", "same-origin"].includes(request.mode);
    if ((imported || (cached?.url === map && cached.type === "basic")) && cached.status === 200 &&
        cached.headers.get("Content-Type") === "image/png" &&
        cached.headers.get("Content-Length") === "7181") {
      counts.hit++;
      const client = await self.clients.get(event.clientId).catch(() => undefined);
      console.info("FLC Gate 2: cache hit", client?.type ?? "unknown");
      return cached;
    }
    if (cached) counts.metadata++;
    else counts.missing++;
    console.info("FLC Gate 2: network");
    return fetch(request);
  })());
});
