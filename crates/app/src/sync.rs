//! Library sync with a Kotatsu sync server. Port of `SyncController` and `SyncHelper`.

use rustatsu_services::Error;
use rustatsu_services::sync::SyncClient;
use rustatsu_storage::now_millis;
use serde::Serialize;
use tauri::State;

use crate::commands::CmdResult;
use crate::state::AppState;

const URL: &str = "sync.url";
const EMAIL: &str = "sync.email";
const TOKEN: &str = "sync.token";
const LAST: &str = "sync.last";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    address: Option<String>,
    email: Option<String>,
    connected: bool,
    last_sync: Option<i64>,
}

#[tauri::command(async)]
pub fn sync_state(state: State<'_, AppState>) -> CmdResult<SyncState> {
    state.db(|db| {
        Ok(SyncState {
            address: db.app_setting(URL)?,
            email: db.app_setting(EMAIL)?,
            connected: db.app_setting(TOKEN)?.is_some(),
            last_sync: db.app_setting(LAST)?.and_then(|v| v.parse().ok()),
        })
    })
}

#[tauri::command]
pub async fn sync_connect(
    state: State<'_, AppState>,
    address: String,
    email: String,
    password: String,
) -> CmdResult<()> {
    let client = SyncClient::new(&address)?;
    let email = email.trim();
    let token = client.authenticate(email, &password).await?;
    state.db(|db| {
        db.set_app_setting(URL, Some(client.address()))?;
        db.set_app_setting(EMAIL, Some(email))?;
        db.set_app_setting(TOKEN, Some(&token))?;
        db.set_app_setting(LAST, None)
    })
}

/// Stops syncing. The library stays as it is, here and on the server.
#[tauri::command]
pub async fn sync_disconnect(state: State<'_, AppState>) -> CmdResult<()> {
    let _guard = state.syncing.lock().await;
    state.db(|db| {
        db.set_app_setting(TOKEN, None)?;
        db.set_app_setting(LAST, None)
    })
}

/// Syncs favourites and history; returns how many entries the server sent.
#[tauri::command]
pub async fn sync_now(state: State<'_, AppState>) -> CmdResult<usize> {
    let state = state.inner();
    let Ok(_guard) = state.syncing.try_lock() else {
        return Err("Already syncing".into());
    };
    let (address, token) = state.db(|db| Ok((db.app_setting(URL)?, db.app_setting(TOKEN)?)))?;
    let (Some(address), Some(token)) = (address, token) else {
        return Err("Log in to a sync server first".into());
    };
    let client = SyncClient::new(&address)?;
    let mut count = 0;
    // Favourites first, like upstream: the history then finds its titles.
    for resource in ["favourites", "history"] {
        let data = state.db(|db| match resource {
            "history" => db.sync_history(),
            _ => db.sync_favourites(),
        })?;
        match client.exchange(&token, resource, &data).await {
            Ok(Some(answer)) => count += state.db(|db| db.apply_sync(answer, data.timestamp))?,
            Ok(None) => {}
            Err(e) => {
                if matches!(e, Error::AuthRequired) {
                    state.db(|db| db.set_app_setting(TOKEN, None))?;
                }
                return Err(e.into());
            }
        }
    }
    state.db(|db| {
        db.sync_cleanup()?;
        db.set_app_setting(LAST, Some(&now_millis().to_string()))
    })?;
    tracing::info!(count, "synced");
    Ok(count)
}
