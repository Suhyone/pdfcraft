//! Downloads a new build of the company fork inside the app, unpacks it and restarts into it,
//! so people no longer fetch a zip by hand and unpack it themselves.
//!
//! The work runs on a thread and reports through a channel; the app draws the progress. Nothing
//! here touches the installed files: the new build is unpacked beside them, and only after the app
//! has quit does a small script copy it over the installation and start it again. A failure at any
//! step leaves the installed app as it was.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

/// What the download thread tells the window.
#[derive(Debug)]
pub(crate) enum Progress {
    /// Bytes of the zip downloaded so far, and the total when the server said (0: unknown).
    Downloading { bytes: u64, total: u64 },
    Checking,
    Unpacking,
    /// The new build is unpacked in this folder, ready to be copied over the installation.
    Ready(PathBuf),
    Failed(String),
}

/// What to download and how to check it.
#[derive(Clone, Debug)]
pub(crate) struct Job {
    pub url: String,
    pub version: String,
    /// Size from the manifest, when it has one (0: ask the server).
    pub size: u64,
    /// Expected SHA-256 of the zip, when the manifest has one.
    pub sha256: String,
}

fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// The `Content-Length` of the last response in `headers` (a redirect has several).
pub(crate) fn content_length(headers: &str) -> u64 {
    headers
        .lines()
        .filter_map(|l| {
            let (name, value) = l.split_once(':')?;
            name.trim().eq_ignore_ascii_case("content-length").then(|| value.trim().parse::<u64>().ok()).flatten()
        })
        .next_back()
        .unwrap_or(0)
}

/// The folder holding the app inside an unpacked build: `dir` itself, or its only subfolder,
/// where `exe_name` is.
pub(crate) fn find_app_root(dir: &Path, exe_name: &str) -> Option<PathBuf> {
    if dir.join(exe_name).is_file() {
        return Some(dir.to_path_buf());
    }
    let mut found = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() && path.join(exe_name).is_file() {
            if found.is_some() {
                return None;
            }
            found = Some(path);
        }
    }
    found
}

/// `s` as a PowerShell single-quoted string.
pub(crate) fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// The script that waits for the app to exit, copies the new build over the installation and
/// starts the app again. It starts the app even when the copy fails (no rights to the folder), so
/// a failed update still opens the old version.
pub(crate) fn install_script(pid: u32, source: &Path, dest: &Path, exe: &Path, log: &Path) -> String {
    let (source, dest, exe, log) = (ps_quote(&source.to_string_lossy()), ps_quote(&dest.to_string_lossy()), ps_quote(&exe.to_string_lossy()), ps_quote(&log.to_string_lossy()));
    format!(
        "$ErrorActionPreference = 'Continue'\r\n\
         try {{ Wait-Process -Id {pid} -Timeout 120 -ErrorAction SilentlyContinue }} catch {{}}\r\n\
         $copied = $false\r\n\
         for ($i = 0; $i -lt 40 -and -not $copied; $i++) {{\r\n\
           try {{ Copy-Item -Path (Join-Path {source} '*') -Destination {dest} -Recurse -Force -ErrorAction Stop; $copied = $true }}\r\n\
           catch {{ Add-Content -Path {log} -Value ($_.Exception.Message); Start-Sleep -Seconds 1 }}\r\n\
         }}\r\n\
         if (-not $copied) {{ Add-Content -Path {log} -Value 'update not installed' }}\r\n\
         Start-Process -FilePath {exe}\r\n"
    )
}

/// Starts the installation script and returns, so the app can quit. The script lives in the
/// update folder `work`.
#[cfg(target_os = "windows")]
pub(crate) fn start_install(work: &Path, source: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| format!("can't find the running app: {e}"))?;
    let dest = exe.parent().ok_or("the app has no folder")?.to_path_buf();
    let script = work.join("install-update.ps1");
    let log = work.join("install-update.log");
    std::fs::write(&script, install_script(std::process::id(), source, &dest, &exe, &log)).map_err(|e| format!("can't write the update script: {e}"))?;
    Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"])
        .arg(&script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // No window, and its own process group so it outlives the app.
        .creation_flags(0x0800_0000 | 0x0000_0200)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("can't start the update script: {e}"))
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn start_install(_work: &Path, _source: &Path) -> Result<(), String> {
    Err("installing updates inside the app is only available on Windows".into())
}

