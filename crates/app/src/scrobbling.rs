//! Reading trackers in the app: accounts, links between titles and list entries, and progress
//! reports. Port of `Scrobbler` and of the scrobbling view models.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustatsu_model::Manga;
use rustatsu_services::oauth::{self, Callback};
use rustatsu_services::trackers::{
    self, CLIENT_ID, CLIENT_SECRET, Service, Status, Store, Tracker, TrackerManga, User,
};
use rustatsu_storage::{Scrobbling, Storage};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::commands::CmdResult;
use crate::ipc::{Id, Js};
use crate::state::AppState;

const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Tokens in the library database. The UI cannot read them (`UI_SETTINGS`), and backups leave
/// them out.
struct DbStore(Arc<Mutex<Storage>>);

fn setting(key: &str) -> String {
    format!("tracker.{key}")
}

impl Store for DbStore {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().ok()?.app_setting(&setting(key)).ok().flatten()
    }

    fn set(&self, key: &str, value: Option<&str>) {
        if let Ok(db) = self.0.lock()
            && let Err(e) = db.set_app_setting(&setting(key), value)
        {
            tracing::warn!("saving {key}: {e}");
        }
    }
}

pub struct Trackers {
    trackers: HashMap<Service, Tracker>,
    store: DbStore,
    /// Titles on the services, by service and id. Port of `infoCache`.
    info: Mutex<HashMap<(Service, i64), TrackerManga>>,
    /// Progress reports go out one after another, in reading order.
    reporting: tokio::sync::Mutex<()>,
    /// Ends the login that is waiting for the browser.
    login: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl Trackers {
    pub fn new(storage: &Arc<Mutex<Storage>>) -> Self {
        let tracker = |s| (s, Tracker::new(s, Arc::new(DbStore(Arc::clone(storage)))));
        Self {
            trackers: Service::ALL.into_iter().map(tracker).collect(),
            store: DbStore(Arc::clone(storage)),
            info: Mutex::default(),
            reporting: tokio::sync::Mutex::default(),
            login: Mutex::default(),
        }
    }

    fn get(&self, service: Service) -> &Tracker {
        &self.trackers[&service]
    }

    async fn info(&self, service: Service, id: i64) -> Option<TrackerManga> {
        if let Some(info) = self.info.lock().ok()?.get(&(service, id)) {
            return Some(info.clone());
        }
        match self.get(service).info(id).await {
            Ok(info) => {
                self.remember(service, &info);
                Some(info)
            }
            Err(e) => {
                tracing::debug!(?service, id, "tracker title: {e}");
                None
            }
        }
    }

    fn remember(&self, service: Service, info: &TrackerManga) {
        if let Ok(mut cache) = self.info.lock() {
            cache.insert((service, info.id), info.clone());
        }
    }

    /// Ends a login that is still waiting and registers a new one.
    fn begin_login(&self) -> Option<tokio::sync::oneshot::Receiver<()>> {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        // Dropping the previous sender is what ends the previous login.
        *self.login.lock().ok()? = Some(sender);
        Some(receiver)
    }
}

/// Number to report for a chapter. Port of `Scrobbler.scrobble`.
fn chapter_number(manga: &Manga, chapter_id: i64) -> Option<i32> {
    let chapter = manga.find_chapter(chapter_id)?;
    if chapter.number > 0.0 {
        return Some(chapter.number as i32);
    }
    let branch = manga.chapters_in_branch(chapter.branch.as_deref());
    Some(branch.iter().position(|c| c.id == chapter_id)? as i32 + 1)
}

/// Tells the linked services which chapter is being read.
pub async fn report(app: &AppHandle, manga_id: i64, chapter_id: i64) {
    let state = app.state::<AppState>();
    let _guard = state.trackers.reporting.lock().await;
    let found = state.db(|db| Ok((db.scrobblings(Some(manga_id))?, db.get_manga(manga_id)?)));
    let Ok((links, Some(manga))) = found else {
        return;
    };
    let Some(number) = chapter_number(&manga, chapter_id) else {
        return;
    };
    for link in links {
        // Deviation: upstream also reports lower numbers, so rereading an old chapter would
        // undo the progress on the user's list.
        let Some(service) = Service::from_id(link.scrobbler).filter(|_| number > link.chapter) else {
            continue;
        };
        let tracker = state.trackers.get(service);
        if !tracker.is_authorized() {
            continue;
        }
        match tracker.set_chapter(&link, number).await {
            Ok(link) => {
                tracing::info!(?service, number, "progress reported");
                if let Err(e) = state.db(|db| db.upsert_scrobbling(&link)) {
                    tracing::warn!("saving a tracker link: {e}");
                }
            }
            // The next chapter reports the progress again.
            Err(e) => tracing::warn!(?service, "reporting progress: {e}"),
        }
    }
}

// ---------- accounts ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountDto {
    service: Service,
    title: &'static str,
    /// Page to register an app on; `None` if name and password are enough.
    registration_url: Option<&'static str>,
    redirect_uri: String,
    client_id: Option<String>,
    has_secret: bool,
    authorized: bool,
    user_name: Option<String>,
}

