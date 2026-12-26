//! New-chapter tracking. Port of Kotatsu's `TracksDao`, `TrackLogsDao` and the
//! persistence half of `TrackingRepository`.

use rusqlite::{OptionalExtension, Row, params};
use rustatsu_model::Manga;
use serde::Serialize;

use crate::{Result, Storage, manga_from_row, now_millis};

/// Port of `MAX_LOG_SIZE`.
const MAX_LOG_SIZE: i64 = 120;

/// Port of `TrackEntity.TrackerResult`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackResult {
    None = 0,
    HasUpdate = 1,
    NoUpdate = 2,
    Failed = 3,
    ExternalModification = 4,
}

/// Tracker state of one title (Kotatsu `TrackEntity`).
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub manga_id: i64,
    /// `0` until the first successful check.
    pub last_chapter_id: i64,
    pub new_chapters: i32,
    pub last_check_time: i64,
    pub last_chapter_date: i64,
    pub last_result: i32,
    pub last_error: Option<String>,
}

impl Track {
    /// Port of `TrackEntity.create`.
    pub fn new(manga_id: i64) -> Self {
        Self {
            manga_id,
            last_chapter_id: 0,
            new_chapters: 0,
            last_check_time: 0,
            last_chapter_date: 0,
            last_result: TrackResult::None as i32,
            last_error: None,
        }
    }

    fn from_row(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            manga_id: r.get("manga_id")?,
            last_chapter_id: r.get("last_chapter_id")?,
            new_chapters: r.get("chapters_new")?,
            last_check_time: r.get("last_check_time")?,
            last_chapter_date: r.get("last_chapter_date")?,
            last_result: r.get("last_result")?,
            last_error: r.get("last_error")?,
        })
    }
}

/// One entry of the updates feed (Kotatsu `TrackingLogItem`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackLogItem {
    pub log_id: i64,
    pub manga: Manga,
    pub chapters: Vec<String>,
    pub created_at: i64,
    pub unread: bool,
}

