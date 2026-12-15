//! Help ▸ Check for updates and the check at start, through `craft_update`: the flow itself is its
//! `Updater`; this module supplies the suite and the quit path, and shows the result in
//! `craft_update`'s `CheckResultDialog`.

#[cfg(not(target_arch = "wasm32"))]
use craft_update::updater::{Action, CheckSource, Status, Updater};
#[cfg(not(target_arch = "wasm32"))]
use craft_update::{CheckResultDialog, CheckResultResponse};

use crate::PdfCraftApp;

/// Where every PdfCraft release is listed.
pub const RELEASES_PAGE: &str = "https://qaqc.bjc1994.com:4430/bjchi/home/dashboard.php?mod=pages/pdfcraft/launcher&class=program";
const BJCHI_VERSION: &str = "0.21.1-bjchi.1";
const BJCHI_MANIFEST_URL: &str = "https://qaqc.bjc1994.com:4430/bjchi/program/pdfcraft/version.json";
const BJCHI_DOWNLOAD_URL: &str = "https://qaqc.bjc1994.com:4430/bjchi/program/pdfcraft/pdfcraft.zip";

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, serde::Deserialize)]
struct BjchiManifest {
    version: String,
    #[serde(default)]
    download_url: String,
    #[serde(default)]
    notes: String,
    /// Size of the zip in bytes, for the progress bar (optional).
    #[serde(default)]
    size: u64,
    /// SHA-256 of the zip; when present the download is checked before it is installed.
    #[serde(default)]
    sha256: String,
}

/// An update being downloaded, or ready to install, inside the app.
#[cfg(not(target_arch = "wasm32"))]
struct Install {
    version: String,
    rx: std::sync::mpsc::Receiver<super::self_update::Progress>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    stage: &'static str,
    bytes: u64,
    total: u64,
    /// The unpacked build, once ready.
    ready: Option<std::path::PathBuf>,
    error: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
enum BjchiUpdateState {
    Idle,
    Checking { manual: bool },
    Available(BjchiManifest),
    UpToDate,
    Error(String),
}

/// Stands in for the network in tests.
#[cfg(not(target_arch = "wasm32"))]
pub type UpdateSource = CheckSource;

pub(crate) struct Updates {
    #[cfg(not(target_arch = "wasm32"))]
    updater: Updater,
    /// The Updates dialog is showing.
    pub(crate) open: bool,
    /// Ask for a newer release at start, unless Preferences says not to; the desktop app turns
    /// it on, so tests never reach the network.
    #[cfg(not(target_arch = "wasm32"))]
    startup_check: bool,
    #[cfg(not(target_arch = "wasm32"))]
    check_requested: bool,
    #[cfg(not(target_arch = "wasm32"))]
    has_test_source: bool,
    #[cfg(not(target_arch = "wasm32"))]
    bjchi_state: BjchiUpdateState,
    #[cfg(not(target_arch = "wasm32"))]
    bjchi_rx: Option<std::sync::mpsc::Receiver<Result<BjchiManifest, String>>>,
    #[cfg(not(target_arch = "wasm32"))]
    install: Option<Install>,
    /// How many times `on_exit` called [`Updates::exiting`].
    #[cfg(test)]
    exits: u32,
    /// Stands in for the close that a finished installation queues in the `Updater`.
    #[cfg(test)]
    close_queued: bool,
}

impl Updates {
    /// The prompt that offers a newer release, after the check at start or Help ▸ Check for
    /// updates, is open over the whole window. It isn't the Updates dialog (`open`), and it leaves
    /// the menus on.
    pub(crate) fn prompt_open(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.updater.prompt_open() || matches!(self.bjchi_state, BjchiUpdateState::Available(_)) || self.install.is_some()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            updater: Updater::new(&crate::UPDATE_APP, env!("CARGO_PKG_VERSION")),
            open: false,
            #[cfg(not(target_arch = "wasm32"))]
            startup_check: false,
            #[cfg(not(target_arch = "wasm32"))]
            check_requested: false,
            #[cfg(not(target_arch = "wasm32"))]
            has_test_source: cfg!(test),
            #[cfg(not(target_arch = "wasm32"))]
            bjchi_state: BjchiUpdateState::Idle,
            #[cfg(not(target_arch = "wasm32"))]
            bjchi_rx: None,
            #[cfg(not(target_arch = "wasm32"))]
            install: None,
            #[cfg(test)]
            exits: 0,
            #[cfg(test)]
            close_queued: false,
        }
    }
}

