//! Kotatsu backup import (`*.bk.zip`).
//!
//! A backup is a zip whose entries are JSON arrays named after Kotatsu's
//! `BackupSection`s: `index`, `history`, `categories`, `favourites`, `bookmarks`,
//! `sources`, `settings`, ... Manga referenced by history/favourites/bookmarks are
//! embedded in each record (`MangaBackup`) and upserted first, as Kotatsu does.
//! Settings, scrobbling, statistics and saved filters are not imported yet.

use std::io::{Read, Seek};

use rustatsu_model::{ContentRating, Manga, MangaState, MangaTag, OrderedSet};
use serde::Deserialize;

use crate::{Bookmark, Category, Error, HistoryEntry, Result, Storage};

#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub categories: usize,
    pub favourites: usize,
    pub history: usize,
    pub bookmarks: usize,
    pub sources: usize,
    /// Sections present in the backup that this version does not import.
    pub skipped_sections: Vec<String>,
    /// Records that failed to import, with the reason.
    pub errors: Vec<String>,
}

// ---- Kotatsu backup JSON models (`backups/data/model/*.kt`) ----

#[derive(Deserialize)]
struct MangaBackup {
    id: i64,
    title: String,
    #[serde(default)]
    alt_title: Option<String>,
    url: String,
    public_url: String,
    #[serde(default = "rating_unknown")]
    rating: f32,
    #[serde(default)]
    nsfw: bool,
    #[serde(default)]
    content_rating: Option<String>,
    cover_url: String,
    #[serde(default)]
    large_cover_url: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    author: Option<String>,
    source: String,
    #[serde(default)]
    tags: Vec<TagBackup>,
}

fn rating_unknown() -> f32 {
    rustatsu_model::RATING_UNKNOWN
}

#[derive(Deserialize)]
struct TagBackup {
    title: String,
    key: String,
    source: String,
}

#[derive(Deserialize)]
struct CategoryBackup {
    category_id: i64,
    created_at: i64,
    sort_key: i32,
    title: String,
    #[serde(default = "default_order")]
    order: String,
    #[serde(default = "yes")]
    track: bool,
    #[serde(default = "yes")]
    show_in_lib: bool,
}

