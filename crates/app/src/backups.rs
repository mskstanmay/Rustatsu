//! Backup import and export, and backups the app makes by itself. Port of `PeriodicalBackupService` and
//! `ExternalBackupStorage`. The upload to Kotatsu's Telegram bot is not ported.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use rustatsu_storage::backup::{ImportProgress, ImportReport, export_kotatsu_backup, import_with_progress};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::commands::CmdResult;
use crate::state::AppState;

pub const BACKUP_ENABLED: &str = "backup_periodic";
/// Days between backups; Kotatsu offers 0.25 to 30.
pub const BACKUP_FREQUENCY: &str = "backup_periodic_freq";
/// How many to keep, 0 for all.
pub const BACKUP_COUNT: &str = "backup_periodic_count";
pub const BACKUP_DIR: &str = "backup_periodic_output";
const DEFAULT_DAYS: f64 = 7.0;
const DEFAULT_COUNT: usize = 10;
const PREFIX: &str = "rustatsu-auto-";
const SUFFIX: &str = ".bk.zip";

pub fn default_dir(state: &AppState) -> PathBuf {
    state.data_dir.join("backups")
}

/// Writes the whole file or leaves an older one as it was.
fn store(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let part = path.with_extension("part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, path)
}

/// Asks where to save a backup. `None` if the user cancels.
#[tauri::command]
pub async fn pick_backup_target(app: AppHandle, name: String) -> CmdResult<Option<PathBuf>> {
    let dialog = app
        .dialog()
        .file()
        .set_title("Save backup")
        .add_filter("Backups", &["zip"])
        .set_file_name(name);
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_save_file());
    let picked = picked.await.map_err(|e| e.to_string())?;
    Ok(picked
        .map(|p| p.into_path().map_err(|e| e.to_string()))
        .transpose()?)
}

#[tauri::command]
pub async fn export_backup(app: AppHandle, path: PathBuf) -> CmdResult<()> {
    let export = move || -> CmdResult<()> {
        let bytes = app.state::<AppState>().db(|db| export_kotatsu_backup(db))?;
        store(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()).into())
    };
    tauri::async_runtime::spawn_blocking(export)
        .await
        .map_err(|e| e.to_string())?
}

/// Imports a backup away from the main thread, which would freeze the window, and tells the
/// window how far it is.
#[tauri::command]
pub async fn import_backup(app: AppHandle, path: PathBuf) -> CmdResult<ImportReport> {
    let import = move || -> CmdResult<ImportReport> {
        let file = std::fs::File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut sent: Option<Instant> = None;
        let progress = |p: ImportProgress| {
            // Enough for a smooth bar.
            if p.done == p.total || sent.is_none_or(|t| t.elapsed() >= Duration::from_millis(40)) {
                sent = Some(Instant::now());
                let _ = app.emit("backup-import", p);
            }
        };
        let started = Instant::now();
        let report = app
            .state::<AppState>()
            .db(|db| import_with_progress(db, std::io::BufReader::new(file), progress))?;
        tracing::info!(elapsed = ?started.elapsed(), "backup imported");
        Ok(report)
    };
    tauri::async_runtime::spawn_blocking(import)
        .await
        .map_err(|e| e.to_string())?
}

/// Automatic backups in a folder, oldest first. Files of other names are not the app's.
fn existing(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            name.strip_prefix(PREFIX)
                .and_then(|n| n.strip_suffix(SUFFIX))
                .is_some_and(|n| n.len() == 15 && n.chars().all(|c| c.is_ascii_digit() || c == '-'))
        })
        .collect();
    // The name starts with the date.
    found.sort();
    found
}

fn is_due(dir: &Path, every: Duration, now: SystemTime) -> bool {
    let last = existing(dir)
        .last()
        .and_then(|p| std::fs::metadata(p).ok()?.modified().ok());
    last.is_none_or(|t| now.duration_since(t).is_ok_and(|age| age >= every))
}

fn write(dir: &Path, bytes: &[u8], keep: usize) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = format!("{PREFIX}{}{SUFFIX}", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    let path = dir.join(name);
    store(&path, bytes)?;
    if keep > 0 {
        let all = existing(dir);
        for old in &all[..all.len().saturating_sub(keep)] {
            std::fs::remove_file(old)?;
        }
    }
    Ok(path)
}

/// Makes a backup if one is due, or in any case with `now`. Returns its file.
#[tauri::command]
pub async fn auto_backup(state: State<'_, AppState>, now: bool) -> CmdResult<Option<PathBuf>> {
    let get = |key| state.db(|db| db.app_setting(key));
    if !now && get(BACKUP_ENABLED)?.as_deref() != Some("true") {
        return Ok(None);
    }
    let dir = get(BACKUP_DIR)?.map_or_else(|| default_dir(&state), PathBuf::from);
    let days = get(BACKUP_FREQUENCY)?.and_then(|v| v.parse().ok());
    let days: f64 = days.unwrap_or(DEFAULT_DAYS).clamp(0.25, 365.0);
    if !now && !is_due(&dir, Duration::from_secs_f64(days * 86400.0), SystemTime::now()) {
        return Ok(None);
    }
    let keep = get(BACKUP_COUNT)?
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_COUNT);
    let bytes = state.db(|db| export_kotatsu_backup(db))?;
    let path = write(&dir, &bytes, keep).map_err(|e| format!("{}: {e}", dir.display()))?;
    tracing::info!(file = %path.display(), "backup");
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_backups_go_and_other_files_stay() {
        let dir = std::env::temp_dir().join(format!("rustatsu-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let day = Duration::from_secs(86400);
        assert!(is_due(&dir, day, SystemTime::now()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "rustatsu-auto-20200101-000000.bk.zip",
            "rustatsu-auto-20200102-000000.bk.zip",
            "rustatsu-2020-01-01.bk.zip",
            "rustatsu-auto-my-own.bk.zip",
        ] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let new = write(&dir, b"backup", 2).unwrap();
        let left = existing(&dir);
        assert_eq!(left, [dir.join("rustatsu-auto-20200102-000000.bk.zip"), new]);
        assert!(dir.join("rustatsu-2020-01-01.bk.zip").exists());
        assert!(dir.join("rustatsu-auto-my-own.bk.zip").exists());
        assert!(!is_due(&dir, day, SystemTime::now()));
        assert!(is_due(&dir, day, SystemTime::now() + day * 2));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
