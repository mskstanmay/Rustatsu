//! Updates from the releases on GitHub. Kotatsu's `AppUpdateRepository` only offers the new file; here the
//! app replaces itself, because it is a single file without an installer.
//!
//! The running program cannot be overwritten on Windows, but renamed. So the new file is downloaded and checked
//! first, then the old one steps aside as `<name>.old` and is deleted at the next start.
//!
//! On Android only the system can replace an app: it gets the new file and asks the user. It refuses files that are
//! not signed with the same key as the installed app.

#[cfg(desktop)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
#[cfg(desktop)]
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, State};

use crate::commands::CmdResult;
use crate::state::AppState;

/// On unless the user switched it off.
pub const AUTO_UPDATE: &str = "auto_update";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The newest release that is neither a draft nor a preview.
const LATEST: &str = "https://api.github.com/repos/mskstanmay/Rustatsu/releases/latest";
const DOWNLOADS: &str = "https://github.com/mskstanmay/Rustatsu/releases/download/";
/// Without a version in it, because the file keeps its name when it is replaced.
const ASSET: &str = if cfg!(target_os = "android") {
    "Rustatsu.apk"
} else {
    "Rustatsu.exe"
};
/// How the file has to begin.
const MAGIC: &[u8] = if cfg!(target_os = "android") { b"PK" } else { b"MZ" };
/// What cargo calls the program. Someone's own build is not replaced by the published one.
#[cfg(desktop)]
const OWN_BUILD: &str = "rustatsu-app";
/// Makes the program print its version and end, see [`try_out`].
pub const VERSION_FLAG: &str = "--version";
const MAX_SIZE: usize = 300 * 1024 * 1024;

#[derive(Default)]
pub struct Updater {
    /// One download at a time.
    working: tokio::sync::Mutex<()>,
    /// The version that is in place and starts next time.
    ready: Mutex<Option<String>>,
    #[cfg_attr(mobile, allow(dead_code))]
    restart: AtomicBool,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    /// `sha256:<hex>`, computed by GitHub.
    digest: Option<String>,
}

#[derive(Serialize)]
pub struct UpdateState {
    version: &'static str,
    /// Whether this copy of the app can replace itself.
    supported: bool,
    ready: Option<String>,
}

/// Development aid: `RUSTATSU_TEST_UPDATES=http://127.0.0.1:<port>` stands in for GitHub. Only in debug builds with
/// a test library, like the other ones.
fn test_server() -> Option<String> {
    if !cfg!(debug_assertions) || std::env::var_os("RUSTATSU_DATA_DIR").is_none() {
        return None;
    }
    std::env::var("RUSTATSU_TEST_UPDATES").ok()
}

/// Whether this copy of the app can be replaced.
#[cfg(desktop)]
fn supported() -> bool {
    program().is_some()
}

/// Debug builds are signed with another key, so the published file could not replace them.
#[cfg(mobile)]
fn supported() -> bool {
    !cfg!(debug_assertions)
}

/// The file to replace, if this copy may be replaced.
#[cfg(desktop)]
fn program() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let published = cfg!(all(windows, not(debug_assertions))) && program.file_stem()? != OWN_BUILD;
    (published || test_server().is_some()).then_some(program)
}

/// `v1.2.3` → its numbers.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.trim().trim_start_matches('v').split('.');
    let mut next = || parts.next()?.parse().ok();
    let numbers = [next()?, next()?, next()?];
    parts.next().is_none().then_some(numbers)
}

fn is_newer(tag: &str, than: &str) -> bool {
    matches!((numbers(tag), numbers(than)), (Some(new), Some(now)) if new > now)
}

/// Whether `file` is what GitHub says it is, and a program.
fn is_intact(file: &[u8], digest: &str) -> bool {
    let actual: String = Sha256::digest(file).iter().map(|b| format!("{b:02x}")).collect();
    file.starts_with(MAGIC)
        && digest
            .strip_prefix("sha256:")
            .is_some_and(|expected| expected.eq_ignore_ascii_case(&actual))
}

#[cfg(desktop)]
fn beside(program: &Path, ending: &str) -> PathBuf {
    let mut name = program.file_name().unwrap_or_default().to_owned();
    name.push(ending);
    program.with_file_name(name)
}

