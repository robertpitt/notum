// Generated BUILD and ASSETS precede this source. Keep HTML, compiler,
// renderer and snippets at one version until all old clients have closed.
const scope = self.registration.scope;
const prefix = "notum-shell:" + scope + ":";
const cacheName = prefix + BUILD;
const urls = new Map(Object.entries(ASSETS).map(([path, integrity]) =>
    [new URL(path, scope).href, integrity]));

self.addEventListener("install", event => {
    event.waitUntil((async () => {
        const existing = await caches.has(cacheName);
        const cache = await caches.open(cacheName);
        try {
            await cache.addAll(Array.from(urls, ([url, integrity]) =>
                new Request(url, { cache: "reload", integrity })));
        } catch (error) {
            if (!existing) await caches.delete(cacheName);
            throw error;
        }
    })());
});

self.addEventListener("activate", event => {
    event.waitUntil((async () => {
        for (const name of await caches.keys()) {
            if (name.startsWith(prefix) && name !== cacheName) await caches.delete(name);
        }
        await self.clients.claim();
    })());
});

self.addEventListener("fetch", event => {
    if (event.request.method !== "GET") return;
    const url = event.request.url === scope ? new URL("index.html", scope).href : event.request.url;
    if (!urls.has(url)) return;
    event.respondWith(caches.open(cacheName).then(async cache =>
        await cache.match(url) || fetch(url, { integrity: urls.get(url) })));
});