impl Updates {
    /// Starts the helper of an update that waits for the app to exit. Later calls do nothing.
    pub(crate) fn exiting(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.updater.start_pending_update();
        #[cfg(test)]
        {
            self.exits += 1;
        }
    }

    /// Draws the startup prompt and returns what it asks for. `can_start` is false while unsaved
    /// work holds back a ready update.
    #[cfg(not(target_arch = "wasm32"))]
    fn show_prompt(&mut self, ctx: &egui::Context, can_start: bool) -> Action {
        #[cfg(test)]
        if can_start && std::mem::take(&mut self.close_queued) {
            return Action::Close;
        }
        self.updater.show_if(ctx, can_start)
    }

    /// Asks the next frame that may close to close the app, so that a ready update installs.
    #[cfg(not(target_arch = "wasm32"))]
    fn queue_close(&mut self) {
        self.updater.restart_to_update();
        #[cfg(test)]
        {
            self.close_queued = true;
        }
    }

    /// Takes the close that a finished installation queued, so a save after Cancel does not close
    /// the app. `show_prompt` draws an open startup prompt, so this is for when none is open.
    #[cfg(not(target_arch = "wasm32"))]
    fn take_queued_close(&mut self, ctx: &egui::Context) {
        let _ = self.show_prompt(ctx, true);
    }
}