/// Where the update for `version` is unpacked.
pub(crate) fn work_dir(version: &str) -> PathBuf {
    let safe: String = version.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    std::env::temp_dir().join(format!("pdfcraft-update-{safe}"))
}

/// Downloads, checks and unpacks `job`, reporting to `tx`; `wake` redraws the window. Stops early
/// when `cancel` is set.
pub(crate) fn run(job: &Job, tx: &Sender<Progress>, cancel: &Arc<AtomicBool>, wake: &egui::Context) {
    let send = |p: Progress| {
        let _ = tx.send(p);
        wake.request_repaint();
    };
    match download_and_unpack(job, &send, cancel) {
        Ok(root) => send(Progress::Ready(root)),
        Err(e) => send(Progress::Failed(e)),
    }
}

fn download_and_unpack(job: &Job, send: &dyn Fn(Progress), cancel: &Arc<AtomicBool>) -> Result<PathBuf, String> {
    let work = work_dir(&job.version);
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("can't create {}: {e}", work.display()))?;
    let zip = work.join("update.zip");
    let total = if job.size > 0 { job.size } else { head_length(&job.url) };
    send(Progress::Downloading { bytes: 0, total });
    let mut cmd = Command::new("curl.exe");
    cmd.args(["-fsSL", "--retry", "3", "--connect-timeout", "15", "-o"]).arg(&zip).arg(&job.url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = hidden(&mut cmd).spawn().map_err(|e| format!("can't start the download: {e}"))?;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("cancelled".into());
        }
        match child.try_wait().map_err(|e| format!("download failed: {e}"))? {
            Some(status) if status.success() => break,
            Some(status) => return Err(format!("the server did not send the update ({status})")),
            None => {
                let bytes = std::fs::metadata(&zip).map(|m| m.len()).unwrap_or(0);
                send(Progress::Downloading { bytes, total });
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
    let bytes = std::fs::metadata(&zip).map(|m| m.len()).unwrap_or(0);
    if bytes == 0 || (job.size > 0 && bytes != job.size) {
        return Err(format!("the download is incomplete ({bytes} bytes)"));
    }
    send(Progress::Checking);
    if !job.sha256.trim().is_empty() {
        let got = sha256_of(&zip)?;
        if !got.eq_ignore_ascii_case(job.sha256.trim()) {
            return Err("the downloaded file does not match its checksum, so it was not installed".into());
        }
    }
    send(Progress::Unpacking);
    let out = work.join("new");
    std::fs::create_dir_all(&out).map_err(|e| format!("can't create {}: {e}", out.display()))?;
    let mut tar = Command::new("tar.exe");
    tar.arg("-xf").arg(&zip).arg("-C").arg(&out).stdin(Stdio::null()).stdout(Stdio::null());
    let result = hidden(&mut tar).output().map_err(|e| format!("can't unpack the update: {e}"))?;
    if !result.status.success() {
        return Err(format!("can't unpack the update: {}", String::from_utf8_lossy(&result.stderr).trim()));
    }
    let exe_name = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "pdfcraft.exe".into());
    find_app_root(&out, &exe_name).ok_or_else(|| format!("the update has no {exe_name}, so it was not installed"))
}

fn head_length(url: &str) -> u64 {
    let mut cmd = Command::new("curl.exe");
    cmd.args(["-fsIL", "--max-time", "8", url]);
    hidden(&mut cmd).output().ok().filter(|o| o.status.success()).map_or(0, |o| content_length(&String::from_utf8_lossy(&o.stdout)))
}

