// Keeps the app itself usable when the network is down (registered by offline.js).
//  - The app's own files (wasm, js, css, fonts, models; their names carry a content hash, so a cached
//    copy is never stale): answered from the cache, fetched once.
//  - The page and the two bridge files (fixed names): the network first, the last copy when it fails.
//  - The PDF the page opened (get_pdf.php...): the network first, the last copy when it fails, so a
//    reload during an outage still opens the document (its ETag comes with it, so a later save is still
//    checked against the server).
//  - Everything else, and every non-GET request (saves), goes straight to the network untouched.
// The cached PDF is a copy of a company document kept in this browser: PDFS below names what is kept.
const APP = "pdfcraft-app-v1";
const PDFS = "pdfcraft-pdfs-v1";
const FIXED = /\/(index\.html|bridge\.js|offline\.js|sw\.js)?$/;
const STATIC = /\.(wasm|js|css|woff2?|ttf|otf|png|svg|ico|json|onnx|rten)$/i;
const PDF_ENDPOINT = /\/get_pdf\.php$/;

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));

const networkFirst = async (req, cacheName, key) => {
  const cache = await caches.open(cacheName);
  try {
    const res = await fetch(req);
    if (res.ok && res.status === 200) await cache.put(key, res.clone());
    return res;
  } catch (err) {
    const hit = await cache.match(key);
    if (hit) return hit;
    throw err;
  }
};

const cacheFirst = async (req) => {
  const cache = await caches.open(APP);
  const hit = await cache.match(req);
  if (hit) return hit;
  const res = await fetch(req);
  if (res.ok && res.status === 200) await cache.put(req, res.clone());
  return res;
};

self.addEventListener("fetch", (e) => {
  const req = e.request;
  if (req.method !== "GET") return;
  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;
  if (PDF_ENDPOINT.test(url.pathname)) {
    e.respondWith(networkFirst(req, PDFS, req.url));
  } else if (req.mode === "navigate" || FIXED.test(url.pathname)) {
    // The page is the same file whatever its ?load_url=..., so one copy serves every document.
    e.respondWith(networkFirst(req, APP, req.mode === "navigate" ? url.origin + url.pathname : req));
  } else if (STATIC.test(url.pathname)) {
    e.respondWith(cacheFirst(req));
  }
});
