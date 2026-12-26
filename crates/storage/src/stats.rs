//! Reading statistics. Port of `StatsDao` and of the storage half of `StatsRepository`.

use rusqlite::{Row, params};
use rustatsu_model::Manga;
use serde::{Deserialize, Serialize};

use crate::{Result, Storage, manga_from_row};

/// One stretch of reading (Kotatsu `StatsEntity`). Serialized like its backup record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingSession {
    pub manga_id: i64,
    pub started_at: i64,
    /// Milliseconds.
    pub duration: i64,
    pub pages: i32,
}

/// Time spent with one title.
#[derive(Debug, Clone)]
pub struct ReadingTime {
    pub manga: Manga,
    pub duration: i64,
    pub pages: i64,
}

fn session_from_row(r: &Row<'_>) -> rusqlite::Result<ReadingSession> {
    Ok(ReadingSession {
        manga_id: r.get("manga_id")?,
        started_at: r.get("started_at")?,
        duration: r.get("duration")?,
        pages: r.get("pages")?,
    })
}

impl Storage {
    pub fn upsert_session(&self, s: &ReadingSession) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO stats (manga_id, started_at, duration, pages) VALUES (?1, ?2, ?3, ?4)",
            params![s.manga_id, s.started_at, s.duration, s.pages],
        )?;
        Ok(())
    }

    /// Sessions since `from`, oldest first; of one title or, with `None`, of all.
    pub fn sessions(&self, manga_id: Option<i64>, from: i64) -> Result<Vec<ReadingSession>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT * FROM stats WHERE started_at >= ?2 AND (?1 IS NULL OR manga_id = ?1) ORDER BY started_at",
        )?;
        let rows = stmt.query_map(params![manga_id, from], session_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Port of `getDurationStats`: titles by reading time, without those removed from the
    /// history. An empty `categories` means the whole library.
    pub fn reading_times(&self, from: i64, categories: &[i64]) -> Result<Vec<ReadingTime>> {
        let filter = if categories.is_empty() {
            String::new()
        } else {
            let ids: Vec<_> = categories.iter().map(i64::to_string).collect();
            // Deviation: upstream also counts titles that were removed from the category.
            format!(
                "AND s.manga_id IN (SELECT manga_id FROM favourites WHERE deleted_at = 0 AND category_id IN ({}))",
                ids.join(",")
            )
        };
        let mut stmt = self.conn.prepare(&format!(
            "SELECT m.*, SUM(s.duration) AS total_duration, SUM(s.pages) AS total_pages
             FROM stats s JOIN manga m ON m.manga_id = s.manga_id
             WHERE (SELECT deleted_at FROM history h WHERE h.manga_id = s.manga_id) = 0
               AND s.started_at >= ?1 {filter}
             GROUP BY m.manga_id ORDER BY total_duration DESC"
        ))?;
        let rows = stmt.query_map([from], |r| {
            Ok(ReadingTime {
                manga: manga_from_row(r)?,
                duration: r.get("total_duration")?,
                pages: r.get("total_pages")?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Port of `getTimePerPage`: milliseconds per page of this title, or of all titles
    /// while fewer than ten of its pages were read. `0` if unknown.
    pub fn time_per_page(&self, manga_id: i64) -> Result<i64> {
        let average = |id: Option<i64>| {
            self.conn.query_row(
                "SELECT IFNULL(SUM(pages), 0), IFNULL(SUM(duration) / SUM(pages), 0)
                 FROM stats WHERE ?1 IS NULL OR manga_id = ?1",
                [id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
        };
        let (pages, time) = average(Some(manga_id))?;
        Ok(if pages >= 10 { time } else { average(None)?.1 })
    }

    pub fn clear_stats(&self) -> Result<()> {
        self.conn.execute("DELETE FROM stats", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HistoryEntry;
    use crate::testing::manga;

    #[test]
    fn sums_time_by_title() {
        let db = Storage::open_in_memory().unwrap();
        for id in 1..=3 {
            db.upsert_manga(&manga(id)).unwrap();
            db.upsert_history(&HistoryEntry {
                manga_id: id,
                created_at: 0,
                updated_at: 0,
                chapter_id: 1,
                page: 0,
                scroll: 0.0,
                percent: 0.0,
                chapters_count: 1,
            })
            .unwrap();
        }
        let session = |manga_id, started_at, duration, pages| ReadingSession {
            manga_id,
            started_at,
            duration,
            pages,
        };
        for s in [
            session(1, 10, 100, 2),
            session(1, 20, 5_000, 10),
            session(2, 30, 9_000, 3),
            session(3, 40, 99_000, 9),
        ] {
            db.upsert_session(&s).unwrap();
        }
        // The same start replaces the session instead of adding one.
        db.upsert_session(&session(1, 10, 1_000, 2)).unwrap();
        db.delete_history(3).unwrap();
        let times = |from, categories: &[i64]| -> Vec<_> {
            let times = db.reading_times(from, categories).unwrap();
            times
                .into_iter()
                .map(|t| (t.manga.id, t.duration, t.pages))
                .collect()
        };
        assert_eq!(times(0, &[]), [(2, 9_000, 3), (1, 6_000, 12)]);
        assert_eq!(times(25, &[]), [(2, 9_000, 3)]);
        let category = db.create_category("c").unwrap().id;
        db.add_favourite(1, category).unwrap();
        assert_eq!(times(0, &[category]), [(1, 6_000, 12)]);
        assert_eq!(db.time_per_page(1).unwrap(), 500);
        assert_eq!(db.time_per_page(2).unwrap(), 114_000 / 24);
        assert_eq!(db.sessions(Some(1), 15).unwrap().len(), 1);
        assert_eq!(db.sessions(None, 0).unwrap().len(), 4);
        db.clear_stats().unwrap();
        assert_eq!(db.time_per_page(1).unwrap(), 0);
    }
}
