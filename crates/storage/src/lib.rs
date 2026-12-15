//! Library storage for Rustatsu: titles, chapters, reading history, favourites,
//! bookmarks and per-source settings in SQLite, plus Kotatsu backup import.
//!
//! Data mapping follows Kotatsu's `EntityMapping.kt` (newline-joined alt titles and
//! authors, tag ids = `longHashCode("<key>_<SOURCE>")`, soft deletes via
//! `deleted_at`), so imported Kotatsu data behaves the same way here.
//!
//! The API is synchronous; async callers should use `spawn_blocking`.

pub mod backup;
mod schema;

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Row, params};
use rustatsu_model::{ContentRating, Manga, MangaChapter, MangaState, MangaTag, OrderedSet, long_hash_code};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("backup error: {0}")]
    Backup(String),
    #[error("not found: {0}")]
    NotFound(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Reading progress for one title (Kotatsu `HistoryEntity`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub manga_id: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub chapter_id: i64,
    pub page: i32,
    pub scroll: f32,
    /// `0.0..=1.0`, or negative when unknown.
    pub percent: f32,
    pub chapters_count: i32,
}

/// A favourites category (Kotatsu `FavouriteCategoryEntity`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Category {
    pub id: i64,
    pub title: String,
    pub sort_key: i32,
    /// Kotatsu `ListSortOrder` name, e.g. `NEWEST`.
    pub order: String,
    pub track: bool,
    pub show_in_library: bool,
    pub created_at: i64,
}

/// A bookmarked page (Kotatsu `BookmarkEntity`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub manga_id: i64,
    pub page_id: i64,
    pub chapter_id: i64,
    pub page: i32,
    pub scroll: i32,
    pub image_url: String,
    pub created_at: i64,
    pub percent: f32,
}

pub struct Storage {
    conn: Connection,
}

pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Port of `MangaTag.toEntity().id`.
pub fn tag_id(tag: &MangaTag) -> i64 {
    long_hash_code(&format!("{}_{}", tag.key, tag.source))
}

const VALUES_DIVIDER: char = '\n';

fn join_values<'a>(values: impl IntoIterator<Item = &'a String>) -> String {
    values
        .into_iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(&VALUES_DIVIDER.to_string())
}

/// Kotatsu splits `""` into `{""}`; an empty set is the sensible reading.
fn split_values(s: Option<String>) -> OrderedSet<String> {
    s.map(|s| {
        s.split(VALUES_DIVIDER)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .collect()
    })
    .unwrap_or_default()
}

