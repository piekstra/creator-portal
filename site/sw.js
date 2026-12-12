// The phone page's own files, kept so that it opens quickly and with no
// connection. Only those: Google's sign-in, the Drive copy and every other
// address go to the network as if this file were not here, and nothing they
// send is kept. The build fills in the files and their version.

const VERSION = "{{VERSION}}";
const SHELL = ["{{SHELL}}"];
const PREFIX = "creator-portal-shell-";
const CACHE = PREFIX + VERSION;
const HERE = new URL("./", self.location.href);
const ADDRESSES = new Set(SHELL.map((p) => new URL(p, HERE).href));

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(CACHE)
      .then((cache) => cache.addAll(SHELL.map((p) => new Request(new URL(p, HERE), { cache: "reload" }))))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((names) => Promise.all(names.filter((n) => n.startsWith(PREFIX) && n !== CACHE).map((n) => caches.delete(n))))
      .then(() => self.clients.claim()),
  );
});

// The network first, so the page is never older than the site. The kept copy
// answers when the network fails, or when it has not answered in WAIT_MS, as
// on a weak signal or behind a sign-in page for public Wi-Fi; the network's
// answer still replaces the kept copy when it comes.
const WAIT_MS = 4000;
const SLOW = Symbol("slow");

self.addEventListener("fetch", (event) => {
  const { request } = event;
  const address = request.url.split("#")[0];
  if (request.method !== "GET" || !ADDRESSES.has(address)) return;
  const network = fetch(request).then(async (answer) => {
    if (answer.ok && answer.type === "basic") {
      try {
        await (await caches.open(CACHE)).put(address, answer.clone());
      } catch {
        /* not kept this time: the answer itself is still good */
      }
    }
    return answer;
  });
  event.waitUntil(network.catch(() => {}));
  event.respondWith(
    (async () => {
      let timer;
      const slow = new Promise((done) => (timer = setTimeout(done, WAIT_MS, SLOW)));
      try {
        const first = await Promise.race([network, slow]);
        if (first !== SLOW) return first;
      } catch (failure) {
        const kept = await caches.match(address, { cacheName: CACHE });
        if (kept) return kept;
        throw failure;
      } finally {
        clearTimeout(timer);
      }
      return (await caches.match(address, { cacheName: CACHE })) ?? network;
    })(),
  );
});