#[tauri::command(async)]
pub fn tracker_accounts(state: State<'_, AppState>) -> Vec<AccountDto> {
    let store = &state.trackers.store;
    let account = |service: Service| {
        let tracker = state.trackers.get(service);
        let key = |name| format!("{}.{name}", service.key());
        AccountDto {
            service,
            title: service.title(),
            registration_url: service.registration_url(),
            redirect_uri: oauth::redirect_uri(oauth::PORT),
            client_id: store.get(&key(CLIENT_ID)),
            has_secret: store.get(&key(CLIENT_SECRET)).is_some(),
            authorized: tracker.is_authorized(),
            user_name: tracker.cached_user().map(|u| u.name),
        }
    };
    Service::ALL.into_iter().map(account).collect()
}

/// Stores the user's own app registration. An empty secret keeps the stored one.
#[tauri::command(async)]
pub fn tracker_set_client(
    state: State<'_, AppState>,
    service: Service,
    client_id: String,
    secret: String,
) -> CmdResult<()> {
    let (id, secret) = (client_id.trim(), secret.trim());
    let store = &state.trackers.store;
    let key = |name| format!("{}.{name}", service.key());
    if store.get(&key(CLIENT_ID)).as_deref() != Some(id) {
        // Tokens and secret belong to the previous registration.
        state.trackers.get(service).log_out();
        store.set(&key(CLIENT_SECRET), None);
    }
    store.set(&key(CLIENT_ID), Some(id).filter(|v| !v.is_empty()));
    if !secret.is_empty() {
        store.set(&key(CLIENT_SECRET), Some(secret));
    }
    Ok(())
}

/// Logs in through the user's web browser.
#[tauri::command]
pub async fn tracker_connect(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    service: Service,
) -> CmdResult<User> {
    let tracker = state.trackers.get(service);
    let (login, verifier) = (oauth::random_token(), oauth::random_token());
    // Fails early, before anything opens, if the client ID is missing.
    let redirect = oauth::redirect_uri(oauth::PORT);
    let url = tracker.authorize_url(&redirect, &login, &verifier)?;
    let cancelled = state.trackers.begin_login().ok_or("Try again")?;
    let callback = listen().await?;
    match trackers::test_server() {
        // The test plays the browser.
        Some(_) => tracing::info!("log in at {url}"),
        None => crate::platform::open_url(&app, &url)?,
    }
    let code = tokio::select! {
        code = callback.code(&login, LOGIN_TIMEOUT) => code?,
        _ = cancelled => return Err("The login was cancelled".into()),
    };
    Ok(tracker.authorize(&code, &redirect, &verifier).await?)
}

