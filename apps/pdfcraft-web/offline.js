// Offline safety for the company bridge (loaded by bridge.js with import("./offline.js")).
//
// A save that can't reach the server (network down, server 5xx/timeout) is NOT lost: the bytes are
// kept in this browser's IndexedDB, sent again when the connection returns (the `online` event and
// every RETRY_MS), and offered back on the next visit if the tab was closed first. A save the
// server answers with a refusal that retrying can't fix (conflict 412, login lost 401/403, file too
// large 413, not a PDF 415) is kept too, never retried by itself, and offered back as a copy to open
// or download. Nothing is dropped until the server has accepted it.
//
// Unsaved edits: the app hands a safety copy every few seconds (`pdfcraft:autosave`, see draft()),
// kept as a draft and offered back after a power loss or a crashed tab, until a save reaches the
// server. A draft is at most one autosave interval (15 s) behind, and only exists once the app
// has produced one; an older app build that never sends the event leaves only saved work covered.
// The kept copy sits unencrypted in the browser profile of this computer until it is sent or the
// user discards it; on a shared computer clear it with clear() at logout.

const DB = "pdfcraft-offline";
const STORE = "pending";
const RETRY_MS = 20000;
// Statuses worth retrying later: the server or the path to it is down, not a refusal of the file.
const RETRYABLE = new Set([0, 408, 425, 429, 500, 502, 503, 504]);

const openDb = () =>
  new Promise((resolve, reject) => {
    if (!("indexedDB" in window)) return reject(new Error("no IndexedDB"));
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE, { keyPath: "key" });
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });

const tx = async (mode, fn) => {
  const db = await openDb();
  try {
    return await new Promise((resolve, reject) => {
      const t = db.transaction(STORE, mode);
      const req = fn(t.objectStore(STORE));
      t.oncomplete = () => resolve(req ? req.result : undefined);
      t.onerror = () => reject(t.error);
      t.onabort = () => reject(t.error || new Error("aborted"));
    });
  } finally {
    db.close();
  }
};

/**
 * @param {object} o
 * @param {string} o.key          what the pending save belongs to (the save URL)
 * @param {(rec) => Promise<{version?: string}>} o.upload  sends rec to the server; throws Error with
 *        `.status` (HTTP status, 0 for no connection) when it fails
 * @param {(msg: string, kind?: string, ms?: number) => void} o.toast
 * @param {(bytes: Uint8Array, name: string, version: string) => void} o.openCopy opens bytes as the document
 * @param {(rec, version: string) => void} [o.onSent]  after a queued save reached the server
 * @param {object} o.text         messages: queued, sent, refused(reason), found(when), download
 */