/// Asks the downloaded program for its version, before the working one makes room for it. This notices files that
/// Windows or a virus scanner refuses to start, and a release with the wrong file, which would be installed forever.
#[cfg(desktop)]
fn try_out(new: &Path, version: &str) -> Result<(), String> {
    let mut child = std::process::Command::new(new)
        .arg(VERSION_FLAG)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("The new version does not start on this computer: {e}"))?;
    for _ in 0..300 {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            let output = child.wait_with_output().map_err(|e| e.to_string())?;
            let answer = String::from_utf8_lossy(&output.stdout);
            return if output.status.success() && answer.trim() == version {
                Ok(())
            } else {
                Err(format!("The file of version {version} is not that version"))
            };
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("The new version does not start on this computer".into())
}

/// Puts `new` in the place of `program`. If that fails, everything is as before.
#[cfg(desktop)]
fn swap(program: &Path, new: &Path) -> std::io::Result<()> {
    let old = beside(program, ".old");
    std::fs::rename(program, &old)?;
    std::fs::rename(new, program).inspect_err(|_| {
        let _ = std::fs::rename(&old, program);
    })
}

#[cfg(desktop)]
fn install(program: &Path, file: &[u8], version: &str) -> Result<(), String> {
    let new = beside(program, ".new");
    let unsaved = |e| format!("The new version could not be saved: {e}");
    let installed = std::fs::write(&new, file)
        .map_err(unsaved)
        .and_then(|()| try_out(&new, version))
        .and_then(|()| swap(program, &new).map_err(unsaved));
    if installed.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    installed
}

/// The downloaded app, in a folder that the system's installer may read (`file_paths.xml`).
#[cfg(mobile)]
fn package(app: &AppHandle) -> Result<PathBuf, String> {
    let cache = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    Ok(cache.join("update").join(ASSET))
}

/// Keeps the new version for [`restart_app`].
#[cfg(mobile)]
fn put_in_place(app: &AppHandle, file: &[u8], _version: &str) -> Result<(), String> {
    let package = package(app)?;
    package
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&package, file))
        .map_err(|e| format!("The new version could not be saved: {e}"))
}

#[cfg(desktop)]
fn put_in_place(_app: &AppHandle, file: &[u8], version: &str) -> Result<(), String> {
    let program = program().ok_or("This copy of Rustatsu does not update itself")?;
    install(&program, file, version)
}

/// Removes what was downloaded for the last update.
#[cfg(mobile)]
pub fn clean_up(app: &AppHandle) {
    if let Ok(package) = package(app) {
        let _ = std::fs::remove_file(package);
    }
}

/// Removes the previous version. It may still be closing, right after an update.
#[cfg(desktop)]
pub fn clean_up(_app: &AppHandle) {
    let Some(old) = program().map(|p| beside(&p, ".old")).filter(|p| p.exists()) else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        for _ in 0..10 {
            match tokio::fs::remove_file(&old).await {
                Ok(()) => return tracing::info!("updated to {VERSION}"),
                Err(e) => tracing::debug!("the previous version is still there: {e}"),
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    });
}

impl Updater {
    fn ready(&self) -> Option<String> {
        self.ready.lock().ok()?.clone()
    }
}

#[tauri::command]
pub fn update_state(state: State<'_, AppState>) -> UpdateState {
    UpdateState {
        version: VERSION,
        supported: supported(),
        ready: state.updater.ready(),
    }
}

/// Looks for a newer release and puts it in place. Returns its version, `None` if there is none.
#[tauri::command]
pub async fn update_app(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Option<String>> {
    if !supported() {
        return Err("This copy of Rustatsu does not update itself".into());
    }
    let _guard = state.updater.working.lock().await;
    if let Some(version) = state.updater.ready() {
        return Ok(Some(version));
    }
    let http = state.ctx.http.inner();
    let test = test_server();
    let latest = test.as_ref().map_or(LATEST.to_owned(), |t| format!("{t}/latest"));
    let release: Release = http
        .get(latest)
        // GitHub refuses requests without a name.
        .header("User-Agent", "Rustatsu")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    if !is_newer(&release.tag_name, VERSION) {
        return Ok(None);
    }
    let version = release.tag_name.trim_start_matches('v').to_owned();
    let from = test.unwrap_or_else(|| DOWNLOADS.to_owned());
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == ASSET && a.browser_download_url.starts_with(&from));
    let Some((url, digest)) = asset.and_then(|a| Some((a.browser_download_url, a.digest?))) else {
        return Err(format!("Version {version} has no file for this computer").into());
    };
    tracing::info!("downloading version {version}");
    let mut response = http
        .get(url)
        .header("User-Agent", "Rustatsu")
        // The usual minute is too short for this file on a slow connection.
        .timeout(Duration::from_secs(60 * 60))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let mut file = Vec::new();
    while let Some(part) = response.chunk().await.map_err(|e| e.to_string())? {
        file.extend_from_slice(&part);
        if file.len() > MAX_SIZE {
            return Err("The new version is larger than it can be".into());
        }
    }
    let wanted = version.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if !is_intact(&file, &digest) {
            return Err("The new version did not arrive intact".to_owned());
        }
        put_in_place(&app, &file, &wanted)
    })
    .await
    .map_err(|e| e.to_string())??;
    tracing::info!("version {version} is in place");
    if let Ok(mut ready) = state.updater.ready.lock() {
        *ready = Some(version.clone());
    }
    Ok(Some(version))
}

