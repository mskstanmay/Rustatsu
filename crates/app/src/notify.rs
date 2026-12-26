//! System notifications: new chapters (port of `TrackerNotificationHelper`) and finished
//! downloads. A click brings the window to the front on the right page.

use rustatsu_model::Manga;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;

/// More titles than this become one summary, like Kotatsu's group notification.
const MAX_SEPARATE: usize = 3;

pub const NOTIFY_CHAPTERS: &str = "notify_chapters";
pub const NOTIFY_DOWNLOADS: &str = "notify_downloads";
pub const NOTIFY_HIDE_ADULT: &str = "notify_hide_adult";

#[derive(Debug, PartialEq)]
pub struct Notification {
    pub title: String,
    pub body: String,
    /// Page the app opens on click, e.g. `#/updates`.
    pub route: String,
}

/// What to show for the titles with new chapters.
pub fn new_chapters(updates: &[(Manga, Vec<String>)], hide_adult: bool) -> Vec<Notification> {
    let updates: Vec<_> = updates
        .iter()
        .filter(|(manga, _)| !(hide_adult && is_adult(manga)))
        .collect();
    if updates.len() > MAX_SEPARATE {
        let chapters: usize = updates.iter().map(|(_, c)| c.len()).sum();
        let names: Vec<_> = updates.iter().map(|(m, _)| m.title.as_str()).collect();
        return vec![Notification {
            title: format!("{chapters} new chapters in {} titles", updates.len()),
            body: shorten(&names, 4),
            route: "#/updates".into(),
        }];
    }
    updates
        .into_iter()
        .map(|(manga, chapters)| {
            let names: Vec<_> = chapters.iter().map(String::as_str).collect();
            Notification {
                title: manga.title.clone(),
                body: match chapters.len() {
                    1 => format!("New chapter: {}", chapters[0]),
                    n => format!("{n} new chapters: {}", shorten(&names, 3)),
                },
                route: format!("#/manga/{}", manga.id),
            }
        })
        .collect()
}

pub fn is_adult(manga: &Manga) -> bool {
    manga.content_rating == Some(rustatsu_model::ContentRating::Adult)
}

fn shorten(names: &[&str], max: usize) -> String {
    let shown = names[..names.len().min(max)].join(", ");
    match names.len().saturating_sub(max) {
        0 => shown,
        rest => format!("{shown} and {rest} more"),
    }
}

/// Whether the user is looking at the app right now.
pub fn is_focused(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .is_some_and(|w| w.is_focused().unwrap_or(false))
}

pub fn enabled(app: &AppHandle, key: &str) -> bool {
    app.state::<AppState>()
        .db(|db| db.app_setting(key))
        .ok()
        .flatten()
        .is_none_or(|v| v != "false")
}

/// Port of `TrackerNotificationHelper`'s entry point.
pub fn notify_new_chapters(app: &AppHandle, updates: &[(Manga, Vec<String>)]) {
    if !enabled(app, NOTIFY_CHAPTERS) {
        return;
    }
    let hide_adult = app
        .state::<AppState>()
        .db(|db| db.app_setting(NOTIFY_HIDE_ADULT))
        .ok()
        .flatten()
        .is_some_and(|v| v == "true");
    for n in new_chapters(updates, hide_adult) {
        show(app, n);
    }
}

pub fn show(app: &AppHandle, mut notification: Notification) {
    if app.state::<AppState>().lock.is_locked() {
        notification.title = "Rustatsu has news".into();
        notification.body = "Unlock the app to see them.".into();
    }
    tracing::info!(title = %notification.title, body = %notification.body, "notification");
    if let Err(e) = platform::show(app.clone(), &notification) {
        tracing::warn!("showing a notification: {e}");
    }
}