fn default_order() -> String {
    "NEWEST".into()
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
struct FavouriteBackup {
    manga_id: i64,
    category_id: i64,
    #[serde(default)]
    sort_key: i32,
    #[serde(default)]
    pinned: bool,
    created_at: i64,
    manga: MangaBackup,
}

#[derive(Deserialize)]
struct HistoryBackup {
    manga_id: i64,
    created_at: i64,
    updated_at: i64,
    chapter_id: i64,
    page: i32,
    scroll: f32,
    #[serde(default = "progress_none")]
    percent: f32,
    #[serde(default)]
    chapters: i32,
    manga: MangaBackup,
}

fn progress_none() -> f32 {
    -1.0
}

#[derive(Deserialize)]
struct BookmarkBackup {
    manga: MangaBackup,
    bookmarks: Vec<BookmarkItem>,
}

#[derive(Deserialize)]
struct BookmarkItem {
    manga_id: i64,
    page_id: i64,
    chapter_id: i64,
    page: i32,
    scroll: i32,
    image_url: String,
    created_at: i64,
    percent: f32,
}

#[derive(Deserialize)]
struct SourceBackup {
    source: String,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    sort_key: i32,
    #[serde(default)]
    pinned: bool,
}

impl MangaBackup {
    /// Port of `MangaBackup.toEntity()` + `MangaEntity.toManga()`.
    fn into_manga(self) -> Manga {
        let split = |s: Option<String>| -> OrderedSet<String> {
            s.map(|s| {
                s.split('\n')
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
        };
        let source = self.source;
        Manga {
            id: self.id,
            title: self.title,
            alt_titles: split(self.alt_title),
            url: self.url,
            public_url: self.public_url,
            rating: self.rating,
            content_rating: self
                .content_rating
                .and_then(|c| c.parse::<ContentRating>().ok())
                .or(self.nsfw.then_some(ContentRating::Adult)),
            cover_url: (!self.cover_url.is_empty()).then_some(self.cover_url),
            tags: self
                .tags
                .into_iter()
                .map(|t| MangaTag {
                    title: t.title,
                    key: t.key,
                    source: t.source,
                })
                .collect(),
            state: self.state.and_then(|s| s.parse::<MangaState>().ok()),
            authors: split(self.author),
            large_cover_url: self.large_cover_url,
            description: None,
            chapters: None,
            source,
        }
    }
}

/// Imports a Kotatsu backup into `storage` in a single transaction per section.
/// Individual bad records are reported in [`ImportReport::errors`] and skipped.
pub fn import_kotatsu_backup<R: Read + Seek>(storage: &mut Storage, reader: R) -> Result<ImportReport> {
    let mut zip = zip::ZipArchive::new(reader).map_err(|e| Error::Backup(format!("not a zip file: {e}")))?;
    let mut report = ImportReport::default();
    // Categories must exist before favourites reference them.
    let order = ["categories", "favourites", "history", "bookmarks", "sources"];
    // (entry index, lower-cased name): names match case-insensitively, like BackupSection.of().
    let mut entries: Vec<(usize, String)> = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let file = zip
            .by_index(i)
            .map_err(|e| Error::Backup(format!("entry {i}: {e}")))?;
        let name = file
            .name()
            .map_err(|e| Error::Backup(format!("entry {i}: {e}")))?;
        entries.push((i, name.to_lowercase()));
    }
    entries.sort_by_key(|(_, n)| order.iter().position(|o| o == n).unwrap_or(usize::MAX));
    for (index, name) in entries {
        let mut text = String::new();
        zip.by_index(index)
            .map_err(|e| Error::Backup(format!("{name}: {e}")))?
            .read_to_string(&mut text)
            .map_err(|e| Error::Backup(format!("{name}: {e}")))?;
        match name.as_str() {
            "index" => {}
            "categories" => {
                report.categories =
                    import_section(storage, &text, &mut report.errors, |s, c: CategoryBackup| {
                        s.upsert_category(&Category {
                            id: c.category_id,
                            title: c.title,
                            sort_key: c.sort_key,
                            order: c.order,
                            track: c.track,
                            show_in_library: c.show_in_lib,
                            created_at: c.created_at,
                        })
                    })?
            }
            "favourites" => {
                report.favourites =
                    import_section(storage, &text, &mut report.errors, |s, f: FavouriteBackup| {
                        s.upsert_manga(&f.manga.into_manga())?;
                        s.add_favourite_with(f.manga_id, f.category_id, f.sort_key, f.pinned, f.created_at)
                    })?
            }
            "history" => {
                report.history = import_section(storage, &text, &mut report.errors, |s, h: HistoryBackup| {
                    s.upsert_manga(&h.manga.into_manga())?;
                    s.upsert_history(&HistoryEntry {
                        manga_id: h.manga_id,
                        created_at: h.created_at,
                        updated_at: h.updated_at,
                        chapter_id: h.chapter_id,
                        page: h.page,
                        scroll: h.scroll,
                        percent: h.percent,
                        chapters_count: h.chapters,
                    })
                })?
            }
            "bookmarks" => {
                report.bookmarks =
                    import_section(storage, &text, &mut report.errors, |s, b: BookmarkBackup| {
                        s.upsert_manga(&b.manga.into_manga())?;
                        for item in b.bookmarks {
                            s.add_bookmark(&Bookmark {
                                manga_id: item.manga_id,
                                page_id: item.page_id,
                                chapter_id: item.chapter_id,
                                page: item.page,
                                scroll: item.scroll,
                                image_url: item.image_url,
                                created_at: item.created_at,
                                percent: item.percent,
                            })?;
                        }
                        Ok(())
                    })?
            }
            "sources" => {
                report.sources =
                    import_section(storage, &text, &mut report.errors, |s, src: SourceBackup| {
                        s.upsert_source(&src.source, src.enabled, src.sort_key, src.pinned)
                    })?
            }
            other => report.skipped_sections.push(other.to_owned()),
        }
    }
    Ok(report)
}

/// Parses a JSON array section and imports each record in one transaction.
fn import_section<T: serde::de::DeserializeOwned>(
    storage: &mut Storage,
    text: &str,
    errors: &mut Vec<String>,
    mut apply: impl FnMut(&Storage, T) -> Result<()>,
) -> Result<usize> {
    let items: Vec<serde_json::Value> =
        serde_json::from_str(text).map_err(|e| Error::Backup(format!("section is not a JSON array: {e}")))?;
    storage.transaction(|s| {
        let mut count = 0;
        for (i, item) in items.into_iter().enumerate() {
            match serde_json::from_value::<T>(item) {
                Ok(record) => match apply(s, record) {
                    Ok(()) => count += 1,
                    Err(e) => errors.push(format!("record {i}: {e}")),
                },
                Err(e) => errors.push(format!("record {i}: {e}")),
            }
        }
        Ok(count)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn backup(entries: &[(&str, &str)]) -> Cursor<Vec<u8>> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            for (name, body) in entries {
                zip.start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                zip.write_all(body.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        buf.set_position(0);
        buf
    }

    const MANGA: &str = r#"{"id": 42, "title": "One Piece", "alt_title": "ワンピース\nOP", "url": "/manga/2",
        "public_url": "https://mangapill.com/manga/2", "rating": -1.0, "nsfw": false, "cover_url": "https://c/x.jpg",
        "state": "ONGOING", "author": "Oda", "source": "MANGAPILL",
        "tags": [{"id": 1, "title": "Action", "key": "Action", "source": "MANGAPILL", "pinned": false}]}"#;

    #[test]
    fn imports_kotatsu_sections() {
        let mut storage = Storage::open_in_memory().unwrap();
        let categories = r#"[{"category_id": 7, "created_at": 1, "sort_key": 0, "title": "Reading", "order": "NEWEST", "track": true, "show_in_lib": true}]"#;
        let favourites = format!(
            r#"[{{"manga_id": 42, "category_id": 7, "sort_key": 0, "pinned": false, "created_at": 5, "manga": {MANGA}}}]"#
        );
        let history = format!(
            r#"[{{"manga_id": 42, "created_at": 1, "updated_at": 9, "chapter_id": 100, "page": 3, "scroll": 0.0, "percent": 0.25, "chapters": 1100, "manga": {MANGA}}},
                {{"manga_id": 43, "broken": true}}]"#
        );
        let bookmarks = format!(
            r#"[{{"manga": {MANGA}, "tags": [], "bookmarks": [{{"manga_id": 42, "page_id": 5, "chapter_id": 100, "page": 2, "scroll": 0, "image_url": "https://i/1.jpg", "created_at": 3, "percent": 0.1}}]}}]"#
        );
        let zip = backup(&[
            (
                "index",
                r#"[{"app_id": "org.koitharu.kotatsu", "app_version": 1033, "created_at": 0}]"#,
            ),
            ("favourites", &favourites), // before categories on purpose: import reorders
            ("categories", categories),
            ("history", &history),
            ("bookmarks", &bookmarks),
            ("settings", "{}"),
        ]);
        let report = import_kotatsu_backup(&mut storage, zip).unwrap();
        assert_eq!(
            (
                report.categories,
                report.favourites,
                report.history,
                report.bookmarks
            ),
            (1, 1, 1, 1)
        );
        assert_eq!(
            report.errors.len(),
            1,
            "the malformed history record is reported: {:?}",
            report.errors
        );
        assert_eq!(report.skipped_sections, ["settings"]);

        let m = storage.get_manga(42).unwrap().unwrap();
        assert_eq!(m.alt_titles.len(), 2);
        assert_eq!(m.state, Some(MangaState::Ongoing));
        assert_eq!(m.tags.first().unwrap().key, "Action");
        assert_eq!(storage.favourites(7).unwrap().len(), 1);
        assert_eq!(storage.history_for(42).unwrap().unwrap().page, 3);
        assert_eq!(storage.bookmarks(42).unwrap()[0].page_id, 5);
    }

    #[test]
    fn rejects_non_zip() {
        let mut storage = Storage::open_in_memory().unwrap();
        assert!(import_kotatsu_backup(&mut storage, Cursor::new(b"nope".to_vec())).is_err());
    }
}
