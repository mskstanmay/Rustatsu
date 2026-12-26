//! "Reading ..." status in Discord. Port of `DiscordRpc`.

use std::time::Duration;

use rustatsu_model::Manga;
use rustatsu_services::discord::{Activity, Discord};
use rustatsu_storage::{Storage, now_millis};
use tokio::sync::watch;
use tokio::time::Instant;

pub const DISCORD_ENABLED: &str = "discord_rpc";
pub const DISCORD_APP_ID: &str = "discord_app_id";
pub const DISCORD_SKIP_ADULT: &str = "discord_rpc_skip_nsfw";

/// Discord accepts few updates; upstream waits as long.
const MIN_INTERVAL: Duration = Duration::from_secs(16);

#[derive(Clone, PartialEq)]
struct Shown {
    application_id: String,
    activity: Activity,
}

pub struct Presence(watch::Sender<Option<Shown>>);

impl Presence {
    pub fn new() -> Self {
        let (sender, receiver) = watch::channel(None);
        tauri::async_runtime::spawn(run(receiver));
        Self(sender)
    }

    pub fn update(&self, db: &Storage, manga: &Manga, chapter: String) -> rustatsu_storage::Result<()> {
        let shown = wanted(db, manga)?.map(|application_id| Shown {
            application_id,
            activity: Activity {
                details: manga.title.clone(),
                state: chapter,
                started_at: match &*self.0.borrow() {
                    Some(s) if s.activity.details == manga.title => s.activity.started_at,
                    _ => now_millis() / 1000,
                },
            },
        });
        self.0.send_if_modified(|current| {
            let changed = *current != shown;
            *current = shown;
            changed
        });
        Ok(())
    }

    pub fn clear(&self) {
        self.0.send_if_modified(|current| current.take().is_some());
    }
}

/// The application to show the title under, `None` if it must not be shown.
fn wanted(db: &Storage, manga: &Manga) -> rustatsu_storage::Result<Option<String>> {
    if db.app_setting(DISCORD_ENABLED)?.as_deref() != Some("true") {
        return Ok(None);
    }
    // Deviation: on unless switched off, because friends see this. Upstream shows 18+ titles.
    let skip_adult = db.app_setting(DISCORD_SKIP_ADULT)?.as_deref() != Some("false");
    if skip_adult && crate::notify::is_adult(manga) {
        return Ok(None);
    }
    Ok(db
        .app_setting(DISCORD_APP_ID)?
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())))
}

async fn run(mut receiver: watch::Receiver<Option<Shown>>) {
    let mut connection: Option<(String, Discord)> = None;
    let mut next = Instant::now();
    while receiver.changed().await.is_ok() {
        loop {
            let Some(shown) = receiver.borrow_and_update().clone() else {
                if let Some((_, mut discord)) = connection.take() {
                    let _ = discord.set_activity(None).await;
                }
                break;
            };
            if Instant::now() < next {
                tokio::select! {
                    () = tokio::time::sleep_until(next) => {}
                    changed = receiver.changed() => if changed.is_err() { return },
                }
                continue;
            }
            next = Instant::now() + MIN_INTERVAL;
            if let Err(e) = show(&mut connection, shown).await {
                connection = None;
                tracing::debug!("discord status: {e}");
            }
            break;
        }
    }
}

async fn show(connection: &mut Option<(String, Discord)>, shown: Shown) -> rustatsu_services::Result<()> {
    if connection
        .as_ref()
        .is_none_or(|(id, _)| *id != shown.application_id)
    {
        let discord = Discord::connect(&shown.application_id).await?;
        *connection = Some((shown.application_id, discord));
    }
    match connection {
        Some((_, discord)) => discord.set_activity(Some(&shown.activity)).await,
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_nothing_unless_asked_to() {
        let db = Storage::open_in_memory().unwrap();
        let manga = |rating: &str| -> Manga {
            serde_json::from_value(serde_json::json!({
                "id": 1, "title": "T", "altTitles": [], "url": "/t", "publicUrl": "", "rating": -1.0,
                "contentRating": rating, "coverUrl": null, "tags": [], "state": null, "authors": [], "source": "TEST",
            }))
            .unwrap()
        };
        db.set_app_setting(DISCORD_APP_ID, Some("123")).unwrap();
        assert_eq!(wanted(&db, &manga("SAFE")).unwrap(), None);
        db.set_app_setting(DISCORD_ENABLED, Some("true")).unwrap();
        assert_eq!(wanted(&db, &manga("SAFE")).unwrap().as_deref(), Some("123"));
        assert_eq!(wanted(&db, &manga("ADULT")).unwrap(), None);
        db.set_app_setting(DISCORD_SKIP_ADULT, Some("false")).unwrap();
        assert!(wanted(&db, &manga("ADULT")).unwrap().is_some());
        db.set_app_setting(DISCORD_APP_ID, Some("not a number")).unwrap();
        assert_eq!(wanted(&db, &manga("SAFE")).unwrap(), None);
    }
}
