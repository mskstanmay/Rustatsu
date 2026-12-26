//! The library as the user sees it: titles with everything needed to sort and filter them,
//! and the categories they are in.

use rusqlite::params;
use rustatsu_model::Manga;
use serde::Serialize;

use crate::{Result, Storage, manga_from_row};

/// A library title. Covers all of Kotatsu's `ListSortOrder`s for favourites.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryRow {
    pub manga: Manga,
    pub added_at: i64,
    pub pinned: bool,
    /// Reading progress, `None` if never opened.
    pub percent: Option<f32>,
    pub read_at: Option<i64>,
    pub new_chapters: i32,
    /// When the latest chapter came out, 0 if unknown.
    pub updated_at: i64,
}

impl Storage {
    /// Titles of a category, or of every category shown in "All", pinned and newest first.
    pub fn library(&self, category_id: Option<i64>) -> Result<Vec<LibraryRow>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT m.*, MAX(f.created_at) AS added_at, MAX(f.pinned) AS is_pinned, h.percent AS percent,
                    h.updated_at AS read_at, COALESCE(t.chapters_new, 0) AS new_chapters,
                    COALESCE(t.last_chapter_date, 0) AS last_chapter_date
             FROM favourites f
             JOIN favourite_categories c ON c.category_id = f.category_id AND c.deleted_at = 0
             JOIN manga m ON m.manga_id = f.manga_id
             LEFT JOIN history h ON h.manga_id = f.manga_id AND h.deleted_at = 0
             LEFT JOIN tracks t ON t.manga_id = f.manga_id
             WHERE f.deleted_at = 0 AND CASE WHEN ?1 IS NULL THEN c.show_in_lib = 1 ELSE f.category_id = ?1 END
             GROUP BY f.manga_id ORDER BY is_pinned DESC, added_at DESC",
        )?;
        let rows = stmt.query_map([category_id], |r| {
            Ok(LibraryRow {
                manga: manga_from_row(r)?,
                added_at: r.get("added_at")?,
                pinned: r.get("is_pinned")?,
                percent: r.get("percent")?,
                read_at: r.get("read_at")?,
                new_chapters: r.get("new_chapters")?,
                updated_at: r.get("last_chapter_date")?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            let mut row = row?;
            row.manga.tags = self.tags_of(row.manga.id)?;
            out.push(row);
        }
        Ok(out)
    }

    /// Keeps a title at the top of its categories.
    pub fn set_favourite_pinned(&self, manga_id: i64, pinned: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE favourites SET pinned = ?2 WHERE manga_id = ?1",
            params![manga_id, pinned],
        )?;
        Ok(())
    }

    /// `order` is a `ListSortOrder` name.
    pub fn set_category_order(&self, id: i64, order: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE favourite_categories SET \"order\" = ?2 WHERE category_id = ?1",
            params![id, order],
        )?;
        Ok(())
    }

    /// Whether the titles of a category also appear under "All".
    pub fn set_category_visible(&self, id: i64, visible: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE favourite_categories SET show_in_lib = ?2 WHERE category_id = ?1",
            params![id, visible],
        )?;
        Ok(())
    }

    /// Puts the categories in the order of `ids`.
    pub fn reorder_categories(&mut self, ids: &[i64]) -> Result<()> {
        self.transaction(|db| {
            for (i, id) in ids.iter().enumerate() {
                db.conn.execute(
                    "UPDATE favourite_categories SET sort_key = ?2 WHERE category_id = ?1",
                    params![id, i as i64],
                )?;
            }
            Ok(())
        })
    }

    /// Removes reading history newer than `since` (Kotatsu's "last 2 hours", "today", all),
    /// or that of titles outside the library. Soft delete, like `delete_history`.
    pub fn clear_history(&self, since: i64, keep_library: bool) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE history SET deleted_at = ?2 WHERE deleted_at = 0 AND updated_at >= ?1
             AND NOT (?3 AND manga_id IN (SELECT manga_id FROM favourites WHERE deleted_at = 0))",
            params![since, crate::now_millis(), keep_library],
        )?)
    }

    /// Stored title with this web address.
    pub fn manga_by_public_url(&self, url: &str) -> Result<Option<Manga>> {
        let mut stmt = self
            .conn
            .prepare("SELECT manga_id FROM manga WHERE public_url = ?1 LIMIT 1")?;
        let id = stmt
            .query_map([url], |r| r.get::<_, i64>(0))?
            .next()
            .transpose()?;
        id.map_or(Ok(None), |id| self.get_manga(id))
    }

    /// Switches a source on or off. Port of `MangaSourcesRepository.setSourcesEnabled`.
    pub fn set_source_enabled(&self, name: &str, enabled: bool) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sources (source, enabled, sort_key) VALUES (?1, ?2, 0)
             ON CONFLICT(source) DO UPDATE SET enabled = excluded.enabled",
            params![name, enabled],
        )?;
        Ok(())
    }

    /// Sources the user switched off.
    pub fn switched_off_sources(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT source FROM sources WHERE enabled = 0")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HistoryEntry;
    use crate::testing::manga;

    #[test]
    fn library_rows_and_categories() {
        let mut db = Storage::open_in_memory().unwrap();
        for id in 1..=3 {
            db.upsert_manga(&manga(id)).unwrap();
        }
        let a = db.create_category("A").unwrap().id;
        let b = db.create_category("B").unwrap().id;
        db.add_favourite_with(1, a, 0, false, 10).unwrap();
        db.add_favourite_with(2, a, 0, false, 20).unwrap();
        db.add_favourite_with(2, b, 0, false, 30).unwrap();
        db.add_favourite_with(3, b, 0, false, 5).unwrap();
        db.upsert_history(&HistoryEntry {
            manga_id: 1,
            created_at: 1,
            updated_at: 50,
            chapter_id: 1,
            page: 0,
            scroll: 0.0,
            percent: 0.5,
            chapters_count: 2,
        })
        .unwrap();
        let ids = |db: &Storage, c| {
            let rows = db.library(c).unwrap();
            rows.iter().map(|r| r.manga.id).collect::<Vec<_>>()
        };
        assert_eq!(ids(&db, None), [2, 1, 3]);
        assert_eq!(ids(&db, Some(a)), [2, 1]);
        db.set_favourite_pinned(1, true).unwrap();
        let rows = db.library(Some(a)).unwrap();
        assert!(rows[0].pinned && !rows[1].pinned);
        assert_eq!((rows[0].percent, rows[0].read_at), (Some(0.5), Some(50)));
        assert_eq!(rows[1].percent, None);
        assert_eq!(rows[0].manga.tags.len(), 1);

        db.set_category_visible(b, false).unwrap();
        assert_eq!(ids(&db, None), [1, 2]);
        db.set_category_order(a, "ALPHABETIC").unwrap();
        db.reorder_categories(&[b, a]).unwrap();
        let categories = db.categories().unwrap();
        assert_eq!((categories[0].id, categories[0].show_in_library), (b, false));
        assert_eq!(categories[1].order, "ALPHABETIC");
        assert_eq!(
            db.manga_by_public_url("https://site.test/3").unwrap().unwrap().id,
            3
        );
    }

    #[test]
    fn history_is_cleared_by_time() {
        let db = Storage::open_in_memory().unwrap();
        for id in 1..=3 {
            db.upsert_manga(&manga(id)).unwrap();
            db.upsert_history(&HistoryEntry {
                manga_id: id,
                created_at: 1,
                updated_at: id * 100,
                chapter_id: 1,
                page: 0,
                scroll: 0.0,
                percent: 0.5,
                chapters_count: 2,
            })
            .unwrap();
        }
        let a = db.create_category("A").unwrap().id;
        db.add_favourite(1, a).unwrap();
        assert_eq!(db.clear_history(300, false).unwrap(), 1);
        assert_eq!(db.clear_history(0, true).unwrap(), 1);
        assert_eq!(db.history(9).unwrap()[0].0.manga_id, 1);
        assert_eq!(db.clear_history(0, false).unwrap(), 1);
        assert!(db.history(9).unwrap().is_empty());
    }

    #[test]
    fn sources_can_be_switched_off() {
        let db = Storage::open_in_memory().unwrap();
        db.set_source_pinned("A", true).unwrap();
        db.set_source_enabled("A", false).unwrap();
        db.set_source_enabled("B", true).unwrap();
        assert_eq!(db.switched_off_sources().unwrap(), ["A"]);
        db.set_source_enabled("A", true).unwrap();
        assert!(db.switched_off_sources().unwrap().is_empty());
        assert!(
            db.source_usage()
                .unwrap()
                .iter()
                .any(|(n, pinned, _)| n == "A" && *pinned)
        );
    }
}
