//! What the user changed about single titles, and saved filters of sources. Ports of
//! `MangaPrefsEntity` and `SavedFiltersRepository`.

use rusqlite::{OptionalExtension, Row, params};
use rustatsu_model::{ContentRating, MangaListFilter};
use serde::{Deserialize, Serialize};

use crate::{Error, Result, Storage};

/// Settings of one title. Port of `MangaPrefsEntity`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MangaPrefs {
    /// Reader layout the user chose, as an id of Kotatsu's `ReaderMode`: 1 left to right, 2 one
    /// column, 3 right to left, 4 vertical pages (not offered here).
    pub mode: Option<i32>,
    /// `-1.0..=1.0`, 0 leaves pages as they are.
    pub brightness: f32,
    pub contrast: f32,
    pub invert: bool,
    pub grayscale: bool,
    pub book: bool,
    pub title: Option<String>,
    pub cover_url: Option<String>,
    pub content_rating: Option<ContentRating>,
}

impl MangaPrefs {
    fn from_row(r: &Row<'_>) -> rusqlite::Result<Self> {
        let rating: Option<String> = r.get("content_rating_override")?;
        Ok(Self {
            mode: r.get("mode")?,
            brightness: r.get("cf_brightness")?,
            contrast: r.get("cf_contrast")?,
            invert: r.get("cf_invert")?,
            grayscale: r.get("cf_grayscale")?,
            book: r.get("cf_book")?,
            title: r.get("title_override")?,
            cover_url: r.get("cover_override")?,
            content_rating: rating.and_then(|r| r.parse().ok()),
        })
    }
}

/// Port of `PersistableFilter`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedFilter {
    pub name: String,
    pub source: String,
    pub filter: MangaListFilter,
}

impl Storage {
    pub fn manga_prefs(&self, manga_id: i64) -> Result<Option<MangaPrefs>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM preferences WHERE manga_id = ?1",
                [manga_id],
                MangaPrefs::from_row,
            )
            .optional()?)
    }

    /// The settings of every title that has some.
    pub fn all_manga_prefs(&self) -> Result<Vec<(i64, MangaPrefs)>> {
        let mut stmt = self.conn.prepare("SELECT * FROM preferences")?;
        let rows = stmt.query_map([], |r| Ok((r.get("manga_id")?, MangaPrefs::from_row(r)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Stores the settings of a known title; default ones are not worth a row.
    pub fn set_manga_prefs(&self, manga_id: i64, p: &MangaPrefs) -> Result<()> {
        if *p == MangaPrefs::default() {
            self.conn
                .execute("DELETE FROM preferences WHERE manga_id = ?1", [manga_id])?;
            return Ok(());
        }
        self.conn.execute(
            "INSERT OR REPLACE INTO preferences (manga_id, cf_brightness, cf_contrast, cf_invert, cf_grayscale,
                cf_book, title_override, cover_override, content_rating_override, mode)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                manga_id,
                p.brightness,
                p.contrast,
                p.invert,
                p.grayscale,
                p.book,
                p.title,
                p.cover_url,
                p.content_rating.map(ContentRating::as_str),
                p.mode,
            ],
        )?;
        Ok(())
    }

    /// Saved filters of one source, or of all.
    pub fn saved_filters(&self, source: Option<&str>) -> Result<Vec<SavedFilter>> {
        let mut stmt = self.conn.prepare(
            "SELECT name, source, filter FROM saved_filters WHERE ?1 IS NULL OR source = ?1 ORDER BY source, name",
        )?;
        let rows = stmt.query_map([source], |r| {
            let filter: String = r.get(2)?;
            Ok((r.get(0)?, r.get(1)?, filter))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (name, source, filter) = row?;
            // One damaged record must not hide the others.
            if let Ok(filter) = serde_json::from_str(&filter) {
                out.push(SavedFilter { name, source, filter });
            }
        }
        Ok(out)
    }

    /// Saves a filter; one with the same name is replaced, as upstream does.
    pub fn save_filter(&self, f: &SavedFilter) -> Result<()> {
        let filter = serde_json::to_string(&f.filter).map_err(|e| Error::Backup(e.to_string()))?;
        self.conn.execute(
            "INSERT OR REPLACE INTO saved_filters (source, name, filter) VALUES (?1, ?2, ?3)",
            params![f.source, f.name, filter],
        )?;
        Ok(())
    }

    pub fn delete_filter(&self, source: &str, name: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM saved_filters WHERE source = ?1 AND name = ?2",
            [source, name],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::manga;

    #[test]
    fn title_settings() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_manga(&manga(1)).unwrap();
        assert_eq!(db.manga_prefs(1).unwrap(), None);
        let prefs = MangaPrefs {
            mode: Some(2),
            brightness: 0.25,
            invert: true,
            title: Some("Mine".into()),
            content_rating: Some(ContentRating::Adult),
            ..Default::default()
        };
        db.set_manga_prefs(1, &prefs).unwrap();
        assert_eq!(db.manga_prefs(1).unwrap(), Some(prefs.clone()));
        assert_eq!(db.all_manga_prefs().unwrap(), [(1, prefs)]);
        db.set_manga_prefs(1, &MangaPrefs::default()).unwrap();
        assert!(db.all_manga_prefs().unwrap().is_empty());
    }

    #[test]
    fn filters_are_kept_per_source() {
        let db = Storage::open_in_memory().unwrap();
        let filter = |source: &str, name: &str, year| SavedFilter {
            name: name.into(),
            source: source.into(),
            filter: MangaListFilter {
                year,
                ..Default::default()
            },
        };
        db.save_filter(&filter("A", "x", 1999)).unwrap();
        db.save_filter(&filter("A", "x", 2001)).unwrap();
        db.save_filter(&filter("B", "x", 0)).unwrap();
        assert_eq!(db.saved_filters(Some("A")).unwrap(), [filter("A", "x", 2001)]);
        assert_eq!(db.saved_filters(None).unwrap().len(), 2);
        db.delete_filter("A", "x").unwrap();
        assert!(db.saved_filters(Some("A")).unwrap().is_empty());
    }

    /// Filters imported before this version were kept as text.
    #[test]
    fn filters_kept_from_backups_move_into_their_table() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        for sql in &crate::schema::MIGRATIONS[..6] {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute_batch(
            r#"PRAGMA user_version = 6;
            INSERT INTO preserved_backup_sections VALUES ('saved_filters',
                '[{"name":"n","source":"S","filter":{"tags":[{"title":"T","key":"t","source":"S"}],"year":2020}},{"odd":1}]');"#,
        )
        .unwrap();
        let db = Storage::init(conn).unwrap();
        let filters = db.saved_filters(None).unwrap();
        assert_eq!(filters.len(), 1);
        assert_eq!((filters[0].filter.tags.len(), filters[0].filter.year), (1, 2020));
        assert_eq!(
            db.conn
                .query_row("SELECT count(*) FROM preserved_backup_sections", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