impl Storage {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        let storage = Self { conn };
        storage.migrate()?;
        Ok(storage)
    }

    fn migrate(&self) -> Result<()> {
        let applied: i64 = self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let applied = usize::try_from(applied).unwrap_or(0);
        for (i, sql) in schema::MIGRATIONS.iter().enumerate().skip(applied) {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute_batch(sql)?;
            tx.execute_batch(&format!("PRAGMA user_version = {}", i + 1))?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<usize> {
        let v: i64 = self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        Ok(usize::try_from(v).unwrap_or(0))
    }

    /// Runs `f` in a transaction.
    pub fn transaction<T>(&mut self, f: impl FnOnce(&Storage) -> Result<T>) -> Result<T> {
        self.conn.execute_batch("BEGIN")?;
        match f(self) {
            Ok(v) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    // ---- manga ----

    /// Inserts or updates a title and replaces its tags (Kotatsu `upsertManga`).
    /// Chapters are stored separately with [`Self::save_chapters`].
    pub fn upsert_manga(&self, m: &Manga) -> Result<()> {
        self.conn.execute(
            "INSERT INTO manga (manga_id, title, alt_title, url, public_url, rating, nsfw, content_rating,
                                cover_url, large_cover_url, state, author, source, description)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(manga_id) DO UPDATE SET
                title = excluded.title, alt_title = excluded.alt_title, url = excluded.url,
                public_url = excluded.public_url, rating = excluded.rating, nsfw = excluded.nsfw,
                content_rating = excluded.content_rating, cover_url = excluded.cover_url,
                large_cover_url = excluded.large_cover_url, state = excluded.state,
                author = excluded.author, source = excluded.source,
                description = COALESCE(excluded.description, manga.description)",
            params![
                m.id,
                m.title,
                join_values(&m.alt_titles),
                m.url,
                m.public_url,
                m.rating,
                m.content_rating == Some(ContentRating::Adult),
                m.content_rating.map(ContentRating::as_str),
                m.cover_url.clone().unwrap_or_default(),
                m.large_cover_url,
                m.state.map(MangaState::as_str),
                join_values(&m.authors),
                m.source,
                m.description,
            ],
        )?;
        self.conn
            .execute("DELETE FROM manga_tags WHERE manga_id = ?1", [m.id])?;
        for tag in &m.tags {
            self.upsert_tag(tag)?;
            self.conn.execute(
                "INSERT OR IGNORE INTO manga_tags (manga_id, tag_id) VALUES (?1, ?2)",
                params![m.id, tag_id(tag)],
            )?;
        }
        Ok(())
    }

    fn upsert_tag(&self, tag: &MangaTag) -> Result<()> {
        self.conn.execute(
            "INSERT INTO tags (tag_id, title, key, source) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(tag_id) DO UPDATE SET title = excluded.title",
            params![tag_id(tag), tag.title, tag.key, tag.source],
        )?;
        Ok(())
    }

    /// Replaces the stored chapter list of a title (keeps list order in `index`).
    pub fn save_chapters(&self, manga_id: i64, chapters: &[MangaChapter]) -> Result<()> {
        self.conn
            .execute("DELETE FROM chapters WHERE manga_id = ?1", [manga_id])?;
        let mut stmt = self.conn.prepare_cached(
            "INSERT OR REPLACE INTO chapters (chapter_id, manga_id, name, number, volume, url, scanlator,
                                              upload_date, branch, source, \"index\")
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )?;
        for (i, c) in chapters.iter().enumerate() {
            stmt.execute(params![
                c.id,
                manga_id,
                c.title.clone().unwrap_or_default(),
                c.number,
                c.volume,
                c.url,
                c.scanlator,
                c.upload_date,
                c.branch,
                c.source,
                i as i64,
            ])?;
        }
        Ok(())
    }

    /// A stored title with its tags and (if saved) chapters.
    pub fn get_manga(&self, id: i64) -> Result<Option<Manga>> {
        let manga = self
            .conn
            .query_row("SELECT * FROM manga WHERE manga_id = ?1", [id], |r| {
                manga_from_row(r)
            })
            .optional()?;
        let Some(mut manga) = manga else { return Ok(None) };
        manga.tags = self.tags_of(id)?;
        let chapters = self.chapters_of(id)?;
        manga.chapters = (!chapters.is_empty()).then_some(chapters);
        Ok(Some(manga))
    }

    fn tags_of(&self, manga_id: i64) -> Result<OrderedSet<MangaTag>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT t.title, t.key, t.source FROM tags t JOIN manga_tags mt ON mt.tag_id = t.tag_id
             WHERE mt.manga_id = ?1 ORDER BY t.title",
        )?;
        let rows = stmt.query_map([manga_id], |r| {
            Ok(MangaTag {
                title: rustatsu_model_title_case(r.get::<_, String>(0)?),
                key: r.get(1)?,
                source: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn chapters_of(&self, manga_id: i64) -> Result<Vec<MangaChapter>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT chapter_id, name, number, volume, url, scanlator, upload_date, branch, source
             FROM chapters WHERE manga_id = ?1 ORDER BY \"index\"",
        )?;
        let rows = stmt.query_map([manga_id], |r| {
            let title: String = r.get(1)?;
            Ok(MangaChapter {
                id: r.get(0)?,
                title: (!title.is_empty()).then_some(title),
                number: r.get(2)?,
                volume: r.get(3)?,
                url: r.get(4)?,
                scanlator: r.get(5)?,
                upload_date: r.get(6)?,
                branch: r.get(7)?,
                source: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---- history ----

    pub fn upsert_history(&self, h: &HistoryEntry) -> Result<()> {
        self.conn.execute(
            "INSERT INTO history (manga_id, created_at, updated_at, chapter_id, page, scroll, percent, deleted_at, chapters)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)
             ON CONFLICT(manga_id) DO UPDATE SET updated_at = excluded.updated_at, chapter_id = excluded.chapter_id,
                page = excluded.page, scroll = excluded.scroll, percent = excluded.percent,
                chapters = excluded.chapters, deleted_at = 0",
            params![h.manga_id, h.created_at, h.updated_at, h.chapter_id, h.page, h.scroll, h.percent, h.chapters_count],
        )?;
        Ok(())
    }

    pub fn history_for(&self, manga_id: i64) -> Result<Option<HistoryEntry>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM history WHERE manga_id = ?1 AND deleted_at = 0",
                [manga_id],
                history_from_row,
            )
            .optional()?)
    }

    /// Most recently read first.
    pub fn history(&self, limit: usize) -> Result<Vec<(HistoryEntry, Manga)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT h.*, m.* FROM history h JOIN manga m ON m.manga_id = h.manga_id
             WHERE h.deleted_at = 0 ORDER BY h.updated_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], |r| Ok((history_from_row(r)?, manga_from_row(r)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (h, mut m) = row?;
            m.tags = self.tags_of(m.id)?;
            out.push((h, m));
        }
        Ok(out)
    }

    /// Soft delete, like Kotatsu (lets sync propagate removals).
    pub fn delete_history(&self, manga_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE history SET deleted_at = ?2 WHERE manga_id = ?1",
            params![manga_id, now_millis()],
        )?;
        Ok(())
    }

    // ---- favourites ----

    pub fn create_category(&self, title: &str) -> Result<Category> {
        let sort_key: i32 = self.conn.query_row(
            "SELECT COALESCE(MAX(sort_key), -1) + 1 FROM favourite_categories WHERE deleted_at = 0",
            [],
            |r| r.get(0),
        )?;
        let created_at = now_millis();
        self.conn.execute(
            "INSERT INTO favourite_categories (created_at, sort_key, title) VALUES (?1, ?2, ?3)",
            params![created_at, sort_key, title],
        )?;
        Ok(Category {
            id: self.conn.last_insert_rowid(),
            title: title.to_owned(),
            sort_key,
            order: "NEWEST".into(),
            track: true,
            show_in_library: true,
            created_at,
        })
    }

    pub fn upsert_category(&self, c: &Category) -> Result<()> {
        self.conn.execute(
            "INSERT INTO favourite_categories (category_id, created_at, sort_key, title, \"order\", track, show_in_lib, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)
             ON CONFLICT(category_id) DO UPDATE SET sort_key = excluded.sort_key, title = excluded.title,
                \"order\" = excluded.\"order\", track = excluded.track, show_in_lib = excluded.show_in_lib, deleted_at = 0",
            params![c.id, c.created_at, c.sort_key, c.title, c.order, c.track, c.show_in_library],
        )?;
        Ok(())
    }

    pub fn categories(&self) -> Result<Vec<Category>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT category_id, title, sort_key, \"order\", track, show_in_lib, created_at
             FROM favourite_categories WHERE deleted_at = 0 ORDER BY sort_key",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Category {
                id: r.get(0)?,
                title: r.get(1)?,
                sort_key: r.get(2)?,
                order: r.get(3)?,
                track: r.get(4)?,
                show_in_library: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn delete_category(&self, id: i64) -> Result<()> {
        let now = now_millis();
        self.conn.execute(
            "UPDATE favourite_categories SET deleted_at = ?2 WHERE category_id = ?1",
            params![id, now],
        )?;
        self.conn.execute(
            "UPDATE favourites SET deleted_at = ?2 WHERE category_id = ?1",
            params![id, now],
        )?;
        Ok(())
    }

    pub fn add_favourite(&self, manga_id: i64, category_id: i64) -> Result<()> {
        self.add_favourite_with(manga_id, category_id, 0, false, now_millis())
    }

    pub fn add_favourite_with(
        &self,
        manga_id: i64,
        category_id: i64,
        sort_key: i32,
        pinned: bool,
        created_at: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO favourites (manga_id, category_id, sort_key, pinned, created_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0)
             ON CONFLICT(manga_id, category_id) DO UPDATE SET deleted_at = 0, sort_key = excluded.sort_key,
                pinned = excluded.pinned",
            params![manga_id, category_id, sort_key, pinned, created_at],
        )?;
        Ok(())
    }

    pub fn remove_favourite(&self, manga_id: i64, category_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE favourites SET deleted_at = ?3 WHERE manga_id = ?1 AND category_id = ?2",
            params![manga_id, category_id, now_millis()],
        )?;
        Ok(())
    }

    /// Titles in a category, newest first.
    pub fn favourites(&self, category_id: i64) -> Result<Vec<Manga>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT m.* FROM favourites f JOIN manga m ON m.manga_id = f.manga_id
             WHERE f.category_id = ?1 AND f.deleted_at = 0 ORDER BY f.pinned DESC, f.created_at DESC",
        )?;
        let rows = stmt.query_map([category_id], manga_from_row)?;
        let mut out = Vec::new();
        for m in rows {
            let mut m = m?;
            m.tags = self.tags_of(m.id)?;
            out.push(m);
        }
        Ok(out)
    }

    pub fn categories_of(&self, manga_id: i64) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT category_id FROM favourites WHERE manga_id = ?1 AND deleted_at = 0")?;
        let rows = stmt.query_map([manga_id], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---- bookmarks ----

    pub fn add_bookmark(&self, b: &Bookmark) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO bookmarks (manga_id, page_id, chapter_id, page, scroll, image, created_at, percent)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![b.manga_id, b.page_id, b.chapter_id, b.page, b.scroll, b.image_url, b.created_at, b.percent],
        )?;
        Ok(())
    }

    pub fn bookmarks(&self, manga_id: i64) -> Result<Vec<Bookmark>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT manga_id, page_id, chapter_id, page, scroll, image, created_at, percent
             FROM bookmarks WHERE manga_id = ?1 ORDER BY created_at",
        )?;
        let rows = stmt.query_map([manga_id], |r| {
            Ok(Bookmark {
                manga_id: r.get(0)?,
                page_id: r.get(1)?,
                chapter_id: r.get(2)?,
                page: r.get(3)?,
                scroll: r.get(4)?,
                image_url: r.get(5)?,
                created_at: r.get(6)?,
                percent: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---- source settings (backs `ConfigStore` in the app) ----

    pub fn source_setting(&self, source: &str, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM source_settings WHERE source = ?1 AND key = ?2",
                params![source, key],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_source_setting(&self, source: &str, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.conn.execute(
                "INSERT OR REPLACE INTO source_settings (source, key, value) VALUES (?1, ?2, ?3)",
                params![source, key, v],
            )?,
            None => self.conn.execute(
                "DELETE FROM source_settings WHERE source = ?1 AND key = ?2",
                params![source, key],
            )?,
        };
        Ok(())
    }

    pub fn upsert_source(&self, name: &str, enabled: bool, sort_key: i32, pinned: bool) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sources (source, enabled, sort_key, pinned) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(source) DO UPDATE SET enabled = excluded.enabled, sort_key = excluded.sort_key,
                pinned = excluded.pinned",
            params![name, enabled, sort_key, pinned],
        )?;
        Ok(())
    }

    pub fn enabled_sources(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT source FROM sources WHERE enabled = 1 ORDER BY pinned DESC, sort_key")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

/// Kotatsu title-cases tag titles when reading them back (`toMangaTag`).
fn rustatsu_model_title_case(s: String) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => s,
    }
}

fn manga_from_row(r: &Row<'_>) -> rusqlite::Result<Manga> {
    let content_rating: Option<String> = r.get("content_rating")?;
    let nsfw: bool = r.get("nsfw")?;
    let state: Option<String> = r.get("state")?;
    let cover: String = r.get("cover_url")?;
    Ok(Manga {
        id: r.get("manga_id")?,
        title: r.get("title")?,
        alt_titles: split_values(r.get("alt_title")?),
        url: r.get("url")?,
        public_url: r.get("public_url")?,
        rating: r.get("rating")?,
        content_rating: content_rating
            .and_then(|c| c.parse().ok())
            .or(nsfw.then_some(ContentRating::Adult)),
        cover_url: (!cover.is_empty()).then_some(cover),
        tags: OrderedSet::new(),
        state: state.and_then(|s| s.parse().ok()),
        authors: split_values(r.get("author")?),
        large_cover_url: r.get("large_cover_url")?,
        description: r.get("description")?,
        chapters: None,
        source: r.get("source")?,
    })
}

fn history_from_row(r: &Row<'_>) -> rusqlite::Result<HistoryEntry> {
    Ok(HistoryEntry {
        manga_id: r.get("manga_id")?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        chapter_id: r.get("chapter_id")?,
        page: r.get("page")?,
        scroll: r.get("scroll")?,
        percent: r.get("percent")?,
        chapters_count: r.get("chapters")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustatsu_model::RATING_UNKNOWN;

    pub(crate) fn sample_manga(id: i64) -> Manga {
        Manga {
            id,
            title: format!("Manga {id}"),
            alt_titles: ["Alt A".to_owned(), "Alt B".to_owned()].into_iter().collect(),
            url: format!("/manga/{id}"),
            public_url: format!("https://example.org/manga/{id}"),
            rating: RATING_UNKNOWN,
            content_rating: Some(ContentRating::Safe),
            cover_url: Some("https://example.org/c.jpg".into()),
            tags: [MangaTag {
                title: "Action".into(),
                key: "action".into(),
                source: "TEST".into(),
            }]
            .into_iter()
            .collect(),
            state: Some(MangaState::Ongoing),
            authors: ["Oda".to_owned()].into_iter().collect(),
            large_cover_url: None,
            description: Some("desc".into()),
            chapters: None,
            source: "TEST".into(),
        }
    }

    fn chapter(id: i64) -> MangaChapter {
        MangaChapter {
            id,
            title: Some(format!("Chapter {id}")),
            number: id as f32,
            volume: 0,
            url: format!("/c/{id}"),
            scanlator: None,
            upload_date: 0,
            branch: None,
            source: "TEST".into(),
        }
    }

    #[test]
    fn manga_round_trip() {
        let s = Storage::open_in_memory().unwrap();
        assert_eq!(s.schema_version().unwrap(), schema::MIGRATIONS.len());
        let m = sample_manga(1);
        s.upsert_manga(&m).unwrap();
        s.save_chapters(1, &[chapter(10), chapter(11)]).unwrap();
        let back = s.get_manga(1).unwrap().unwrap();
        assert_eq!(back.alt_titles, m.alt_titles);
        assert_eq!(back.tags, m.tags);
        assert_eq!(back.state, m.state);
        assert_eq!(back.content_rating, m.content_rating);
        assert_eq!(back.chapters.as_ref().unwrap().len(), 2);
        assert_eq!(back.chapters.unwrap()[1].id, 11);
        assert!(s.get_manga(2).unwrap().is_none());
    }

    #[test]
    fn tag_ids_match_kotatsu() {
        let tag = MangaTag {
            title: "Action".into(),
            key: "action".into(),
            source: "MANGADEX".into(),
        };
        assert_eq!(tag_id(&tag), long_hash_code("action_MANGADEX"));
    }

    #[test]
    fn history_and_favourites() {
        let s = Storage::open_in_memory().unwrap();
        s.upsert_manga(&sample_manga(1)).unwrap();
        s.upsert_manga(&sample_manga(2)).unwrap();
        let entry = |id, updated_at| HistoryEntry {
            manga_id: id,
            created_at: 1,
            updated_at,
            chapter_id: 10,
            page: 3,
            scroll: 0.0,
            percent: 0.5,
            chapters_count: 2,
        };
        s.upsert_history(&entry(1, 100)).unwrap();
        s.upsert_history(&entry(2, 200)).unwrap();
        let h = s.history(10).unwrap();
        assert_eq!(h.iter().map(|(e, _)| e.manga_id).collect::<Vec<_>>(), [2, 1]);
        s.delete_history(2).unwrap();
        assert_eq!(s.history(10).unwrap().len(), 1);
        assert!(s.history_for(2).unwrap().is_none());

        let cat = s.create_category("Reading").unwrap();
        s.add_favourite(1, cat.id).unwrap();
        assert_eq!(s.favourites(cat.id).unwrap()[0].id, 1);
        assert_eq!(s.categories_of(1).unwrap(), [cat.id]);
        s.remove_favourite(1, cat.id).unwrap();
        assert!(s.favourites(cat.id).unwrap().is_empty());
        assert_eq!(s.categories().unwrap().len(), 1);
    }

    #[test]
    fn source_settings() {
        let s = Storage::open_in_memory().unwrap();
        s.set_source_setting("MANGADEX", "domain", Some("mangadex.org"))
            .unwrap();
        assert_eq!(
            s.source_setting("MANGADEX", "domain").unwrap().as_deref(),
            Some("mangadex.org")
        );
        s.set_source_setting("MANGADEX", "domain", None).unwrap();
        assert!(s.source_setting("MANGADEX", "domain").unwrap().is_none());
    }
}
