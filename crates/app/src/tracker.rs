//! New-chapter checks for library titles. Port of `CheckNewChaptersUseCase` and
//! `TrackingRepository.saveUpdates`; Kotatsu's `TrackWorker` becomes a command.

use std::sync::atomic::{AtomicBool, Ordering};

use futures::StreamExt;
use rustatsu_model::{Manga, MangaChapter};
use rustatsu_storage::{Storage, Track, TrackResult, now_millis};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::CmdResult;
use crate::library::{compare, preferred_branch};
use crate::state::AppState;

pub const TRACKER_NO_ADULT: &str = "tracker_no_nsfw";
/// `DOWNLOADED`: new chapters of titles that have downloads are downloaded too.
pub const TRACKER_DOWNLOAD: &str = "tracker_download";

/// Port of `TrackWorker.MAX_PARALLELISM`-style throttling: be gentle to websites.
const MAX_PARALLELISM: usize = 4;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackProgress {
    done: usize,
    total: usize,
    /// Titles with new chapters so far.
    updated: usize,
    failed: usize,
    finished: bool,
}

/// Checks every tracked title; progress is emitted as `tracker` events. `background` checks
/// always notify; one the user started only does if they have switched to another window.
#[tauri::command]
pub async fn check_updates(app: AppHandle, background: bool) -> CmdResult<TrackProgress> {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::AcqRel) {
        return Err("Already checking for new chapters".into());
    }
    let result = run(&app, background).await;
    RUNNING.store(false, Ordering::Release);
    result
}