fn sha256_of(path: &Path) -> Result<String, String> {
    let mut cmd = Command::new("certutil.exe");
    cmd.args(["-hashfile"]).arg(path).arg("SHA256");
    let out = hidden(&mut cmd).output().map_err(|e| format!("can't check the download: {e}"))?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.split_whitespace().collect::<String>())
        .find(|l| l.len() == 64 && l.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(|| "can't check the download".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own under the system temp folder, removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn scratch() -> Scratch {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("pdfcraft-selfupdate-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    #[test]
    fn content_length_takes_the_last_response_of_a_redirect() {
        let headers = "HTTP/1.1 302 Found\r\nContent-Length: 0\r\n\r\nHTTP/2 200\r\ncontent-length: 52428800\r\n\r\n";
        assert_eq!(content_length(headers), 52_428_800);
        assert_eq!(content_length("HTTP/1.1 200 OK\r\n"), 0);
    }

    #[test]
    fn the_app_is_found_at_the_top_or_in_one_subfolder_only() {
        let top = scratch();
        std::fs::write(top.path().join("pdfcraft.exe"), b"x").unwrap();
        assert_eq!(find_app_root(top.path(), "pdfcraft.exe").as_deref(), Some(top.path()));
        let nested = scratch();
        std::fs::create_dir(nested.path().join("PdfCraft")).unwrap();
        std::fs::write(nested.path().join("PdfCraft").join("pdfcraft.exe"), b"x").unwrap();
        assert_eq!(find_app_root(nested.path(), "pdfcraft.exe"), Some(nested.path().join("PdfCraft")));
        let none = scratch();
        std::fs::write(none.path().join("readme.txt"), b"x").unwrap();
        assert_eq!(find_app_root(none.path(), "pdfcraft.exe"), None);
        let two = scratch();
        for d in ["a", "b"] {
            std::fs::create_dir(two.path().join(d)).unwrap();
            std::fs::write(two.path().join(d).join("pdfcraft.exe"), b"x").unwrap();
        }
        assert_eq!(find_app_root(two.path(), "pdfcraft.exe"), None, "two candidates are ambiguous, so nothing is installed");
    }

    #[test]
    fn the_script_quotes_paths_and_starts_the_app_even_when_the_copy_fails() {
        let script = install_script(42, Path::new("C:\\Temp\\it's\\new"), Path::new("C:\\App Dir"), Path::new("C:\\App Dir\\pdfcraft.exe"), Path::new("C:\\Temp\\log.txt"));
        assert!(script.contains("'C:\\Temp\\it''s\\new'"), "{script}");
        assert!(script.contains("Wait-Process -Id 42"));
        let copy = script.find("Copy-Item").unwrap();
        let start = script.find("Start-Process").unwrap();
        assert!(copy < start, "copy first, then start");
        assert!(script.contains("update not installed"), "a failed copy is logged, not silent");
        assert!(!script[start..].contains("Copy-Item"), "the start is unconditional");
    }

    /// The whole download, check and unpack path against a local file standing in for the server.
    #[cfg(target_os = "windows")]
    #[test]
    fn a_zip_is_downloaded_checked_and_unpacked_and_a_bad_checksum_is_refused() {
        let src = scratch();
        let app = src.path().join("PdfCraft");
        std::fs::create_dir(&app).unwrap();
        let exe_name = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        std::fs::write(app.join(&exe_name), b"new build").unwrap();
        let zip = src.path().join("pdfcraft.zip");
        let made = Command::new("tar.exe").args(["-a", "-c", "-f"]).arg(&zip).arg("-C").arg(src.path()).arg("PdfCraft").status().unwrap();
        assert!(made.success());
        let url = format!("file:///{}", zip.to_string_lossy().replace('\\', "/"));
        let wake = egui::Context::default();
        let go = |version: &str, sha256: &str| {
            let (tx, rx) = std::sync::mpsc::channel();
            let job = Job { url: url.clone(), version: version.into(), size: 0, sha256: sha256.into() };
            run(&job, &tx, &Arc::new(AtomicBool::new(false)), &wake);
            rx.try_iter().collect::<Vec<_>>()
        };
        let got = go("test-ok-1", "");
        let Some(Progress::Ready(root)) = got.last() else { panic!("{got:?}") };
        assert_eq!(std::fs::read(root.join(&exe_name)).unwrap(), b"new build");
        let wrong = go("test-bad-1", &"0".repeat(64));
        assert!(matches!(wrong.last(), Some(Progress::Failed(e)) if e.contains("checksum")), "{wrong:?}");
        let _ = std::fs::remove_dir_all(work_dir("test-ok-1"));
        let _ = std::fs::remove_dir_all(work_dir("test-bad-1"));
    }
}