/// A login that was just replaced may hold the port for another moment.
async fn listen() -> CmdResult<Callback> {
    for _ in 0..10 {
        if let Ok(callback) = Callback::listen(oauth::PORT).await {
            return Ok(callback);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(Callback::listen(oauth::PORT).await?)
}

#[tauri::command]
pub fn tracker_cancel_login(state: State<'_, AppState>) {
    if let Ok(mut login) = state.trackers.login.lock() {
        *login = None;
    }
}

#[tauri::command]
pub async fn tracker_log_in(
    state: State<'_, AppState>,
    service: Service,
    name: String,
    password: String,
) -> CmdResult<User> {
    let tracker = state.trackers.get(service);
    Ok(tracker.log_in(name.trim(), &password).await?)
}

#[tauri::command(async)]
pub fn tracker_log_out(state: State<'_, AppState>, service: Service) {
    state.trackers.get(service).log_out();
}

// ---------- links ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkDto {
    service: Service,
    title: &'static str,
    authorized: bool,
    /// States this service knows.
    statuses: Vec<Status>,
    link: Option<LinkedDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedDto {
    status: Option<Status>,
    chapter: i32,
    /// `0.0..=1.0`, zero without a score.
    rating: f32,
    comment: Option<String>,
    /// `None` while the service cannot be reached.
    info: Option<TrackerManga>,
}

/// The services the user has an account on or this title is linked to.
#[tauri::command]
pub async fn tracker_links(state: State<'_, AppState>, manga_id: Id) -> CmdResult<Js<Vec<LinkDto>>> {
    let trackers = &state.trackers;
    let links = state.db(|db| db.scrobblings(Some(manga_id.0)))?;
    let services = Service::ALL.into_iter().map(|service| {
        let link = links.iter().find(|l| l.scrobbler == service as i32);
        async move {
            let authorized = trackers.get(service).is_authorized();
            let link = match link {
                Some(l) => Some(LinkedDto {
                    status: l.status.as_deref().and_then(|s| service.status_of(s)),
                    chapter: l.chapter,
                    rating: l.rating,
                    comment: l.comment.clone(),
                    info: match authorized {
                        true => trackers.info(service, l.target_id).await,
                        false => None,
                    },
                }),
                None if !authorized => return None,
                None => None,
            };
            Some(LinkDto {
                service,
                title: service.title(),
                authorized,
                statuses: service.statuses().iter().map(|(s, _)| *s).collect(),
                link,
            })
        }
    });
    let links = futures::future::join_all(services).await;
    Ok(Js(links.into_iter().flatten().collect()))
}

#[tauri::command]
pub async fn tracker_search(
    state: State<'_, AppState>,
    service: Service,
    query: String,
    offset: usize,
) -> CmdResult<Js<Vec<TrackerManga>>> {
    let found = state.trackers.get(service).search(query.trim(), offset).await?;
    for info in &found {
        state.trackers.remember(service, info);
    }
    Ok(Js(found))
}

/// Puts the title on the user's list and reports what was read so far.
#[tauri::command]
pub async fn tracker_link(
    app: AppHandle,
    state: State<'_, AppState>,
    service: Service,
    manga: Js<Manga>,
    target_id: Id,
) -> CmdResult<()> {
    let manga = manga.0;
    let link = state.trackers.get(service).link(manga.id, target_id.0).await?;
    let history = state.db(|db| {
        if db.get_manga(manga.id)?.is_none() {
            db.upsert_manga(&manga)?;
        }
        db.upsert_scrobbling(&link)?;
        db.history_for(manga.id)
    })?;
    if let Some(history) = history {
        report(&app, manga.id, history.chapter_id).await;
    }
    Ok(())
}

fn stored_link(state: &AppState, service: Service, manga_id: i64) -> CmdResult<Scrobbling> {
    let links = state.db(|db| db.scrobblings(Some(manga_id)))?;
    links
        .into_iter()
        .find(|l| l.scrobbler == service as i32)
        .ok_or_else(|| "This title is not linked".into())
}

#[tauri::command]
pub async fn tracker_update(
    state: State<'_, AppState>,
    service: Service,
    manga_id: Id,
    rating: f32,
    status: Option<Status>,
    comment: String,
) -> CmdResult<()> {
    let _guard = state.trackers.reporting.lock().await;
    let link = stored_link(state.inner(), service, manga_id.0)?;
    let link = state
        .trackers
        .get(service)
        .update(&link, rating, status, Some(comment.trim()))
        .await?;
    state.db(|db| db.upsert_scrobbling(&link))
}

/// Forgets the link. The entry on the user's list stays.
#[tauri::command(async)]
pub fn tracker_unlink(state: State<'_, AppState>, service: Service, manga_id: Id) -> CmdResult<()> {
    state.db(|db| db.delete_scrobbling(service as i32, manga_id.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_numbers() {
        let chapter = |id: i64, number: f32, branch: Option<&str>| {
            serde_json::json!({ "id": id, "title": null, "number": number, "volume": 0, "url": "", "scanlator": null,
                "uploadDate": 0, "branch": branch, "source": "TEST" })
        };
        let manga: Manga = serde_json::from_value(serde_json::json!({
            "id": 1, "title": "T", "altTitles": [], "url": "/t", "publicUrl": "", "rating": -1.0, "contentRating": null,
            "coverUrl": null, "tags": [], "state": null, "authors": [], "source": "TEST",
            "chapters": [chapter(1, 12.5, None), chapter(2, 0.0, Some("a")), chapter(3, 0.0, Some("b")), chapter(4, 0.0, Some("b"))],
        }))
        .unwrap();
        assert_eq!(chapter_number(&manga, 1), Some(12));
        assert_eq!(chapter_number(&manga, 4), Some(2));
        assert_eq!(chapter_number(&manga, 9), None);
    }

    #[test]
    fn tokens_are_kept_out_of_the_ui_settings() {
        let db = Arc::new(Mutex::new(Storage::open_in_memory().unwrap()));
        let store = DbStore(Arc::clone(&db));
        store.set("mal.access_token", Some("secret"));
        assert_eq!(store.get("mal.access_token").as_deref(), Some("secret"));
        assert!(
            !crate::commands::UI_SETTINGS
                .iter()
                .any(|k| k.starts_with("tracker."))
        );
        let backup = rustatsu_storage::backup::export_kotatsu_backup(&db.lock().unwrap()).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(backup)).unwrap();
        for i in 0..zip.len() {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut zip.by_index(i).unwrap(), &mut text).unwrap();
            assert!(!text.contains("secret"));
        }
    }
}