/// Hands the new version to the system, which asks the user and then starts it anew.
#[cfg(mobile)]
#[tauri::command(async)]
pub fn restart_app(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    if state.updater.ready().is_none() {
        return Err("There is no new version to install".into());
    }
    let path = package(&app)?;
    crate::platform::device(&app, "installUpdate", serde_json::json!({ "path": path }))
}

/// Closes the app as the user would, so everything is saved. `on_exit` then starts the new version.
#[cfg(desktop)]
#[tauri::command(async)]
pub fn restart_app(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    if state.updater.ready().is_none() {
        return Err("There is no new version to start".into());
    }
    state.updater.restart.store(true, Ordering::Release);
    for window in app.webview_windows().into_values() {
        window.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The last thing the app does.
#[cfg(desktop)]
pub fn on_exit(app: &AppHandle) {
    if !app.state::<AppState>().updater.restart.load(Ordering::Acquire) {
        return;
    }
    let Some(program) = program() else { return };
    let start = || std::process::Command::new(&program).spawn();
    if let Err(e) = start() {
        // Something on the computer refuses the new file. The old one worked.
        tracing::error!("the new version does not start: {e}");
        let back = std::fs::remove_file(&program)
            .and_then(|()| std::fs::rename(beside(&program, ".old"), &program))
            .and_then(|()| start().map(|_| ()));
        if let Err(e) = back {
            tracing::error!("going back to {VERSION}: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_version_is_newer() {
        assert!(is_newer("v0.1.1", "0.1.0"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("1.0.0", "0.10.3"));
        for tag in [
            "v0.1.0",
            "v0.0.9",
            "v0.2.0-beta",
            "v0.2",
            "nightly",
            "v0.2.0.1",
            "",
        ] {
            assert!(!is_newer(tag, "0.1.0"), "{tag}");
        }
        assert!(numbers(VERSION).is_some());
    }

    #[test]
    fn a_damaged_file_is_refused() {
        // sha256 of "MZ app"
        let digest = format!(
            "sha256:{}",
            Sha256::digest(b"MZ app")
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<String>()
        );
        assert!(is_intact(b"MZ app", &digest));
        assert!(!is_intact(b"MZ apq", &digest));
        assert!(!is_intact(b"MZ app", digest.trim_start_matches("sha256:")));
        let page = format!(
            "sha256:{}",
            Sha256::digest(b"<html>")
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        );
        assert!(!is_intact(b"<html>", &page), "no program");
    }

    #[test]
    fn the_program_is_replaced_or_left_as_it_was() {
        let dir = std::env::temp_dir().join(format!("rustatsu-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (program, new) = (dir.join("Rustatsu.exe"), dir.join("Rustatsu.exe.new"));
        std::fs::write(&program, "one").unwrap();
        std::fs::write(&new, "two").unwrap();
        swap(&program, &new).unwrap();
        assert_eq!(std::fs::read(&program).unwrap(), b"two");
        assert_eq!(std::fs::read(dir.join("Rustatsu.exe.old")).unwrap(), b"one");

        assert!(swap(&program, &new).is_err(), "there is no new file");
        assert_eq!(std::fs::read(&program).unwrap(), b"two");

        assert!(install(&program, b"MZ no program", "9.9.9").is_err());
        assert_eq!(std::fs::read(&program).unwrap(), b"two");
        assert!(!new.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