async fn run(app: &AppHandle, background: bool) -> CmdResult<TrackProgress> {
    let state = app.state::<AppState>();
    let mut tracks = state.db(|db| {
        db.sync_tracks()?;
        db.tracks()
    })?;
    let no_adult = state.is_on(TRACKER_NO_ADULT)?;
    tracks.retain(|(_, m)| m.source != crate::local::LOCAL && !(no_adult && crate::notify::is_adult(m)));
    let mut progress = TrackProgress {
        total: tracks.len(),
        ..Default::default()
    };
    let _ = app.emit("tracker", &progress);
    let mut updates = Vec::new();
    let state = state.inner();
    let mut checks = futures::stream::iter(tracks)
        .map(|(track, manga)| async move {
            let result = match state.parser(&manga.source) {
                Ok(parser) => parser.get_details(&manga).await.map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            (track, result)
        })
        .buffer_unordered(MAX_PARALLELISM);
    while let Some((track, result)) = checks.next().await {
        progress.done += 1;
        let manga = result.as_ref().ok().cloned();
        match state.db(|db| save_result(db, track, result))? {
            (TrackResult::HasUpdate, chapters) => {
                progress.updated += 1;
                updates.extend(manga.map(|m| (m, chapters)));
            }
            (TrackResult::Failed, _) => progress.failed += 1,
            _ => {}
        }
        let _ = app.emit("tracker", &progress);
    }
    if state.db(|db| db.app_setting(TRACKER_DOWNLOAD))?.as_deref() == Some("DOWNLOADED") {
        download(app, state, &updates)?;
    }
    let updates: Vec<_> = updates
        .into_iter()
        .map(|(manga, chapters)| (manga, names(&chapters)))
        .collect();
    progress.finished = true;
    let _ = app.emit("tracker", &progress);
    tracing::info!(?progress, "tracker finished");
    if background || !crate::notify::is_focused(app) {
        crate::notify::notify_new_chapters(app, &updates);
    }
    Ok(progress)
}

fn names(chapters: &[MangaChapter]) -> Vec<String> {
    chapters.iter().map(MangaChapter::display_name).collect()
}

/// Port of `TrackerDownloadStrategy.DOWNLOADED`.
fn download(app: &AppHandle, state: &AppState, updates: &[(Manga, Vec<MangaChapter>)]) -> CmdResult<()> {
    let local = state.local_titles()?;
    for (manga, chapters) in updates {
        if !local.iter().any(|t| t.manga.id == manga.id) {
            continue;
        }
        crate::downloads::enqueue(app, state, manga.clone(), chapters.clone())?;
    }
    Ok(())
}

/// Stores the outcome of one check and returns it with the new chapters.
fn save_result(
    db: &Storage,
    track: Track,
    result: Result<Manga, String>,
) -> rustatsu_storage::Result<(TrackResult, Vec<MangaChapter>)> {
    let manga = match result {
        Ok(m) => m,
        Err(e) => {
            tracing::debug!(manga = track.manga_id, "track failed: {e}");
            db.upsert_track(&Track {
                last_check_time: now_millis(),
                last_result: TrackResult::Failed as i32,
                last_error: Some(e),
                ..track
            })?;
            return Ok((TrackResult::Failed, Vec::new()));
        }
    };
    // Port of `getBranch`: the branch being read, else the tracked chapter's branch.
    let reading = db
        .history_for(track.manga_id)?
        .map(|h| h.chapter_id)
        .filter(|id| manga.find_chapter(*id).is_some());
    let branch = preferred_branch(&manga, reading.or(Some(track.last_chapter_id)));
    let chapters = manga.chapters_in_branch(branch.as_deref());
    let new = compare(track.last_chapter_id, &chapters);
    let last = chapters.last();
    let result = if new.chapters.is_empty() {
        TrackResult::NoUpdate
    } else {
        TrackResult::HasUpdate
    };
    db.upsert_track(&Track {
        manga_id: track.manga_id,
        last_chapter_id: last.map_or(0, |c| c.id),
        new_chapters: if new.is_valid {
            track.new_chapters + new.chapters.len() as i32
        } else {
            0
        },
        last_check_time: now_millis(),
        last_chapter_date: last
            .map(|c| c.upload_date)
            .filter(|d| *d != 0)
            .unwrap_or(track.last_chapter_date),
        last_result: result as i32,
        last_error: None,
    })?;
    if !new.chapters.is_empty() {
        db.save_chapters(track.manga_id, manga.chapters.as_deref().unwrap_or_default())?;
        db.add_track_log(track.manga_id, &names(&new.chapters))?;
    }
    Ok((result, new.chapters))
}

/// Lowers the new-chapter counter as the reader reaches the new chapters. Port of
/// `CheckNewChaptersUseCase.invoke(manga, currentChapterId)`.
pub fn on_chapter_read(db: &Storage, manga_id: i64, chapter_id: i64) -> rustatsu_storage::Result<()> {
    let Some(track) = db.track(manga_id)?.filter(|t| t.new_chapters > 0) else {
        return Ok(());
    };
    let Some(manga) = db.get_manga(manga_id)? else {
        return Ok(());
    };
    let Some(current) = manga.find_chapter(chapter_id) else {
        return Ok(());
    };
    let chapters = manga.chapters_in_branch(current.branch.as_deref());
    let index = chapters.iter().position(|c| c.id == chapter_id).unwrap_or(0) as i32;
    let last = chapters.len() as i32 - 1;
    if index > last - track.new_chapters {
        let new_chapters = last - index;
        db.upsert_track(&Track {
            new_chapters,
            ..track
        })?;
        if new_chapters == 0 {
            db.mark_track_logs_read(Some(manga_id))?;
        }
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatesDto {
    items: Vec<rustatsu_storage::TrackLogItem>,
    tracked: usize,
    failed: usize,
    last_check: i64,
}

#[tauri::command(async)]
pub fn updates(state: State<'_, AppState>) -> CmdResult<crate::ipc::Js<UpdatesDto>> {
    state.db(|db| {
        db.sync_tracks()?;
        let tracks = db.tracks()?;
        Ok(crate::ipc::Js(UpdatesDto {
            items: db.track_logs()?,
            tracked: tracks.len(),
            failed: tracks
                .iter()
                .filter(|(t, _)| t.last_result == TrackResult::Failed as i32)
                .count(),
            last_check: tracks.iter().map(|(t, _)| t.last_check_time).max().unwrap_or(0),
        }))
    })
}

#[tauri::command(async)]
pub fn unread_updates(state: State<'_, AppState>) -> CmdResult<i64> {
    state.db(|db| db.unread_track_logs())
}

#[tauri::command(async)]
pub fn mark_updates_read(state: State<'_, AppState>, manga_id: Option<crate::ipc::Id>) -> CmdResult<()> {
    state.db(|db| db.mark_track_logs_read(manga_id.map(|id| id.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manga(count: i64) -> Manga {
        let chapters: Vec<_> = (1..=count)
            .map(|n| {
                serde_json::json!({"id": n, "title": null, "number": n as f32, "volume": 0, "url": "", "scanlator": null,
                    "uploadDate": n, "branch": null, "source": "TEST"})
            })
            .collect();
        serde_json::from_value(serde_json::json!({
            "id": 1, "title": "T", "altTitles": [], "url": "/t", "publicUrl": "", "rating": -1.0,
            "contentRating": null, "coverUrl": null, "tags": [], "state": null, "authors": [],
            "source": "TEST", "chapters": chapters,
        }))
        .unwrap()
    }

    #[test]
    fn counts_new_chapters_until_they_are_read() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_manga(&manga(0)).unwrap();
        let category = db.create_category("Reading").unwrap();
        db.add_favourite(1, category.id).unwrap();
        db.sync_tracks().unwrap();
        let check = |result| save_result(&db, db.track(1).unwrap().unwrap(), result).unwrap().0;

        // The first check only records where the title is.
        assert_eq!(check(Ok(manga(3))), TrackResult::NoUpdate);
        assert!(db.track_logs().unwrap().is_empty());
        assert_eq!(check(Ok(manga(5))), TrackResult::HasUpdate);
        assert_eq!(db.track_logs().unwrap()[0].chapters, ["Chapter 4", "Chapter 5"]);
        // A failure keeps the counter.
        assert_eq!(check(Err("offline".into())), TrackResult::Failed);
        assert_eq!(db.track(1).unwrap().unwrap().new_chapters, 2);

        on_chapter_read(&db, 1, 2).unwrap();
        assert_eq!(db.track(1).unwrap().unwrap().new_chapters, 2);
        on_chapter_read(&db, 1, 4).unwrap();
        assert_eq!(db.track(1).unwrap().unwrap().new_chapters, 1);
        on_chapter_read(&db, 1, 5).unwrap();
        assert_eq!(db.track(1).unwrap().unwrap().new_chapters, 0);
        assert_eq!(db.unread_track_logs().unwrap(), 0);
    }
}
