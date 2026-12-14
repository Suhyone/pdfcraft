(() => {
  const canvas = document.getElementById("pdfcraft");
  if (!canvas) return;

  // 1. Security: allow only same-origin URLs
  const sameOriginUrl = (raw, fallback) => {
    if (!raw) return fallback;
    try {
      const u = new URL(raw, window.location.href);
      return u.origin === window.location.origin ? u.href : fallback;
    } catch {
      return fallback;
    }
  };

  const params = new URLSearchParams(window.location.search);
  const explicitMode = params.get("mode");
  const rawLoadUrl = sameOriginUrl(params.get("load_url") || params.get("pdf_url"), null);
  const rawSaveUrl = sameOriginUrl(params.get("save_url"), null);
  const isCompanyMode = explicitMode !== "private" && (explicitMode === "company" || !!(rawSaveUrl || rawLoadUrl));
  const isPrivateMode = !isCompanyMode;
  const loadUrl = isCompanyMode ? rawLoadUrl : null;
  const saveUrl = isCompanyMode ? rawSaveUrl : null;
  const docName = (params.get("name") || "document.pdf").trim() || "document.pdf";
  const hideHelp = params.get("help") === "0";
  const readOnly = isCompanyMode && (params.get("readonly") === "1" || params.get("save") === "0" || !saveUrl);
  let currentVersion = params.get("version") || "";
  let currentRev = Number(params.get("rev") || 0) || 0;
  let deltaCapable = params.has("rev");
  let lastSavedBytes = null;
  let lastSavedSha256 = "";
  let saving = false;

  // 2. Inject lightweight UI styles (Toast + First-Time Onboarding Modal + Floating Help Button)
  const style = document.createElement("style");
  style.textContent = `
    .pc-toast {
      position: fixed; top: 14px; left: 50%; transform: translateX(-50%);
      background: #1e293b; color: #f8fafc; padding: 8px 16px; border-radius: 8px;
      font: 500 13.5px/1.4 system-ui, -apple-system, "Segoe UI", sans-serif;
      box-shadow: 0 8px 24px rgba(0,0,0,0.28); z-index: 99998;
      display: none; align-items: center; gap: 8px; pointer-events: none;
      border: 1px solid rgba(255,255,255,0.12);
    }
    .pc-toast.show { display: inline-flex; }
    .pc-toast.ok { background: #065f46; }
    .pc-toast.err { background: #991b1b; }

    .pc-top-bar {
      position: fixed; top: 8px; right: 12px; z-index: 99989;
      display: inline-flex; align-items: center; gap: 6px; pointer-events: none;
    }
    .pc-help-btn {
      pointer-events: auto;
      background: #2563eb; color: #fff; border: none; border-radius: 999px;
      padding: 4px 10px; font: 600 12px/1.3 system-ui, -apple-system, "Segoe UI", sans-serif;
      cursor: pointer; box-shadow: 0 2px 8px rgba(37,99,235,0.32);
      display: inline-flex; align-items: center; gap: 4px; opacity: 0.92; transition: background 0.15s;
    }
    .pc-help-btn:hover { background: #1d4ed8; opacity: 1; }
    @media (max-width: 640px) {
      .pc-modal-backdrop { padding: 8px; }
      .pc-modal { width: 100%; max-width: 100%; max-height: calc(100vh - 16px); border-radius: 12px; }
      .pc-modal-header { padding: 14px 16px; }
      .pc-modal-header h2 { font-size: 16px; }
      .pc-modal-body { padding: 12px 16px; max-height: 56vh; }
      .pc-modal-footer { padding: 12px 16px; display: flex; flex-wrap: wrap; gap: 8px; }
      .pc-modal-footer button { flex: 1 1 100%; }
      .pc-top-bar { top: 6px; right: 8px; gap: 4px; }
      .pc-help-btn { padding: 4px 8px; font-size: 11px; }
    }

    .pc-modal-backdrop {
      position: fixed; inset: 0; background: rgba(15,23,42,0.65);
      backdrop-filter: blur(2px); z-index: 99999;
      display: none; align-items: center; justify-content: center; padding: 16px;
      font-family: system-ui, -apple-system, "Segoe UI", Tahoma, sans-serif;
    }
    .pc-modal-backdrop.open { display: flex; }
    .pc-modal {
      background: #ffffff; color: #0f172a; width: 100%; max-width: 580px;
      border-radius: 14px; box-shadow: 0 20px 50px rgba(0,0,0,0.35);
      overflow: hidden; animation: pcFadeIn 0.18s ease-out;
    }
    @keyframes pcFadeIn { from { opacity: 0; transform: translateY(8px); } to { opacity: 1; transform: translateY(0); } }
    .pc-modal-header {
      background: linear-gradient(135deg, #1e40af, #2563eb); color: #fff;
      padding: 18px 22px; display: flex; justify-content: space-between; align-items: center;
    }
    .pc-modal-header h2 { margin: 0; font-size: 18px; font-weight: 700; }
    .pc-modal-header p { margin: 4px 0 0; font-size: 13px; opacity: 0.9; }
    .pc-modal-body { padding: 18px 22px; max-height: 68vh; overflow-y: auto; }
    .pc-tool-list { display: grid; gap: 12px; margin: 0; padding: 0; list-style: none; }
    .pc-tool-item {
      display: flex; gap: 12px; align-items: flex-start;
      background: #f8fafc; border: 1px solid #e2e8f0; border-radius: 10px; padding: 11px 14px;
    }
    .pc-tool-badge {
      flex-shrink: 0; width: 32px; height: 32px; border-radius: 8px;
      background: #dbeafe; color: #1d4ed8; font-weight: 700; font-size: 14px;
      display: flex; align-items: center; justify-content: center;
    }
    .pc-tool-title { font-size: 14px; font-weight: 600; color: #0f172a; margin-bottom: 2px; }
    .pc-tool-desc { font-size: 13px; color: #475569; line-height: 1.45; }
    .pc-kbd {
      display: inline-block; padding: 1px 6px; font: 600 11.5px monospace;
      background: #e2e8f0; color: #1e293b; border-radius: 4px; border-bottom: 2px solid #cbd5e1;
    }
    .pc-modal-footer {
      padding: 14px 22px; background: #f1f5f9; border-top: 1px solid #e2e8f0;
      display: flex; justify-content: space-between; align-items: center; gap: 12px;
    }
    .pc-modal-footer label { font-size: 13px; color: #475569; display: flex; align-items: center; gap: 6px; cursor: pointer; }
    .pc-btn-primary {
      background: #2563eb; color: #fff; border: none; border-radius: 8px;
      padding: 9px 20px; font-size: 13.5px; font-weight: 600; cursor: pointer;
    }
    .pc-btn-primary:hover { background: #1d4ed8; }
    .pc-btn-ghost {
      background: transparent; color: #475569; border: 1px solid #cbd5e1; border-radius: 8px;
      padding: 8px 16px; font-size: 13.5px; font-weight: 600; cursor: pointer;
    }
    .pc-mode-pill {
      pointer-events: none;
      padding: 4px 11px; border-radius: 999px; border: 1px solid transparent;
      font: 600 12px/1.3 system-ui, -apple-system, "Segoe UI", Tahoma, sans-serif;
      box-shadow: 0 2px 8px rgba(0,0,0,0.18); opacity: 0.92;
    }
    .pc-mode-pill.company { background: #dbeafe; color: #1e3a8a; border-color: #93c5fd; }
    .pc-mode-pill.private { background: #fef3c7; color: #78350f; border-color: #fcd34d; }
    .pc-note-box { padding: 16px 22px 6px; }
    .pc-note-box label { display: block; font-size: 13px; color: #475569; margin-bottom: 6px; }
    .pc-note-box input {
      width: 100%; box-sizing: border-box; padding: 9px 11px; font-size: 14px;
      border: 1px solid #cbd5e1; border-radius: 8px; font-family: inherit;
    }
    .pc-note-meta { padding: 0 22px 12px; font-size: 12px; color: #64748b; }
  `;
  document.head.appendChild(style);

  // Toast helper
  const toast = document.createElement("div");
  toast.className = "pc-toast";
  document.body.appendChild(toast);
  let toastTimer = null;
  const showToast = (msg, kind = "", ms = 3200) => {
    clearTimeout(toastTimer);
    toast.textContent = msg;
    toast.className = `pc-toast show ${kind}`.trim();
    if (ms > 0) {
      toastTimer = setTimeout(() => toast.classList.remove("show"), ms);
    }
  };

  // 3. First-Time User Guide (5 Core Tools Only)
  const STORAGE_KEY = "pdfcraft_onboarding_v1";
  const backdrop = document.createElement("div");
  backdrop.className = "pc-modal-backdrop";
  backdrop.innerHTML = `
    <div class="pc-modal" role="dialog" aria-modal="true" aria-labelledby="pc-guide-title">
      <div class="pc-modal-header">
        <div>
          <h2 id="pc-guide-title">PDF Document System Guide</h2>
          <p>The 6 core tools for reviewing and editing documents</p>
        </div>
      </div>
      <div class="pc-modal-body">
        <ul class="pc-tool-list">
          <li class="pc-tool-item">
            <div class="pc-tool-badge">1</div>
            <div>
              <div class="pc-tool-title">Scroll, zoom and search text</div>
              <div class="pc-tool-desc">Use the mouse wheel to scroll, <span class="pc-kbd">Ctrl</span> + wheel to zoom, and <span class="pc-kbd">Ctrl</span> + <span class="pc-kbd">F</span> to search the document.</div>
            </div>
          </li>
          <li class="pc-tool-item">
            <div class="pc-tool-badge">2</div>
            <div>
              <div class="pc-tool-title">Highlight and comment (Add comments)</div>
              <div class="pc-tool-desc">Choose <b>Add comments</b> in the left bar to highlight text, underline, or pin a comment anywhere.</div>
            </div>
          </li>
          <li class="pc-tool-item">
            <div class="pc-tool-badge">3</div>
            <div>
              <div class="pc-tool-title">Add text and sign (Edit a PDF / Fill &amp; Sign)</div>
              <div class="pc-tool-desc">Choose <b>Edit a PDF</b> or <b>Fill &amp; Sign</b> to type into forms, place check marks, or add a signature/stamp image.</div>
            </div>
          </li>
          <li class="pc-tool-item">
            <div class="pc-tool-badge">4</div>
            <div>
              <div class="pc-tool-title">Rotate, reorder or merge pages (Organize pages)</div>
              <div class="pc-tool-desc">Choose <b>Organize pages</b> to rotate upside-down pages, delete pages, or insert pages from another PDF. Drag another PDF onto the screen to insert or merge its pages.</div>
            </div>
          </li>
          <li class="pc-tool-item">
            <div class="pc-tool-badge">5</div>
            <div>
              <div class="pc-tool-title">Edit plan/CAD lines (Edit vector lines)</div>
              <div class="pc-tool-desc">Choose <b>Edit ▸ Edit vector lines</b>, drag a box around the lines to get draggable points, or select a line and press <span class="pc-kbd">Delete</span>. For plans with many lines, zoom in on the area you are editing.</div>
            </div>
          </li>
          <li class="pc-tool-item">
            <div class="pc-tool-badge">6</div>
            <div>
              <div class="pc-tool-title">Save back to the company system (Save)</div>
              <div class="pc-tool-desc">When done, press <span class="pc-kbd">Ctrl</span> + <span class="pc-kbd">S</span> (or <b>File ▸ Save</b>) to save back to the server automatically. No download needed.</div>
            </div>
          </li>
        </ul>
      </div>
      <div class="pc-modal-footer">
        <label>
          <input type="checkbox" id="pc-dont-show-again" checked />
          Don't show this again
        </label>
        <button type="button" class="pc-btn-primary" id="pc-close-guide">Get started</button>
      </div>
    </div>
  `;
  document.body.appendChild(backdrop);

  backdrop.addEventListener("keydown", (e) => e.stopPropagation());

  const closeGuide = () => {
    const dontShow = document.getElementById("pc-dont-show-again")?.checked;
    try {
      if (dontShow) localStorage.setItem(STORAGE_KEY, "1");
      else localStorage.removeItem(STORAGE_KEY);
    } catch {}
    backdrop.classList.remove("open");
    canvas.focus();
  };

  document.getElementById("pc-close-guide")?.addEventListener("click", closeGuide);
  backdrop.addEventListener("click", (e) => {
    if (e.target === backdrop) closeGuide();
  });

  const topBar = document.createElement("div");
  topBar.className = "pc-top-bar";
  document.body.appendChild(topBar);

  if (!hideHelp) {
    const helpBtn = document.createElement("button");
    helpBtn.type = "button";
    helpBtn.className = "pc-help-btn";
    helpBtn.textContent = "? Guide";
    helpBtn.title = "Open the core tools guide";
    helpBtn.addEventListener("click", () => backdrop.classList.add("open"));
    topBar.appendChild(helpBtn);

    try {
      if (localStorage.getItem(STORAGE_KEY) !== "1") {
        backdrop.classList.add("open");
      }
    } catch {
      backdrop.classList.add("open");
    }
  }

  // 4. Mode badge & Login signature sync
  let loggedInLabel = "";
  const pill = document.createElement("div");
  const renderPill = () => {
    pill.className = `pc-mode-pill ${isCompanyMode ? "company" : "private"}`;
    const userSuffix = loggedInLabel ? ` • 👤 ${loggedInLabel}` : "";
    if (isPrivateMode) {
      pill.textContent = `🔒 Private file (saved locally only)${userSuffix}`;
    } else if (readOnly) {
      pill.textContent = `🏢 Company file (read-only)${userSuffix}`;
    } else {
      pill.textContent = (deltaCapable ? `🏢 Company file (v${currentRev} • history tracked)` : "🏢 Company file") + userSuffix;
    }
  };
  renderPill();
  topBar.appendChild(pill);

  const syncCompanySignatures = async () => {
    const candidates = [
      sameOriginUrl(params.get("sign_api"), null),
      new URL("../../home/pages/pdfcraft/pdfcraft_api.php?action=signatures", window.location.href).href,
    ].filter(Boolean);
    let synced = false;
    for (const url of candidates) {
      try {
        const res = await fetch(url, {
          credentials: "same-origin",
          cache: "no-store",
          headers: { "X-Requested-With": "XMLHttpRequest" },
        });
        if (!res.ok) continue;
        const data = await res.json();
        if (!data || !data.ok || !data.state) continue;
        const st = data.state;
        loggedInLabel = st.is_admin ? `${st.login_username} (Admin)` : st.login_username;
        renderPill();
        try {
          localStorage.setItem("pdfcraft_company_sign", JSON.stringify(st));
          localStorage.setItem("pdfcraft_company_sign_token", String(Date.now()));
          const rawPrefs = localStorage.getItem("pdfcraft");
          const prefs = rawPrefs ? JSON.parse(rawPrefs) : {};
          prefs.company_sign = st;
          const own = Array.isArray(st.signers)
            ? st.signers.find((s) => String(s.username).toLowerCase() === String(st.login_username).toLowerCase()) || st.signers[0]
            : null;
          if (own && own.sign_base64) {
            prefs.signature_image = { Image: own.sign_base64 };
          } else {
            delete prefs.signature_image;
          }
          if (st.login_username) {
            prefs.author = st.login_name ? `${st.login_username} (${st.login_name})` : st.login_username;
          }
          localStorage.setItem("pdfcraft", JSON.stringify(prefs));
        } catch (storageErr) {
          console.warn("bridge.js: could not write signature state to localStorage", storageErr);
        }
        synced = true;
        break;
      } catch {}
    }
    if (!synced) {
      try {
        localStorage.removeItem("pdfcraft_company_sign");
        localStorage.removeItem("pdfcraft_company_sign_token");
        const rawPrefs = localStorage.getItem("pdfcraft");
        if (rawPrefs) {
          const prefs = JSON.parse(rawPrefs);
          delete prefs.company_sign;
          localStorage.setItem("pdfcraft", JSON.stringify(prefs));
        }
      } catch {}
    }
  };
  syncCompanySignatures();

  const syncExtraFonts = async () => {
    const candidates = [
      sameOriginUrl(params.get("fonts_api"), null),
      new URL("../../home/pages/pdfcraft/pdfcraft_api.php?action=fonts", window.location.href).href,
    ].filter(Boolean);
    for (const url of candidates) {
      try {
        const res = await fetch(url, {
          credentials: "same-origin",
          cache: "no-store",
          headers: { "X-Requested-With": "XMLHttpRequest" },
        });
        if (!res.ok) continue;
        const data = await res.json();
        if (!data || !data.ok || !Array.isArray(data.fonts)) continue;
        try {
          localStorage.setItem("pdfcraft_extra_fonts", JSON.stringify(data.fonts));
          localStorage.setItem("pdfcraft_extra_fonts_token", String(Date.now()));
        } catch (storageErr) {
          console.warn("bridge.js: could not write extra fonts to localStorage", storageErr);
        }
        break;
      } catch {}
    }
  };
  syncExtraFonts();

  // 5. Hashing and byte helpers
  const sha256Js = (data) => {
    const frac = (x) => Math.floor((x - Math.floor(x)) * 4294967296);
    const K = [];
    const H = new Int32Array(8);
    for (let n = 2, found = 0; found < 64; n++) {
      let prime = true;
      for (let d = 2; d * d <= n; d++) {
        if (n % d === 0) { prime = false; break; }
      }
      if (!prime) continue;
      if (found < 8) H[found] = frac(Math.sqrt(n));
      K[found++] = frac(Math.cbrt(n)) | 0;
    }
    const w = new Int32Array(64);
    const rotr = (x, n) => (x >>> n) | (x << (32 - n));
    const block = (buf, off) => {
      for (let t = 0; t < 16; t++) {
        const o = off + t * 4;
        w[t] = (buf[o] << 24) | (buf[o + 1] << 16) | (buf[o + 2] << 8) | buf[o + 3];
      }
      for (let t = 16; t < 64; t++) {
        const a = w[t - 15], b = w[t - 2];
        const s0 = rotr(a, 7) ^ rotr(a, 18) ^ (a >>> 3);
        const s1 = rotr(b, 17) ^ rotr(b, 19) ^ (b >>> 10);
        w[t] = (w[t - 16] + s0 + w[t - 7] + s1) | 0;
      }
      let [a, b, c, d, e, f, g, h] = H;
      for (let t = 0; t < 64; t++) {
        const t1 = (h + (rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25)) + ((e & f) ^ (~e & g)) + K[t] + w[t]) | 0;
        const t2 = ((rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) | 0;
        h = g; g = f; f = e; e = (d + t1) | 0; d = c; c = b; b = a; a = (t1 + t2) | 0;
      }
      H[0] = (H[0] + a) | 0; H[1] = (H[1] + b) | 0; H[2] = (H[2] + c) | 0; H[3] = (H[3] + d) | 0;
      H[4] = (H[4] + e) | 0; H[5] = (H[5] + f) | 0; H[6] = (H[6] + g) | 0; H[7] = (H[7] + h) | 0;
    };
    const full = data.length - (data.length % 64);
    for (let off = 0; off < full; off += 64) block(data, off);
    const rest = data.length - full;
    const tail = new Uint8Array(rest + 9 <= 64 ? 64 : 128);
    tail.set(data.subarray(full), 0);
    tail[rest] = 0x80;
    const bits = data.length * 8;
    const view = new DataView(tail.buffer);
    view.setUint32(tail.length - 8, Math.floor(bits / 4294967296));
    view.setUint32(tail.length - 4, bits >>> 0);
    for (let off = 0; off < tail.length; off += 64) block(tail, off);
    return Array.from(H, (x) => (x >>> 0).toString(16).padStart(8, "0")).join("");
  };

  const sha256Hex = async (bytes) => {
    if (window.crypto?.subtle) {
      try {
        const digest = await window.crypto.subtle.digest("SHA-256", bytes);
        return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
      } catch {}
    }
    return sha256Js(bytes);
  };

  const bytesEqualPrefix = (full, prefix) => {
    if (full.byteLength < prefix.byteLength) return false;
    for (let i = 0; i < prefix.byteLength; i++) {
      if (full[i] !== prefix[i]) return false;
    }
    return true;
  };

  const formatSize = (n) => (n >= 1048576 ? `${(n / 1048576).toFixed(1)} MB` : `${Math.max(1, Math.ceil(n / 1024))} KB`);

  // 6. Private mode save
  const saveLocal = async (finalName, bytes) => {
    const blob = new Blob([bytes], { type: "application/pdf" });
    if (typeof window.showSaveFilePicker === "function") {
      try {
        const handle = await window.showSaveFilePicker({
          suggestedName: finalName,
          types: [{ description: "PDF", accept: { "application/pdf": [".pdf"] } }],
        });
        const writable = await handle.createWritable();
        await writable.write(blob);
        await writable.close();
        showToast("File saved locally (not sent to the server)", "ok", 4000);
        return;
      } catch (err) {
        if (err && err.name === "AbortError") {
          showToast("Save cancelled", "", 2200);
          return;
        }
      }
    }
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = finalName;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 30000);
    showToast("File downloaded (not sent to the server)", "ok", 4000);
  };

  // 7. Company save note
  const askSummary = (finalName, kind, size) =>
    new Promise((resolve) => {
      const overlay = document.createElement("div");
      overlay.className = "pc-modal-backdrop open";
      overlay.innerHTML = `
        <div class="pc-modal" role="dialog" aria-modal="true" style="max-width:440px">
          <div class="pc-modal-header"><div><h2 style="font-size:16px">Save to company system</h2></div></div>
          <div class="pc-note-box">
            <label for="pc-note-input">Edit summary (optional)</label>
            <input id="pc-note-input" type="text" maxlength="200" autocomplete="off" />
          </div>
          <div class="pc-note-meta"></div>
          <div class="pc-modal-footer">
            <button type="button" class="pc-btn-ghost" data-act="cancel">Cancel</button>
            <button type="button" class="pc-btn-primary" data-act="ok">Save</button>
          </div>
        </div>`;
      const input = overlay.querySelector("input");
      input.value = "Saved edits";
      overlay.querySelector(".pc-note-meta").textContent =
        `${finalName} • ${kind === "delta" ? `Sending changes only: ${formatSize(size)}` : `Sending full file: ${formatSize(size)}`}`;
      const done = (value) => {
        overlay.remove();
        canvas.focus();
        resolve(value);
      };
      overlay.addEventListener("keydown", (e) => {
        e.stopPropagation();
        if (e.key === "Enter") { e.preventDefault(); done(input.value.trim() || "Saved edits"); }
        else if (e.key === "Escape") { e.preventDefault(); done(null); }
      });
      overlay.addEventListener("click", (e) => {
        const act = e.target?.dataset?.act;
        if (act === "ok") done(input.value.trim() || "Saved edits");
        else if (act === "cancel" || e.target === overlay) done(null);
      });
      document.body.appendChild(overlay);
      input.focus();
      input.select();
    });

  // 8. Load the PDF from PHP once PdfCraft WASM is ready
  if (loadUrl) {
    showToast(`Opening "${docName}"...`, "", 0);
  }

  canvas.addEventListener("pdfcraft:ready", async () => {
    if (window.parent && window.parent !== window) {
      window.parent.postMessage({ type: "company-pdf:ready", name: docName, mode: isCompanyMode ? "company" : "private" }, window.location.origin);
    }
    if (!loadUrl) return;
    try {
      const res = await fetch(loadUrl, { credentials: "same-origin", cache: "no-store" });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const etag = res.headers.get("ETag");
      if (!currentVersion && etag) currentVersion = etag.replace(/^W\//, "").replace(/^"|"$/g, "");
      const revHeader = res.headers.get("X-PdfCraft-Rev");
      if (revHeader !== null && revHeader !== "") {
        deltaCapable = true;
        currentRev = Number(revHeader) || 0;
      }
      const bytes = await res.arrayBuffer();
      const head = new TextDecoder("ascii").decode(bytes.slice(0, 5));
      if (head !== "%PDF-") throw new Error("Invalid PDF response from server");
      if (deltaCapable && !readOnly) {
        lastSavedBytes = new Uint8Array(bytes.slice(0));
        lastSavedSha256 = await sha256Hex(lastSavedBytes);
      }
      renderPill();
      canvas.dispatchEvent(new CustomEvent("pdfcraft:open", { detail: { name: docName, bytes } }));
      showToast(`Opened "${docName}"`, "ok", 2200);
      offlineP.then((o) => o && o.offerRecovery());
    } catch (err) {
      console.error("bridge.js: failed to load PDF from PHP:", err);
      showToast(`Could not open the PDF (${err.message})`, "err", 6000);
      window.alert(`Could not open the PDF from the server (${err.message})`);
    }
  });

  // Logout on a shared computer: the company page asks this page (same origin) to forget the PDFs and
  // unsent work this browser keeps. Answer: { type: "company-pdf:offline-cleared", cleared, unsent }.
  // With unsent work the data stays unless the request has discardUnsent: true (warn the user first).
  window.addEventListener("message", async (event) => {
    if (event.origin !== window.location.origin || event.data?.type !== "company-pdf:clear-offline") return;
    let result = { cleared: false, unsent: 0 };
    try {
      result = await (await import("./offline.js")).clearOfflineData({ discardUnsent: event.data.discardUnsent === true });
    } catch (err) {
      console.warn("bridge.js: clearing offline data failed", err);
    }
    if (event.source) event.source.postMessage({ type: "company-pdf:offline-cleared", ...result }, window.location.origin);
  });

  window.addEventListener("message", (event) => {
    if (event.origin !== window.location.origin || event.data?.type !== "company-pdf:trigger-save") return;
    canvas.focus();
    if (typeof window.pdfcraft?.execute === "function") {
      try { window.pdfcraft.execute("file.save"); return; } catch (err) { console.warn("bridge.js: execute failed", err); }
    }
    const init = { key: "s", code: "KeyS", ctrlKey: true, bubbles: true, cancelable: true };
    canvas.dispatchEvent(new KeyboardEvent("keydown", init));
  });

  // 9. Forward dirty state to parent company page (if embedded in iframe)
  canvas.addEventListener("pdfcraft:dirty", (event) => {
    if (window.parent && window.parent !== window) {
      window.parent.postMessage(
        { type: "company-pdf:dirty", name: docName, dirty: !!event.detail?.dirty },
        window.location.origin
      );
    }
  });

  // 9b. Offline safety (offline.js, sw.js): a save the network drops is kept in this browser and sent
  // again when the connection returns; the app and the opened PDF stay available while offline.
  let offlineP = Promise.resolve(null);
  const uploadQueued = async (rec) => {
    const bytes = new Uint8Array(rec.bytes);
    const form = new FormData();
    form.append("kind", "checkpoint");
    form.append("file", new Blob([bytes], { type: "application/pdf" }), rec.name);
    form.append("name", rec.name);
    form.append("save_as", rec.saveAs ? "1" : "0");
    form.append("base_offset", "0");
    form.append("base_sha256", "");
    form.append("result_size", String(bytes.byteLength));
    form.append("result_sha256", await sha256Hex(bytes));
    form.append("summary", "Saved after the connection returned");
    const headers = { "X-Requested-With": "XMLHttpRequest" };
    if (rec.version) headers["If-Match"] = rec.version;
    const res = await fetch(saveUrl, { method: "POST", body: form, credentials: "same-origin", headers });
    const text = (await res.text()).trim();
    let reply = null;
    if (text.startsWith("{")) {
      try { reply = JSON.parse(text); } catch {}
    }
    if (!res.ok || (reply ? reply.ok === false : text && text !== "ok")) {
      const e = new Error(reply?.error || (text && text.length <= 120 && !text.startsWith("<") ? text : `HTTP ${res.status}`));
      e.status = res.status;
      throw e;
    }
    return reply || {};
  };
  // Safety copies of unsaved edits from the app (every ~15 s while the document changes).
  canvas.addEventListener("pdfcraft:autosave", (e) => {
    const d = e.detail;
    if (!d || !d.bytes) return;
    offlineP.then((o) => o && o.draft({ name: d.name || docName, bytes: new Uint8Array(d.bytes), version: currentVersion }));
  });
  if (isCompanyMode && !readOnly && saveUrl) {
    offlineP = import("./offline.js")
      .then((m) => {
        m.registerOfflineApp("./sw.js");
        return m.createOffline({
          key: saveUrl,
          toast: (msg, kind, ms) => showToast(msg, kind, ms),
          upload: uploadQueued,
          openCopy: (bytes, name, version) => {
            if (version) currentVersion = version;
            lastSavedBytes = null;
            lastSavedSha256 = "";
            canvas.dispatchEvent(new CustomEvent("pdfcraft:open", { detail: { name: name || docName, bytes: bytes.buffer } }));
          },
          onSent: (_rec, version) => {
            if (version) currentVersion = version;
            lastSavedBytes = null; // the next save is a full checkpoint
            lastSavedSha256 = "";
            renderPill();
          },
          text: {
            queued: "No connection to the server. Your save is kept on this computer and will be sent when the connection returns. Keep this tab open.",
            sent: "The connection is back: your kept save has been sent to the server.",
            refused: (why) => `The server did not accept the kept save (${why || "refused"}). It is still kept on this computer; reopen this page to get it back.`,
            found: (when) => `Changes saved on this computer at ${when} were never sent to the server.\n\nOK = open them now (then save to send them)\nCancel = decide later`,
            download: "Download the unsent copy as a file instead?",
          },
        });
      })
      .catch((e) => {
        console.warn("bridge.js: offline safety unavailable:", e);
        return null;
      });
  }

  // 10. Save
  canvas.addEventListener("pdfcraft:save", async (event) => {
    const { name, bytes, saveAs } = event.detail;
    const finalName = (name || docName).trim() || "document.pdf";
    if (isPrivateMode) {
      await saveLocal(finalName, bytes);
      return;
    }
    if (readOnly) {
      if (saveAs) {
        await saveLocal(finalName, bytes);
        return;
      }
      showToast("Opened read-only; cannot save to the system", "err", 5000);
      return;
    }
    if (saving) {
      showToast("Already saving, please wait", "", 2500);
      return;
    }
    saving = true;
    let keepBytes = null;
    try {
      const nextBytes = new Uint8Array(bytes);
      keepBytes = nextBytes;
      const nextSha = await sha256Hex(nextBytes);
      if (deltaCapable && lastSavedBytes && nextBytes.byteLength === lastSavedBytes.byteLength && nextSha === lastSavedSha256) {
        showToast("No new changes", "", 2500);
        return;
      }
      let kind = "checkpoint";
      let payload = nextBytes;
      let baseOffset = 0;
      if (deltaCapable && lastSavedBytes && nextBytes.byteLength > lastSavedBytes.byteLength && bytesEqualPrefix(nextBytes, lastSavedBytes)) {
        kind = "delta";
        baseOffset = lastSavedBytes.byteLength;
        payload = nextBytes.slice(baseOffset);
      }
      let summary = "";
      if (deltaCapable) {
        const note = await askSummary(finalName, kind, payload.byteLength);
        if (note === null) {
          showToast("Save cancelled", "", 2200);
          return;
        }
        summary = note;
      }
      showToast(`Saving "${finalName}"...`, "", 0);
      const form = new FormData();
      form.append("kind", kind);
      form.append("file", new Blob([payload], { type: "application/pdf" }), finalName);
      form.append("name", finalName);
      form.append("save_as", saveAs ? "1" : "0");
      form.append("base_offset", String(baseOffset));
      form.append("base_sha256", kind === "delta" ? lastSavedSha256 : "");
      form.append("result_size", String(nextBytes.byteLength));
      form.append("result_sha256", nextSha);
      form.append("summary", summary);
      const headers = { "X-Requested-With": "XMLHttpRequest" };
      if (currentVersion) headers["If-Match"] = currentVersion;
      let res;
      try {
        res = await fetch(saveUrl, { method: "POST", body: form, credentials: "same-origin", headers });
      } catch (netErr) {
        netErr.status = 0; // no connection
        throw netErr;
      }
      const text = (await res.text()).trim();
      let reply = null;
      if (text.startsWith("{")) {
        try { reply = JSON.parse(text); } catch {}
      }
      if (!res.ok || (reply ? reply.ok === false : text && text !== "ok")) {
        const short = text && text.length <= 120 && !text.startsWith("<") ? text : "";
        const e = new Error(reply?.error || (!res.ok ? (short ? `HTTP ${res.status}: ${short}` : `HTTP ${res.status}`) : text ? text.slice(0, 120) : `HTTP ${res.status}`));
        e.status = res.status;
        throw e;
      }
      const offlineNow = await offlineP;
      if (offlineNow) await offlineNow.sent(); // what an earlier offline save kept is now superseded
      if (reply && reply.version !== undefined && reply.version !== null && reply.version !== "") {
        currentVersion = String(reply.version);
      }
      if (reply && reply.rev_no !== undefined && reply.rev_no !== null) {
        currentRev = Number(reply.rev_no) || currentRev;
        deltaCapable = true;
      }
      if (deltaCapable) {
        lastSavedBytes = nextBytes;
        lastSavedSha256 = nextSha;
      }
      renderPill();
      const detail = kind === "delta" ? ` (Delta ${formatSize(payload.byteLength)})` : "";
      showToast(deltaCapable ? `Saved v${currentRev}${detail}` : `Saved "${finalName}"`, "ok", 3500);
      if (window.parent && window.parent !== window) {
        window.parent.postMessage(
          { type: "company-pdf:saved", name: finalName, saveAs: !!saveAs, rev: currentRev, kind, chunkSize: payload.byteLength },
          window.location.origin
        );
      }
    } catch (err) {
      const offlineNow = await offlineP;
      if (offlineNow && keepBytes && offlineNow.isRetryable(err)) {
        // The network or server is down, not a refusal: keep the bytes and send them later.
        if (await offlineNow.queue({ name: finalName, bytes: keepBytes, version: currentVersion, saveAs })) return;
      }
      console.error("bridge.js: failed to save PDF to PHP:", err);
      showToast(`Save failed (${err.message})`, "err", 6000);
      window.alert(`Could not save the PDF to the server (${err.message})`);
    } finally {
      saving = false;
    }
  });
})();