/// Brings the window forward and opens `route` in it. On macOS a click only does the first, by itself.
#[cfg_attr(any(target_os = "macos", target_os = "android"), allow(dead_code))]
pub fn open_route(app: &AppHandle, route: &str) {
    if let Some(window) = app.get_webview_window("main") {
        #[cfg(desktop)]
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    let _ = app.emit_to("main", "navigate", route);
}

#[cfg(windows)]
mod platform {
    use tauri_winrt_notification::Toast;

    const APP_ID: &str = "org.rustatsu.app";

    /// Windows shows toasts under the name registered for the app id. An app without an
    /// installer registers it itself; this is per user and needs no elevation.
    fn register() -> Result<(), String> {
        static DONE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        if DONE.get().is_none() {
            windows_registry::CURRENT_USER
                .create(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))
                .and_then(|key| key.set_string("DisplayName", "Rustatsu"))
                .map_err(|e| e.to_string())?;
            let _ = DONE.set(());
        }
        Ok(())
    }

    pub fn show(app: tauri::AppHandle, n: &super::Notification) -> Result<(), String> {
        register()?;
        let route = n.route.clone();
        Toast::new(APP_ID)
            .title(&n.title)
            .text1(&n.body)
            .on_activated(move |_| {
                super::open_route(&app, &route);
                Ok(())
            })
            .show()
            .map_err(|e| e.to_string())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    pub fn show(app: tauri::AppHandle, n: &super::Notification) -> Result<(), String> {
        static NAMED: std::sync::Once = std::sync::Once::new();
        // Shows the app's own name and icon. Only works for an installed app; a program started
        // from a terminal borrows those of the Finder.
        NAMED.call_once(|| {
            if let Err(e) = notify_rust::set_application(&app.config().identifier) {
                tracing::debug!("notifications without a name: {e}");
            }
        });
        notify_rust::Notification::new()
            .summary(&n.title)
            .body(&n.body)
            .show()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// Comes together with the work in the background, see HANDOFF.md.
#[cfg(target_os = "android")]
mod platform {
    pub fn show(_app: tauri::AppHandle, _n: &super::Notification) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "android")))]
mod platform {
    /// Waits for a click, so every notification has a thread until it is gone.
    pub fn show(app: tauri::AppHandle, n: &super::Notification) -> Result<(), String> {
        let mut notification = notify_rust::Notification::new();
        notification
            .appname("Rustatsu")
            // As the package installs them.
            .icon("rustatsu-app")
            .hint(notify_rust::Hint::DesktopEntry("Rustatsu".into()))
            .summary(&n.title)
            .body(&escaped(&n.body))
            .action("default", "Open");
        let route = n.route.clone();
        let wait = move || match notification.show() {
            Ok(shown) => shown.wait_for_action(|action| {
                if action == "default" {
                    super::open_route(&app, &route);
                }
            }),
            Err(e) => tracing::warn!("showing a notification: {e}"),
        };
        std::thread::Builder::new()
            .name("notification".into())
            .spawn(wait)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Desktops read the text as simple markup, and titles come from websites.
    fn escaped(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    #[test]
    fn titles_are_no_markup() {
        assert_eq!(escaped("<b>Tom & Jerry"), "&lt;b&gt;Tom &amp; Jerry");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(id: i64, rating: &str, chapters: usize) -> (Manga, Vec<String>) {
        let manga = serde_json::from_value(serde_json::json!({
            "id": id, "title": format!("T{id}"), "altTitles": [], "url": "/t", "publicUrl": "", "rating": -1.0,
            "contentRating": rating, "coverUrl": null, "tags": [], "state": null, "authors": [], "source": "TEST",
        }))
        .unwrap();
        (manga, (1..=chapters).map(|n| format!("Chapter {n}")).collect())
    }

    #[test]
    fn few_titles_are_named_and_many_are_summed_up() {
        let n = new_chapters(&[update(1, "SAFE", 1), update(2, "ADULT", 5)], false);
        assert_eq!(n[0].body, "New chapter: Chapter 1");
        assert_eq!(n[0].route, "#/manga/1");
        assert_eq!(
            n[1].body,
            "5 new chapters: Chapter 1, Chapter 2, Chapter 3 and 2 more"
        );

        assert_eq!(
            new_chapters(&[update(1, "SAFE", 1), update(2, "ADULT", 5)], true).len(),
            1
        );
        assert!(new_chapters(&[], false).is_empty());

        let many: Vec<_> = (1..=5).map(|i| update(i, "SAFE", 2)).collect();
        let n = new_chapters(&many, false);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].title, "10 new chapters in 5 titles");
        assert_eq!(n[0].body, "T1, T2, T3, T4 and 1 more");
        assert_eq!(n[0].route, "#/updates");
    }
}
