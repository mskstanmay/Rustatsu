//! Library contents in the format of the Kotatsu sync server. Port of `sync/data/model/*.kt`
//! and of the database half of `SyncHelper`.

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::backup::{MangaBackup, manga_backup};
use crate::{Error, Result, Storage, history_from_row, now_millis, tag_id};

/// Removed entries are kept this long, so other devices learn of the removal.
const GC_PERIOD: i64 = 4 * 24 * 3600 * 1000;

/// Port of `SyncDto`: history, or favourites with their categories.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncData {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub categories: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub favourites: Option<Vec<Value>>,
    pub timestamp: i64,
}

#[derive(Deserialize)]
struct HistorySync {
    manga_id: i64,
    created_at: i64,
    updated_at: i64,
    chapter_id: i64,
    page: i32,
    scroll: f32,
    percent: f32,
    deleted_at: i64,
    chapters: i32,
    manga: MangaBackup,
}

#[derive(Deserialize)]
struct CategorySync {
    category_id: i64,
    created_at: i64,
    sort_key: i32,
    title: String,
    order: String,
    track: bool,
    show_in_lib: bool,
    deleted_at: i64,
}

#[derive(Deserialize)]
struct FavouriteSync {
    manga_id: i64,
    category_id: i64,
    sort_key: i32,
    pinned: bool,
    created_at: i64,
    deleted_at: i64,
    manga: MangaBackup,
}

fn read<T: serde::de::DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|e| Error::Backup(format!("unexpected answer: {e}")))
}

impl Storage {
    fn sync_manga(&self, id: i64) -> Result<Value> {
        let manga = self
            .get_manga(id)?
            .ok_or_else(|| Error::NotFound(format!("title {id}")))?;
        let mut value = manga_backup(&manga);
        if let Value::Object(map) = &mut value {
            map.remove("id");
            map.remove("nsfw");
            map.insert("manga_id".into(), id.into());
            let tags = manga
                .tags
                .iter()
                .map(|t| json!({ "tag_id": tag_id(t), "title": t.title, "key": t.key, "source": t.source }));
            map.insert("tags".into(), tags.collect());
        }
        Ok(value)
    }

    /// The whole history, removed entries included.
    pub fn sync_history(&self) -> Result<SyncData> {
        let mut stmt = self.conn.prepare("SELECT * FROM history")?;
        let rows = stmt.query_map([], |r| Ok((history_from_row(r)?, r.get::<_, i64>("deleted_at")?)))?;
        let mut history = Vec::new();
        for row in rows {
            let (h, deleted_at) = row?;
            history.push(json!({
                "manga_id": h.manga_id, "created_at": h.created_at, "updated_at": h.updated_at,
                "chapter_id": h.chapter_id, "page": h.page, "scroll": h.scroll, "percent": h.percent,
                "deleted_at": deleted_at, "chapters": h.chapters_count, "manga": self.sync_manga(h.manga_id)?,
            }));
        }
        Ok(SyncData {
            history: Some(history),
            timestamp: now_millis(),
            ..SyncData::default()
        })
    }