export function createOffline(o) {
  let retrying = false;
  let queuedHere = false; // a save queued during this page's life (safe to send on its own)

  const get = () => tx("readonly", (s) => s.get(o.key)).catch(() => undefined);
  const put = (rec) => tx("readwrite", (s) => s.put({ ...rec, key: o.key }));
  const del = () => tx("readwrite", (s) => s.delete(o.key)).catch(() => undefined);
  const draftKey = o.key + "#draft";
  const getDraft = () => tx("readonly", (s) => s.get(draftKey)).catch(() => undefined);
  const delDraft = () => tx("readwrite", (s) => s.delete(draftKey)).catch(() => undefined);

  const statusOf = (err) => (err && typeof err.status === "number" ? err.status : err instanceof TypeError ? 0 : -1);
  const isRetryable = (err) => navigator.onLine === false || RETRYABLE.has(statusOf(err));

  const download = (rec) => {
    const url = URL.createObjectURL(new Blob([rec.bytes], { type: "application/pdf" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = (rec.name || "document.pdf").replace(/\.pdf$/i, "") + " (unsent).pdf";
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
  };

  async function flush() {
    if (retrying) return;
    retrying = true;
    try {
      const rec = await get();
      if (!rec || rec.blocked || !queuedHere) return;
      try {
        const reply = await o.upload(rec);
        await del();
        // A draft made before this save is covered by it; one made after holds newer edits and stays.
        const d = await getDraft();
        if (d && (d.ts || 0) <= (rec.ts || 0)) await delDraft();
        queuedHere = false;
        if (o.onSent) o.onSent(rec, reply && reply.version ? String(reply.version) : "");
        o.toast(o.text.sent, "ok", 4000);
      } catch (err) {
        if (isRetryable(err)) return; // still offline: the timer / the online event tries again
        await put({ ...rec, blocked: String((err && err.message) || err).slice(0, 200) });
        queuedHere = false;
        o.toast(o.text.refused(err && err.message), "err", 0);
      }
    } finally {
      retrying = false;
    }
  }

  window.addEventListener("online", () => void flush());
  setInterval(() => {
    if (navigator.onLine !== false) void flush();
  }, RETRY_MS);
  // Leaving with a save still waiting to be sent: the browser asks first.
  window.addEventListener("beforeunload", (e) => {
    if (queuedHere) {
      e.preventDefault();
      e.returnValue = "";
    }
  });

  return {
    isRetryable,
    /** Keep a save that couldn't be sent. Resolves false if even the browser store refused it. */
    async queue(rec) {
      try {
        await put({ name: rec.name, bytes: rec.bytes, version: rec.version || "", saveAs: !!rec.saveAs, ts: Date.now() });
      } catch {
        return false;
      }
      queuedHere = true;
      o.toast(o.text.queued, "err", 0);
      return true;
    },
    /** The server accepted a save: whatever was kept for this document is now superseded. */
    async sent() {
      queuedHere = false;
      await del();
      await delDraft();
    },
    /** Keep a safety copy of unsaved edits (replaces the previous one). Resolves false if refused. */
    async draft(rec) {
      try {
        await tx("readwrite", (s) =>
          s.put({ key: draftKey, name: rec.name, bytes: rec.bytes, version: rec.version || "", draft: true, ts: Date.now() })
        );
        return true;
      } catch {
        return false;
      }
    },
    /** Ask what to do with unsent changes a previous visit left (call once the document is open). */
    async offerRecovery() {
      const pending = await get();
      const draft = await getDraft();
      // The newer of the two: a draft is usually later than the last queued save.
      const rec = draft && (!pending || (draft.ts || 0) >= (pending.ts || 0)) ? draft : pending;
      if (!rec) return;
      const when = new Date(rec.ts || Date.now()).toLocaleString();
      if (window.confirm(o.text.found(when))) {
        o.openCopy(new Uint8Array(rec.bytes), rec.name, rec.version || "");
        if (rec === draft && pending) queuedHere = false;
        // It stays kept until a normal save of it reaches the server (sent()), so closing the tab
        // without saving doesn't lose it; saving it again is checked against the server as usual.
        queuedHere = false;
      } else if (rec.blocked) {
        if (window.confirm(o.text.download)) {
          download(rec);
          await del();
        }
      } else if (rec === draft) {
        // Declined: it stays kept (asked again next visit) until a save reaches the server.
      } else {
        queuedHere = true; // keep trying to send it in the background
        void flush();
      }
    },
    flush,
    /** Drop what is kept (use at logout on a shared computer). */
    clear: async () => {
      await del();
      await delDraft();
    },
  };
}

/** Register the service worker that keeps the app itself available while offline. */
export function registerOfflineApp(path = "./sw.js") {
  if (!("serviceWorker" in navigator)) return;
  navigator.serviceWorker.register(path).catch((e) => console.warn("offline app cache unavailable:", e));
}

/**
 * Logout on a shared computer: remove what this browser keeps of company documents. The cached copies
 * of opened PDFs (service worker) always go. Work not yet sent to the server (a queued save or an
 * autosave draft) goes only with `discardUnsent: true`; otherwise it stays and `unsent` says so, so
 * the page can warn the user before they leave. Works without a page's bridge (import this module).
 * @returns {Promise<{unsent: number, cleared: boolean}>}
 */
export async function clearOfflineData({ discardUnsent = false } = {}) {
  let unsent = 0;
  try {
    const db = await openDb();
    try {
      unsent = await new Promise((resolve, reject) => {
        const req = db.transaction(STORE, "readonly").objectStore(STORE).count();
        req.onsuccess = () => resolve(req.result);
        req.onerror = () => reject(req.error);
      });
    } finally {
      db.close();
    }
  } catch {
    unsent = 0;
  }
  if ("caches" in window) await caches.delete("pdfcraft-pdfs-v1").catch(() => false);
  if (unsent > 0 && !discardUnsent) return { unsent, cleared: false };
  await new Promise((resolve) => {
    if (!("indexedDB" in window)) return resolve();
    const req = indexedDB.deleteDatabase(DB);
    req.onsuccess = req.onerror = req.onblocked = () => resolve();
  });
  return { unsent, cleared: true };
}
