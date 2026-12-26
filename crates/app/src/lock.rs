//! Password at launch. Port of Kotatsu's app protection (`ProtectActivity`).
//!
//! While locked, every command except the few in [`ALLOWED`] is refused here in Rust, so the
//! page cannot show anything whatever it does. The files on disk are not encrypted.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use serde::Serialize;
use tauri::{Manager, State};

use crate::commands::CmdResult;
use crate::state::AppState;

const PASSWORD: &str = "app_lock";
const WRONG_PASSWORD_DELAY: Duration = Duration::from_secs(1);
const MIN_LENGTH: usize = 4;

const ALLOWED: &[&str] = &["lock_state", "unlock", "frontend_log"];

pub fn allowed_while_locked(command: &str) -> bool {
    ALLOWED.contains(&command)
}

#[derive(Default)]
pub struct Lock {
    locked: AtomicBool,
    /// One attempt at a time, so guesses cannot run side by side.
    attempt: tokio::sync::Mutex<()>,
}

impl Lock {
    pub fn at_launch(db: &rustatsu_storage::Storage) -> rustatsu_storage::Result<Self> {
        Ok(Self {
            locked: AtomicBool::new(db.app_setting(PASSWORD)?.is_some()),
            ..Default::default()
        })
    }

    pub fn is_locked(&self) -> bool {
        self.locked.load(Ordering::Acquire)
    }
}

#[derive(Serialize)]
pub struct LockState {
    enabled: bool,
    locked: bool,
}

#[tauri::command(async)]
pub fn lock_state(state: State<'_, AppState>) -> CmdResult<LockState> {
    Ok(LockState {
        enabled: state.db(|db| db.app_setting(PASSWORD))?.is_some(),
        locked: state.lock.is_locked(),
    })
}

/// Checks a password against the stored one. Without a stored one anything is right.
async fn check(state: &AppState, password: String) -> CmdResult<()> {
    let _guard = state.lock.attempt.lock().await;
    let Some(stored) = state.db(|db| db.app_setting(PASSWORD))? else {
        return Ok(());
    };
    // Slow on purpose, so it must not hold up other work.
    let right = tauri::async_runtime::spawn_blocking(move || verify(&stored, &password))
        .await
        .map_err(|e| e.to_string())?;
    if !right {
        tokio::time::sleep(WRONG_PASSWORD_DELAY).await;
        return Err("Wrong password".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn unlock(state: State<'_, AppState>, password: String) -> CmdResult<()> {
    check(state.inner(), password).await?;
    state.lock.locked.store(false, Ordering::Release);
    Ok(())
}

/// Locks the app if it has a password; the page then reloads itself.
#[tauri::command(async)]
pub fn lock_now(app: tauri::AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    if state.db(|db| db.app_setting(PASSWORD))?.is_none() {
        return Err("Set a password first".into());
    }
    state.stats.end();
    state.presence.clear();
    state.lock.locked.store(true, Ordering::Release);
    if let Some(window) = app.get_webview_window(crate::browser::LABEL) {
        let _ = window.close();
    }
    Ok(())
}

/// Sets, changes or (with `None`) removes the password.
#[tauri::command]
pub async fn set_lock_password(
    state: State<'_, AppState>,
    current: String,
    password: Option<String>,
) -> CmdResult<()> {
    check(state.inner(), current).await?;
    let hash = match password {
        None => None,
        Some(p) if p.chars().count() < MIN_LENGTH => {
            return Err(format!("Use at least {MIN_LENGTH} characters").into());
        }
        Some(p) => Some(
            tauri::async_runtime::spawn_blocking(move || hash(&p))
                .await
                .map_err(|e| e.to_string())??,
        ),
    };
    state.db(|db| db.set_app_setting(PASSWORD, hash.as_deref()))
}

fn hash(password: &str) -> Result<String, String> {
    let mut salt = [0; 16];
    getrandom::fill(&mut salt).map_err(|e| e.to_string())?;
    let salt = SaltString::encode_b64(&salt).map_err(|e| e.to_string())?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

/// An unreadable hash counts as a wrong password: a damaged setting must not open the app.
fn verify(stored: &str, password: &str) -> bool {
    PasswordHash::new(stored).is_ok_and(|hash| {
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords() {
        let stored = hash("käse 1").unwrap();
        assert!(!stored.contains("käse"));
        assert_ne!(stored, hash("käse 1").unwrap());
        assert!(verify(&stored, "käse 1"));
        assert!(!verify(&stored, "käse 2"));
        assert!(!verify("damaged", "käse 1"));
    }

    #[test]
    fn locked_at_launch_only_with_a_password() {
        let db = rustatsu_storage::Storage::open_in_memory().unwrap();
        assert!(!Lock::at_launch(&db).unwrap().is_locked());
        db.set_app_setting(PASSWORD, Some("x")).unwrap();
        assert!(Lock::at_launch(&db).unwrap().is_locked());
        assert!(!allowed_while_locked("history"));
        assert!(!allowed_while_locked("set_lock_password"));
    }
}