impl PdfCraftApp {
    /// Whether the app asks for a newer release on its first frame (off until the desktop app turns it on).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_startup_update_check(&mut self, on: bool) {
        self.updates.startup_check = on;
    }

    /// Replaces the network with `source` (tests).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_update_source(&mut self, source: UpdateSource) {
        self.updates.has_test_source = true;
        self.updates.updater = Updater::new(&crate::UPDATE_APP, env!("CARGO_PKG_VERSION")).with_source(source);
    }

    /// Help ▸ Check for updates: ask for the latest release and show the outcome.
    pub fn check_for_updates(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.updates.open = true;
            self.updates.check_requested = true;
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.open_url(RELEASES_PAGE);
        }
    }

    /// Starts the checks and picks up their answers (each frame).
    pub(crate) fn poll_updates(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(ctx) = self.ctx.clone() else { return };
            let at_start = std::mem::take(&mut self.updates.startup_check) && self.update_check_at_start;
            let updates = &mut self.updates;
            if updates.has_test_source {
                if std::mem::take(&mut updates.check_requested) {
                    updates.updater.check_now(&ctx);
                } else if at_start {
                    updates.updater.check_at_start(&ctx);
                }
                updates.updater.tick(&ctx);
                return;
            }
            let manual = std::mem::take(&mut updates.check_requested);
            if manual || at_start {
                updates.bjchi_state = BjchiUpdateState::Checking { manual };
                let (tx, rx) = std::sync::mpsc::channel();
                updates.bjchi_rx = Some(rx);
                let wake = ctx.clone();
                std::thread::spawn(move || {
                    let res = fetch_bjchi_manifest();
                    let _ = tx.send(res);
                    wake.request_repaint();
                });
            }
            if let Some(install) = &mut updates.install {
                use super::self_update::Progress;
                while let Ok(p) = install.rx.try_recv() {
                    match p {
                        Progress::Downloading { bytes, total } => {
                            install.stage = "Downloading";
                            install.bytes = bytes;
                            install.total = total;
                        }
                        Progress::Checking => install.stage = "Checking the download",
                        Progress::Unpacking => install.stage = "Unpacking",
                        Progress::Ready(root) => {
                            install.stage = "Ready";
                            install.ready = Some(root);
                        }
                        Progress::Failed(e) => install.error = Some(e),
                    }
                }
            }
            if let Some(rx) = &updates.bjchi_rx
                && let Ok(res) = rx.try_recv()
            {
                let manual_check = matches!(updates.bjchi_state, BjchiUpdateState::Checking { manual: true });
                updates.bjchi_rx = None;
                match res {
                    Ok(m) if !m.version.trim().is_empty() && m.version.trim() != BJCHI_VERSION => {
                        updates.bjchi_state = BjchiUpdateState::Available(m);
                        updates.open = false;
                    }
                    Ok(_) => {
                        updates.bjchi_state = if manual_check { BjchiUpdateState::UpToDate } else { BjchiUpdateState::Idle };
                        updates.open = manual_check;
                    }
                    Err(e) => {
                        updates.bjchi_state = if manual_check { BjchiUpdateState::Error(e) } else { BjchiUpdateState::Idle };
                        updates.open = manual_check;
                    }
                }
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch_bjchi_manifest() -> Result<BjchiManifest, String> {
    let mut cmd = std::process::Command::new("curl.exe");
    cmd.args(["-fsSL", "--max-time", "5", BJCHI_MANIFEST_URL]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("Update check failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("Server returned {}", out.status));
    }
    serde_json::from_slice::<BjchiManifest>(&out.stdout).map_err(|e| format!("Invalid update manifest: {e}"))
}

/// The startup prompt, and the Updates dialog that answers Help ▸ Check for updates.
pub(crate) fn dialog(app: &mut PdfCraftApp, ctx: &egui::Context) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !app.updates.has_test_source {
            show_bjchi_update_ui(app, ctx);
            return;
        }
        // The restart helper is scheduled before the app closes, so no update starts over unsaved work.
        let clean = app.first_dirty().is_none();
        match app.updates.show_prompt(ctx, clean) {
            Action::None => {}
            Action::OpenUrl(url) => app.open_url(&url),
            Action::Close => {
                app.request_quit(ctx);
            }
        }
        // A requested check that found a release is answered by the prompt, not by this dialog.
        if app.updates.open && !app.updates.check_requested && matches!(app.updates.updater.status(), Status::Idle) {
            app.updates.open = false;
        }
        if app.updates.open {
            let dialog = CheckResultDialog::new(&crate::UPDATE_APP, env!("CARGO_PKG_VERSION"));
            let response = dialog.show(ctx, app.updates.updater.status());
            answer_result(app, ctx, response);
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (app, ctx);
}

#[cfg(not(target_arch = "wasm32"))]
fn show_bjchi_update_ui(app: &mut PdfCraftApp, ctx: &egui::Context) {
    show_install_window(app, ctx);
    let state = app.updates.bjchi_state.clone();
    match state {
        BjchiUpdateState::Idle => {}
        BjchiUpdateState::Checking { manual } => {
            if manual && app.updates.open {
                egui::Window::new("PdfCraft (BJCHI) — Updates")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label("Checking BJCHI server for updates...");
                        ui.add_space(6.0);
                        if ui.button("Close").clicked() {
                            app.updates.open = false;
                        }
                    });
            }
        }
        BjchiUpdateState::Available(m) => {
            let mut dismiss = false;
            let mut download_url = None;
            egui::Window::new("PdfCraft (BJCHI) — Update Available")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.label(egui::RichText::new(format!("v{BJCHI_VERSION} → v{}", m.version.trim())).strong());
                    ui.add_space(4.0);
                    if !m.notes.trim().is_empty() {
                        ui.label(m.notes.trim());
                    } else {
                        ui.label("A new BJCHI build is ready to download.");
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Later").clicked() {
                            dismiss = true;
                        }
                        if ui.button("Download and install").clicked() {
                            let url = if m.download_url.trim().is_empty() {
                                BJCHI_DOWNLOAD_URL.to_owned()
                            } else {
                                m.download_url.trim().to_owned()
                            };
                            download_url = Some((url, m.clone()));
                            dismiss = true;
                        }
                    });
                });
            if let Some((url, m)) = download_url {
                if cfg!(target_os = "windows") {
                    start_install_download(app, ctx, &url, &m);
                } else {
                    app.open_url(&url);
                }
            }
            if dismiss {
                app.updates.bjchi_state = BjchiUpdateState::Idle;
                app.updates.open = false;
            }
        }
        BjchiUpdateState::UpToDate => {
            if app.updates.open {
                egui::Window::new("PdfCraft (BJCHI) — Updates")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label(format!("You are on the latest BJCHI version ({BJCHI_VERSION})."));
                        ui.add_space(6.0);
                        if ui.button("OK").clicked() {
                            app.updates.bjchi_state = BjchiUpdateState::Idle;
                            app.updates.open = false;
                        }
                    });
            }
        }
        BjchiUpdateState::Error(e) => {
            if app.updates.open {
                egui::Window::new("PdfCraft (BJCHI) — Updates")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label(format!("Could not check BJCHI updates: {e}"));
                        ui.add_space(6.0);
                        if ui.button("Close").clicked() {
                            app.updates.bjchi_state = BjchiUpdateState::Idle;
                            app.updates.open = false;
                        }
                    });
            }
        }
    }
}