    /// Categories and their titles, removed ones included.
    pub fn sync_favourites(&self) -> Result<SyncData> {
        let mut stmt = self.conn.prepare("SELECT * FROM favourite_categories")?;
        let categories = stmt
            .query_map([], |r| {
                Ok(json!({
                    "category_id": r.get::<_, i64>("category_id")?, "created_at": r.get::<_, i64>("created_at")?,
                    "sort_key": r.get::<_, i32>("sort_key")?, "title": r.get::<_, String>("title")?,
                    "order": r.get::<_, String>("order")?, "track": r.get::<_, bool>("track")?,
                    "show_in_lib": r.get::<_, bool>("show_in_lib")?, "deleted_at": r.get::<_, i64>("deleted_at")?,
                }))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut stmt = self.conn.prepare("SELECT * FROM favourites")?;
        let rows = stmt.query_map([], |r| {
            let id: i64 = r.get("manga_id")?;
            Ok((
                id,
                json!({
                    "manga_id": id, "category_id": r.get::<_, i64>("category_id")?,
                    "sort_key": r.get::<_, i32>("sort_key")?, "pinned": r.get::<_, bool>("pinned")?,
                    "created_at": r.get::<_, i64>("created_at")?, "deleted_at": r.get::<_, i64>("deleted_at")?,
                }),
            ))
        })?;
        let mut favourites = Vec::new();
        for row in rows {
            let (id, mut value) = row?;
            value["manga"] = self.sync_manga(id)?;
            favourites.push(value);
        }
        Ok(SyncData {
            categories: Some(categories),
            favourites: Some(favourites),
            timestamp: now_millis(),
            ..SyncData::default()
        })
    }

    /// Stores what the server sent back. It has already merged both sides, so its entries
    /// replace the stored ones. Returns how many it sent.
    ///
    /// Everything happens in one transaction: a broken answer changes nothing. `sent_at` is
    /// the timestamp of the data that was sent; what the user read since then is kept
    /// (deviation: upstream overwrites it).
    pub fn apply_sync(&mut self, data: SyncData, sent_at: i64) -> Result<usize> {
        self.transaction(|db| {
            let mut count = 0;
            for value in data.history.into_iter().flatten() {
                let h: HistorySync = read(value)?;
                db.sync_title(h.manga_id, h.manga)?;
                db.conn.execute(
                    "INSERT INTO history (manga_id, created_at, updated_at, chapter_id, page, scroll, percent, deleted_at, chapters)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                     ON CONFLICT(manga_id) DO UPDATE SET created_at = excluded.created_at, updated_at = excluded.updated_at,
                        chapter_id = excluded.chapter_id, page = excluded.page, scroll = excluded.scroll,
                        percent = excluded.percent, deleted_at = excluded.deleted_at, chapters = excluded.chapters
                     WHERE history.updated_at <= ?10 AND history.deleted_at <= ?10",
                    params![h.manga_id, h.created_at, h.updated_at, h.chapter_id, h.page, h.scroll, h.percent, h.deleted_at, h.chapters, sent_at],
                )?;
                count += 1;
            }
            for value in data.categories.into_iter().flatten() {
                let c: CategorySync = read(value)?;
                db.conn.execute(
                    "INSERT INTO favourite_categories (category_id, created_at, sort_key, title, \"order\", track, show_in_lib, deleted_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT(category_id) DO UPDATE SET created_at = excluded.created_at, sort_key = excluded.sort_key,
                        title = excluded.title, \"order\" = excluded.\"order\", track = excluded.track,
                        show_in_lib = excluded.show_in_lib, deleted_at = excluded.deleted_at
                     WHERE favourite_categories.deleted_at <= ?9",
                    params![c.category_id, c.created_at, c.sort_key, c.title, c.order, c.track, c.show_in_lib, c.deleted_at, sent_at],
                )?;
                count += 1;
            }
            for value in data.favourites.into_iter().flatten() {
                let f: FavouriteSync = read(value)?;
                db.sync_title(f.manga_id, f.manga)?;
                db.conn.execute(
                    "INSERT INTO favourites (manga_id, category_id, sort_key, pinned, created_at, deleted_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(manga_id, category_id) DO UPDATE SET sort_key = excluded.sort_key, pinned = excluded.pinned,
                        created_at = excluded.created_at, deleted_at = excluded.deleted_at
                     WHERE favourites.deleted_at <= ?7",
                    params![f.manga_id, f.category_id, f.sort_key, f.pinned, f.created_at, f.deleted_at, sent_at],
                )?;
                count += 1;
            }
            Ok(count)
        })
    }

    fn sync_title(&self, id: i64, manga: MangaBackup) -> Result<()> {
        let manga = manga.into_manga();
        if manga.id != id {
            return Err(Error::Backup("an entry names two titles".into()));
        }
        self.upsert_manga(&manga)
    }

    /// Port of `gcHistory` and `gcFavourites`; call after a successful sync.
    pub fn sync_cleanup(&self) -> Result<()> {
        for table in ["history", "favourites", "favourite_categories"] {
            self.conn.execute(
                &format!("DELETE FROM {table} WHERE deleted_at != 0 AND deleted_at < ?1"),
                [now_millis() - GC_PERIOD],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HistoryEntry;
    use crate::testing::manga;

    fn entry(manga_id: i64, updated_at: i64, page: i32) -> HistoryEntry {
        HistoryEntry {
            manga_id,
            created_at: 1,
            updated_at,
            chapter_id: i64::MAX - 3,
            page,
            scroll: 0.0,
            percent: 0.5,
            chapters_count: 2,
        }
    }

    #[test]
    fn a_second_device_gets_the_same_library() {
        let first = Storage::open_in_memory().unwrap();
        let category = first.create_category("Read later").unwrap().id;
        for id in [1, 2] {
            first.upsert_manga(&manga(id)).unwrap();
            first.upsert_history(&entry(id, 100, 7)).unwrap();
            first.add_favourite(id, category).unwrap();
        }
        first.delete_history(2).unwrap();
        first.remove_favourite(2, category).unwrap();

        let mut second = Storage::open_in_memory().unwrap();
        for data in [first.sync_favourites().unwrap(), first.sync_history().unwrap()] {
            // Through text, like over the network.
            let text = serde_json::to_string(&data).unwrap();
            second
                .apply_sync(serde_json::from_str(&text).unwrap(), now_millis())
                .unwrap();
        }
        assert_eq!(second.history(9).unwrap(), first.history(9).unwrap());
        assert_eq!(second.history(9).unwrap()[0].0.chapter_id, i64::MAX - 3);
        assert_eq!(second.categories().unwrap(), first.categories().unwrap());
        assert_eq!(second.favourites(category).unwrap().len(), 1);
        // The removal is known on both sides until the cleanup period is over.
        assert_eq!(second.sync_history().unwrap().history.unwrap().len(), 2);
        second.sync_cleanup().unwrap();
        assert_eq!(second.sync_history().unwrap().history.unwrap().len(), 2);
        second
            .conn
            .execute("UPDATE history SET deleted_at = 5 WHERE deleted_at != 0", [])
            .unwrap();
        second.sync_cleanup().unwrap();
        assert_eq!(second.sync_history().unwrap().history.unwrap().len(), 1);
    }

    #[test]
    fn newer_reading_and_broken_answers_are_safe() {
        let mut db = Storage::open_in_memory().unwrap();
        db.upsert_manga(&manga(1)).unwrap();
        db.upsert_history(&entry(1, 100, 1)).unwrap();
        let answer = db.sync_history().unwrap();
        // Read on while the request was under way.
        db.upsert_history(&entry(1, 300, 9)).unwrap();
        db.apply_sync(answer, 200).unwrap();
        assert_eq!(db.history_for(1).unwrap().unwrap().page, 9);

        let mut broken = db.sync_history().unwrap();
        let history = broken.history.as_mut().unwrap();
        history[0]["page"] = 50.into();
        history.push(json!({"manga_id": 5}));
        assert!(db.apply_sync(broken, 999).is_err());
        assert_eq!(db.history_for(1).unwrap().unwrap().page, 9);
    }
}