impl Storage {
    /// Port of `TrackingRepository.updateTracks` with Kotatsu's default track source
    /// (favourites in tracked categories): adds missing tracks, drops unused ones.
    pub fn sync_tracks(&self) -> Result<()> {
        const TRACKED: &str = "SELECT f.manga_id FROM favourites f
             JOIN favourite_categories c ON c.category_id = f.category_id
             WHERE f.deleted_at = 0 AND c.deleted_at = 0 AND c.track = 1";
        self.conn.execute(
            &format!("DELETE FROM tracks WHERE manga_id NOT IN ({TRACKED})"),
            [],
        )?;
        self.conn.execute(
            &format!(
                "INSERT OR IGNORE INTO tracks (manga_id, last_chapter_id, chapters_new, last_check_time,
                                               last_chapter_date, last_result)
                 SELECT DISTINCT manga_id, 0, 0, 0, 0, 0 FROM ({TRACKED})"
            ),
            [],
        )?;
        Ok(())
    }

    /// Every tracked title, least recently checked first.
    pub fn tracks(&self) -> Result<Vec<(Track, Manga)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT t.*, m.* FROM tracks t JOIN manga m ON m.manga_id = t.manga_id ORDER BY t.last_check_time",
        )?;
        let rows = stmt.query_map([], |r| Ok((Track::from_row(r)?, manga_from_row(r)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn track(&self, manga_id: i64) -> Result<Option<Track>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM tracks WHERE manga_id = ?1",
                [manga_id],
                Track::from_row,
            )
            .optional()?)
    }

    pub fn upsert_track(&self, t: &Track) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO tracks (manga_id, last_chapter_id, chapters_new, last_check_time,
                                            last_chapter_date, last_result, last_error)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                t.manga_id,
                t.last_chapter_id,
                t.new_chapters,
                t.last_check_time,
                t.last_chapter_date,
                t.last_result,
                t.last_error
            ],
        )?;
        Ok(())
    }

    /// Adds a feed entry and trims the feed to Kotatsu's maximum size.
    pub fn add_track_log(&self, manga_id: i64, chapters: &[String]) -> Result<()> {
        self.conn.execute(
            "INSERT INTO track_logs (manga_id, chapters, created_at, unread) VALUES (?1, ?2, ?3, 1)",
            params![manga_id, chapters.join("\n"), now_millis()],
        )?;
        self.conn.execute(
            "DELETE FROM track_logs WHERE id NOT IN (SELECT id FROM track_logs ORDER BY created_at DESC, id DESC LIMIT ?1)",
            [MAX_LOG_SIZE],
        )?;
        Ok(())
    }

    /// Updates feed, newest first.
    pub fn track_logs(&self) -> Result<Vec<TrackLogItem>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT l.id AS log_id, l.chapters AS log_chapters, l.created_at AS log_created_at, l.unread, m.*
             FROM track_logs l JOIN manga m ON m.manga_id = l.manga_id
             ORDER BY l.created_at DESC, l.id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let chapters: String = r.get("log_chapters")?;
            Ok(TrackLogItem {
                log_id: r.get("log_id")?,
                manga: manga_from_row(r)?,
                chapters: chapters.lines().map(str::to_owned).collect(),
                created_at: r.get("log_created_at")?,
                unread: r.get("unread")?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn unread_track_logs(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM track_logs WHERE unread = 1", [], |r| {
                r.get(0)
            })?)
    }

    /// Marks one title's feed entries as read, or every entry with `None`.
    pub fn mark_track_logs_read(&self, manga_id: Option<i64>) -> Result<()> {
        self.conn.execute(
            "UPDATE track_logs SET unread = 0 WHERE ?1 IS NULL OR manga_id = ?1",
            [manga_id],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::sample_manga;

    #[test]
    fn tracks_follow_tracked_favourites() {
        let s = Storage::open_in_memory().unwrap();
        for id in 1..=3 {
            s.upsert_manga(&sample_manga(id)).unwrap();
        }
        let reading = s.create_category("Reading").unwrap();
        let done = s.create_category("Finished").unwrap();
        s.set_category_track(done.id, false).unwrap();
        s.add_favourite(1, reading.id).unwrap();
        s.add_favourite(2, done.id).unwrap();
        s.sync_tracks().unwrap();
        let ids = |s: &Storage| {
            s.tracks()
                .unwrap()
                .iter()
                .map(|(t, _)| t.manga_id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&s), [1]);

        // A sync keeps the state of existing tracks.
        let mut track = Track::new(1);
        track.new_chapters = 2;
        s.upsert_track(&track).unwrap();
        s.sync_tracks().unwrap();
        assert_eq!(s.track(1).unwrap().unwrap().new_chapters, 2);

        s.remove_favourite(1, reading.id).unwrap();
        s.sync_tracks().unwrap();
        assert!(ids(&s).is_empty());
    }

    #[test]
    fn log_is_trimmed_and_marked_read() {
        let s = Storage::open_in_memory().unwrap();
        s.upsert_manga(&sample_manga(1)).unwrap();
        for i in 0..MAX_LOG_SIZE + 5 {
            s.add_track_log(1, &[format!("Chapter {i}"), "Extra".into()])
                .unwrap();
        }
        let logs = s.track_logs().unwrap();
        assert_eq!(logs.len() as i64, MAX_LOG_SIZE);
        assert_eq!(
            logs[0].chapters,
            [format!("Chapter {}", MAX_LOG_SIZE + 4), "Extra".into()]
        );
        s.mark_track_logs_read(Some(1)).unwrap();
        assert_eq!(s.unread_track_logs().unwrap(), 0);
        s.add_track_log(1, &["New".into()]).unwrap();
        s.mark_track_logs_read(None).unwrap();
        assert_eq!(s.unread_track_logs().unwrap(), 0);
    }
}