/// Starts downloading the update in the background; the window shows how far it got.
#[cfg(not(target_arch = "wasm32"))]
fn start_install_download(app: &mut PdfCraftApp, ctx: &egui::Context, url: &str, m: &BjchiManifest) {
    use super::self_update::{Job, run};
    let job = Job { url: url.to_owned(), version: m.version.trim().to_owned(), size: m.size, sha256: m.sha256.clone() };
    let (tx, rx) = std::sync::mpsc::channel();
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (flag, wake, version) = (cancel.clone(), ctx.clone(), job.version.clone());
    std::thread::spawn(move || run(&job, &tx, &flag, &wake));
    app.updates.install = Some(Install { version, rx, cancel, stage: "Starting", bytes: 0, total: 0, ready: None, error: None });
}

/// The window of an update in progress: a progress bar while it downloads, then the restart.
/// The app restarts by itself once the update is ready and nothing is unsaved; with unsaved work
/// it asks to save first and restarts when that is done.
#[cfg(not(target_arch = "wasm32"))]
fn show_install_window(app: &mut PdfCraftApp, ctx: &egui::Context) {
    let Some(install) = &app.updates.install else { return };
    let (version, stage, bytes, total, ready, error) = (install.version.clone(), install.stage, install.bytes, install.total, install.ready.clone(), install.error.clone());
    let mut close = false;
    egui::Window::new("PdfCraft (BJCHI) — Updating")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(egui::RichText::new(format!("Updating to v{version}")).strong());
            ui.add_space(6.0);
            if let Some(e) = &error {
                ui.colored_label(ui.visuals().error_fg_color, format!("The update was not installed: {e}"));
                ui.label("Your documents and the installed version are unchanged.");
                ui.add_space(8.0);
                close = ui.button("Close").clicked();
            } else if ready.is_some() {
                if app.first_dirty().is_some() {
                    ui.label("The update is ready. Save your open documents, then restart.");
                } else {
                    ui.label("The update is ready. Restarting…");
                }
                ui.add_space(8.0);
                // Enabled only with nothing unsaved; the restart itself happens below.
                ui.add_enabled(app.first_dirty().is_none(), egui::Button::new("Restart now"));
            } else {
                let fraction = if total > 0 { (bytes as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
                let mb = |n: u64| n as f64 / 1_048_576.0;
                let text = if stage == "Downloading" && total > 0 {
                    format!("Downloading {:.1} of {:.1} MB", mb(bytes), mb(total))
                } else if stage == "Downloading" {
                    format!("Downloading {:.1} MB", mb(bytes))
                } else {
                    format!("{stage}…")
                };
                let bar = if stage == "Downloading" && total > 0 { egui::ProgressBar::new(fraction).text(text) } else { egui::ProgressBar::new(1.0).animate(true).text(text) };
                ui.add(bar);
                ui.add_space(8.0);
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            }
        });
    if close {
        if let Some(install) = app.updates.install.take() {
            install.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        return;
    }
    // Restart by itself when the update is ready and nothing is unsaved.
    if let Some(root) = ready
        && app.first_dirty().is_none()
    {
        let work = root.parent().and_then(|p| p.parent()).map(std::path::Path::to_path_buf).unwrap_or_else(|| root.clone());
        match super::self_update::start_install(&work, &root) {
            Ok(()) => {
                app.updates.install = None;
                app.request_quit(ctx);
            }
            Err(e) => {
                if let Some(install) = &mut app.updates.install {
                    install.ready = None;
                    install.error = Some(e);
                }
            }
        }
    }
}

/// Carries out the answer to the Updates dialog.
#[cfg(not(target_arch = "wasm32"))]
fn answer_result(app: &mut PdfCraftApp, ctx: &egui::Context, response: CheckResultResponse) {
    match response {
        CheckResultResponse::None => {}
        CheckResultResponse::Close => {
            app.updates.open = false;
            app.updates.updater.dismiss_status();
        }
        CheckResultResponse::CheckAgain => app.updates.check_requested = true,
        CheckResultResponse::RestartToUpdate => restart_to_update(app, ctx),
    }
}

/// Restart to Update. With unsaved changes the Updates dialog closes and the quit path asks about
/// them; Cancel there leaves the update ready. An open startup prompt keeps its own Restart to
/// Update and save-first note, so the app stays open.
#[cfg(not(target_arch = "wasm32"))]
fn restart_to_update(app: &mut PdfCraftApp, ctx: &egui::Context) {
    if app.first_dirty().is_none() {
        app.updates.queue_close();
        return;
    }
    app.updates.open = false;
    app.updates.updater.dismiss_status();
    if app.updates.updater.prompt_open() {
        return;
    }
    app.updates.take_queued_close(ctx);
    app.request_quit(ctx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CloseRequest;
    use crate::editing::SaveTarget;
    use eframe::App as _;
    use pdfcraft_engine::{Edit, FieldValue};
    use std::path::PathBuf;
    use std::sync::Arc;

    /// An app with one open document holding a form, and with `dirty` an unsaved change to it.
    fn app(dirty: bool) -> PdfCraftApp {
        let mut app = PdfCraftApp::new();
        app.open_bytes("source.pdf", None, include_bytes!("../../tests/data/form.pdf").to_vec()).unwrap();
        if dirty {
            assert!(app.apply_edit(Edit::SetFieldValue { name: "name".into(), value: FieldValue::Text("Changed".into()) }));
            assert!(app.first_dirty().is_some());
        }
        app.updates.open = true;
        app
    }

    /// An app with an unsaved change to a document in a new temporary folder, which Save writes
    /// without asking where. Returns the document's path too.
    fn app_with_file(test: &str) -> (PdfCraftApp, PathBuf) {
        let dir = std::env::temp_dir().join(format!("pdfcraft-ui-updates-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("source.pdf");
        let bytes = include_bytes!("../../tests/data/form.pdf").to_vec();
        std::fs::write(&path, &bytes).unwrap();
        let mut app = PdfCraftApp::new();
        app.open_bytes("source.pdf", Some(path.to_string_lossy().into_owned()), bytes).unwrap();
        assert!(app.apply_edit(Edit::SetFieldValue { name: "name".into(), value: FieldValue::Text("Changed".into()) }));
        app.updates.open = true;
        (app, path)
    }

    #[test]
    fn restart_to_update_with_unsaved_changes_opens_the_save_prompt() {
        let mut app = app(true);
        let ctx = egui::Context::default();
        answer_result(&mut app, &ctx, CheckResultResponse::RestartToUpdate);
        assert!(!app.updates.open, "the modal Updates dialog closes");
        assert_eq!(app.close_request, Some(CloseRequest::Quit), "the save prompt opens");
        assert!(!app.allow_quit);
        app.resolve_close(&ctx, None);
        assert!(app.close_request.is_none(), "Cancel closes the prompt");
        assert!(!app.allow_quit, "Cancel keeps the app open");
    }

    #[test]
    fn restart_to_update_with_unsaved_changes_dismisses_the_check_result() {
        let mut app = app(true);
        app.set_update_source(Arc::new(|| Ok(None)));
        let ctx = egui::Context::default();
        app.updates.updater.check_now(&ctx);
        assert!(!matches!(app.updates.updater.status(), Status::Idle));
        answer_result(&mut app, &ctx, CheckResultResponse::RestartToUpdate);
        assert!(matches!(app.updates.updater.status(), Status::Idle));
    }

    #[test]
    fn saving_at_the_restart_prompt_writes_the_file_and_quits() {
        let (mut app, path) = app_with_file("save");
        let ctx = egui::Context::default();
        answer_result(&mut app, &ctx, CheckResultResponse::RestartToUpdate);
        app.resolve_close(&ctx, Some(true));
        assert!(app.allow_quit, "the app quits once the document is saved");

        let mut reopened = PdfCraftApp::new();
        reopened.open_bytes("source.pdf", Some(path.to_string_lossy().into_owned()), std::fs::read(&path).unwrap()).unwrap();
        let doc = reopened.session.get(reopened.views[0].id).unwrap();
        let name = doc.form.iter().find(|f| f.name == "name").and_then(|f| f.value.first().cloned());
        assert_eq!(name.as_deref(), Some("Changed"), "the change is in the file");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn saving_after_canceling_the_restart_keeps_the_app_open() {
        let (mut app, path) = app_with_file("cancel");
        app.updates.close_queued = true;
        let ctx = egui::Context::default();
        answer_result(&mut app, &ctx, CheckResultResponse::RestartToUpdate);
        app.resolve_close(&ctx, None);
        assert!(app.save_active(SaveTarget::InPlace));
        assert!(app.first_dirty().is_none());
        dialog(&mut app, &ctx);
        assert!(!app.allow_quit, "the save does not close the app");
        assert!(app.close_request.is_none());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn restart_to_update_with_nothing_unsaved_leaves_the_close_to_the_updater() {
        let mut app = app(false);
        let ctx = egui::Context::default();
        answer_result(&mut app, &ctx, CheckResultResponse::RestartToUpdate);
        assert!(app.updates.open, "the dialog stays until the updater closes the app");
        assert!(app.close_request.is_none());
        assert!(!app.allow_quit);
        dialog(&mut app, &ctx);
        assert!(app.allow_quit, "the next frame closes the app");
    }

    #[test]
    fn restart_to_update_with_the_startup_prompt_open_leaves_the_app_open() {
        let mut app = app(true);
        app.updates.updater.offer(craft_update::Release {
            tag: "v99.0.0".into(),
            version: craft_update::parse_version("99.0.0"),
            name: "PdfCraft 99.0.0".into(),
            html_url: "https://github.com/storytold/pdfcraft/releases/tag/v99.0.0".into(),
            ..Default::default()
        });
        assert!(app.updates.updater.prompt_open());
        answer_result(&mut app, &egui::Context::default(), CheckResultResponse::RestartToUpdate);
        assert!(!app.updates.open, "the result dialog closes");
        assert!(app.updates.updater.prompt_open(), "the prompt stays");
        assert!(app.close_request.is_none(), "the prompt carries the restart");
    }

    #[test]
    fn on_exit_calls_the_update_exit_hook_once() {
        let mut app = PdfCraftApp::new();
        app.on_exit(None);
        assert_eq!(app.updates.exits, 1);
    }
}
