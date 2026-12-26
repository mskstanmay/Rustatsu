//! Reading time. Port of `StatsCollector` and of `StatsRepository.getReadingStats`.

use std::sync::Mutex;

use rustatsu_model::Manga;
use rustatsu_storage::{ReadingSession, now_millis};
use serde::Serialize;
use tauri::State;

use crate::commands::CmdResult;
use crate::ipc::Js;
use crate::state::AppState;

pub const STATS_ENABLED: &str = "stats_on";

/// Longer than this on one page is not reading. Upstream ends a session when the app goes to
/// the background; a desktop window stays open, so the pause itself has to end it.
const MAX_PAUSE: i64 = 10 * 60 * 1000;

struct Entry {
    session: ReadingSession,
    place: (i64, i32),
    changed_at: i64,
}

/// The title open in the reader.
#[derive(Default)]
pub struct Collector(Mutex<Option<Entry>>);

impl Collector {
    /// Port of `onStateChanged`: returns the session to store, once there is something to it.
    pub fn on_state(&self, manga_id: i64, chapter: i64, page: i32, now: i64) -> Option<ReadingSession> {
        let mut current = self.0.lock().ok()?;
        let place = (chapter, page);
        match current.as_mut() {
            Some(e) if e.session.manga_id == manga_id && now - e.changed_at <= MAX_PAUSE => {
                e.session.duration = now - e.session.started_at;
                e.session.pages += i32::from(e.place != place);
                e.place = place;
                e.changed_at = now;
                Some(e.session.clone())
            }
            _ => {
                *current = Some(Entry {
                    session: ReadingSession {
                        manga_id,
                        started_at: now,
                        duration: 0,
                        pages: 0,
                    },
                    place,
                    changed_at: now,
                });
                None
            }
        }
    }

    /// Port of `onPause`.
    pub fn end(&self) {
        if let Ok(mut current) = self.0.lock() {
            *current = None;
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsDto {
    enabled: bool,
    items: Vec<TimeDto>,
}

#[derive(Serialize)]
pub struct TimeDto {
    manga: Manga,
    /// Milliseconds.
    duration: i64,
    pages: i64,
}

/// Reading time per title in the last `days`, or since the beginning.
#[tauri::command(async)]
pub fn reading_stats(
    state: State<'_, AppState>,
    days: Option<i64>,
    category_id: Option<i64>,
) -> CmdResult<Js<StatsDto>> {
    let from = days.map_or(0, |d| now_millis() - d * 24 * 60 * 60 * 1000);
    let categories: Vec<i64> = category_id.into_iter().collect();
    state.db(|db| {
        Ok(Js(StatsDto {
            enabled: db.app_setting(STATS_ENABLED)?.as_deref() == Some("true"),
            items: db
                .reading_times(from, &categories)?
                .into_iter()
                .map(|t| TimeDto {
                    manga: t.manga,
                    duration: t.duration,
                    pages: t.pages,
                })
                .collect(),
        }))
    })
}

#[tauri::command(async)]
pub fn clear_stats(state: State<'_, AppState>) -> CmdResult<()> {
    state.stats.end();
    state.db(|db| db.clear_stats())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_pages_and_ends_after_a_long_pause() {
        let c = Collector::default();
        assert_eq!(c.on_state(1, 10, 0, 1000), None);
        let s = c.on_state(1, 10, 1, 5000).unwrap();
        assert_eq!((s.started_at, s.duration, s.pages), (1000, 4000, 1));
        // Scrolling inside a page adds time, not pages.
        assert_eq!(c.on_state(1, 10, 1, 6000).unwrap().pages, 1);
        assert_eq!(c.on_state(1, 11, 1, 7000).unwrap().pages, 2);
        // Left open over night: a new session, the night is not counted.
        assert_eq!(c.on_state(1, 11, 2, 7001 + MAX_PAUSE), None);
        // Another title.
        assert_eq!(c.on_state(2, 1, 0, 7002 + MAX_PAUSE), None);
        c.end();
        assert_eq!(c.on_state(2, 1, 1, 7003 + MAX_PAUSE), None);
    }
}
