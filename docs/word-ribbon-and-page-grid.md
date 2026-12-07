# Word-style ribbon and pages per row

## What changed
1. **Pages per row** (Pages panel, left side)
   - The "Thumbnail size" slider now sets pages per row, 1 to 5 (never more than 5): slide right for more. The old zoom and +/- buttons are gone.
   - With 2–5 per row the thumbnails share the panel width, so **drag the panel's edge left/right** to make them bigger or smaller. With 1 per row the old size slider still works.
   - Click, Ctrl/Shift multi-select, right-click menu and drag-to-move work as before; the drop marker is a vertical bar between thumbnails in a grid.
   - Setting is kept per document view. Code: `panels/pages.rs`, `canvas/zoom.rs` (`thumbnail_cols`).
2. **Ribbon** (below the existing menu/mode bar; `crates/ui-egui/src/ribbon.rs`)
   - Tabs: **Home** (File, Edit, Tools, Pages), **Insert** (Content, Draw), **Review** (Markup, Comments, Redact), **View** (Layout, Zoom, Window).
   - Click a tab to open it; click the open tab again (or the arrow at the right) to fold the ribbon, like Word.
   - Every button runs a command from the shared registry, so the old menus, hotbar and **all keyboard shortcuts are unchanged**. Greyed buttons are commands not available right now.
   - `PdfCraftApp::show_ribbon` is off in `new()` (so layout tests keep their geometry); the desktop and web apps turn it on.
   - To move a button, edit the `TABS` table in `ribbon.rs` (use command ids from `crates/engine/src/commands.rs`).

3. **Drag pages out as a PDF** (Windows desktop)
   - Select pages in the Pages panel, drag them out of the PdfCraft window, drop in an Explorer folder: a PDF of just those pages (`<name> (pages 3-6).pdf`) is created there. Esc cancels.
   - Code: `crates/dragout` (OLE drag source). It is the one crate that uses `unsafe` (the workspace forbids it elsewhere); the owner approved this exception. It holds only the OLE calls; other platforms get a clear error.
   - The file is first written to `%TEMP%\pdfcraft-drag`.

## Not done / not verified
- Not looked at on screen. Checked: `pdfcraft-ui-egui` lib tests (1030 pass), clippy `-D warnings`, fmt. The `it` integration tests show 49 failures, 50 without my change (already failing before).
- Dragging out is **not** available in the browser/web build (a browser tab can't start an OS drag from the canvas; it needs a separate JS approach). Not tested: actual drop into an Explorer folder (the drag starts and the PDF is made; checked by hand against a non-accepting window).
- Reference programs `q_pen` (server) and `dist-pdf-tool` were not read; button choice follows the screenshot.
- No automation (CLI/MCP) tool yet for "pages per row" and no `parity/` entry; new labels have no translations yet (English shown).
- `assets/fonts/company/` was copied into this worktree to build (git-ignored, not committed).
