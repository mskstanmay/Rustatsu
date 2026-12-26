//! Kotatsu backup import (`*.bk.zip`).
//!
//! A backup is a zip whose entries are JSON arrays named after Kotatsu's
//! `BackupSection`s: `index`, `history`, `categories`, `favourites`, `bookmarks`,
//! `sources`, `settings`, ... Manga referenced by history/favourites/bookmarks are
//! embedded in each record (`MangaBackup`) and upserted first, as Kotatsu does.

use std::io::{Cursor, Read, Seek, Write};

use rustatsu_model::{ContentRating, Manga, MangaState, MangaTag, OrderedSet};
use serde::{Deserialize, Serialize};

use crate::{
    Bookmark, Category, Error, HistoryEntry, MangaPrefs, ReadingSession, Result, SavedFilter, Scrobbling,
    Storage, tag_id,
};

/// Exports Rustatsu data using Kotatsu's `.bk.zip` entry names and JSON shapes.
pub fn export_kotatsu_backup(storage: &Storage) -> Result<Vec<u8>> {
    let mut entries: Vec<(&str, Vec<serde_json::Value>)> = Vec::new();
    let categories = storage
        .categories()?
        .into_iter()
        .map(|c| {
            serde_json::json!({
                "category_id": c.id, "created_at": c.created_at, "sort_key": c.sort_key,
                "title": c.title, "order": c.order, "track": c.track, "show_in_lib": c.show_in_library
            })
        })
        .collect();
    entries.push(("categories", categories));

    let mut favourites = Vec::new();
    {
        let mut stmt = storage.conn.prepare(
            "SELECT manga_id, category_id, sort_key, pinned, created_at FROM favourites WHERE deleted_at = 0",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i32>(2)?,
                r.get::<_, bool>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        for row in rows {
            let (manga_id, category_id, sort_key, pinned, created_at) = row?;
            if let Some(manga) = storage.get_manga(manga_id)? {
                favourites.push(serde_json::json!({ "manga_id": manga_id, "category_id": category_id,
                    "sort_key": sort_key, "pinned": pinned, "created_at": created_at, "manga": manga_backup(&manga) }));
            }
        }
    }
    entries.push(("favourites", favourites));

    let history = storage
        .history(usize::MAX)?
        .into_iter()
        .map(|(h, manga)| {
            serde_json::json!({
                "manga_id": h.manga_id, "created_at": h.created_at, "updated_at": h.updated_at,
                "chapter_id": h.chapter_id, "page": h.page, "scroll": h.scroll, "percent": h.percent,
                "chapters": h.chapters_count, "manga": manga_backup(&manga)
            })
        })
        .collect();
    entries.push(("history", history));

    let mut bookmarks_by_manga: std::collections::BTreeMap<i64, Vec<serde_json::Value>> =
        std::collections::BTreeMap::new();
    {
        let mut stmt = storage.conn.prepare("SELECT manga_id, page_id, chapter_id, page, scroll, image, created_at, percent FROM bookmarks ORDER BY created_at")?;
        let rows = stmt.query_map([], |r| {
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
        for row in rows {
            let b = row?;
            bookmarks_by_manga
                .entry(b.manga_id)
                .or_default()
                .push(serde_json::json!({
                    "manga_id": b.manga_id, "page_id": b.page_id, "chapter_id": b.chapter_id,
                    "page": b.page, "scroll": b.scroll, "image_url": b.image_url,
                    "created_at": b.created_at, "percent": b.percent
                }));
        }
    }
    let mut bookmarks = Vec::new();
    for (id, items) in bookmarks_by_manga {
        if let Some(manga) = storage.get_manga(id)? {
            // Kotatsu's BookmarkBackup has a required, separate `tags` field.
            bookmarks.push(serde_json::json!({
                "manga": manga_backup(&manga),
                "tags": manga.tags.iter().map(tag_backup).collect::<Vec<_>>(),
                "bookmarks": items
            }));
        }
    }
    entries.push(("bookmarks", bookmarks));

    let sources = {
        let mut stmt = storage.conn.prepare("SELECT source, sort_key, used_at, added_in, pinned, enabled FROM sources WHERE enabled = 1 ORDER BY sort_key")?;
        let rows = stmt.query_map([], |r| Ok(serde_json::json!({ "source": r.get::<_, String>(0)?, "sort_key": r.get::<_, i32>(1)?, "used_at": r.get::<_, i64>(2)?, "added_in": r.get::<_, i32>(3)?, "pinned": r.get::<_, bool>(4)?, "enabled": r.get::<_, bool>(5)? })))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    entries.push(("sources", sources));
    let json = |v| serde_json::to_value(v).map_err(|e| Error::Backup(e.to_string()));
    entries.push((
        "scrobbling",
        storage
            .scrobblings(None)?
            .iter()
            .map(json)
            .collect::<Result<_>>()?,
    ));
    let json = |v| serde_json::to_value(v).map_err(|e| Error::Backup(e.to_string()));
    entries.push((
        "statistics",
        storage
            .sessions(None, 0)?
            .iter()
            .map(json)
            .collect::<Result<_>>()?,
    ));

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let opts =
            zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("index", opts)
            .map_err(|e| Error::Backup(e.to_string()))?;
        zip.write_all(
            &serde_json::to_vec(&serde_json::json!([{
                "app_id": "org.rustatsu.app", "app_version": 1, "created_at": crate::now_millis()
            }]))
            .map_err(|e| Error::Backup(e.to_string()))?,
        )
        .map_err(|e| Error::Backup(e.to_string()))?;
        for (name, values) in entries {
            zip.start_file(name, opts)
                .map_err(|e| Error::Backup(e.to_string()))?;
            zip.write_all(&serde_json::to_vec(&values).map_err(|e| Error::Backup(e.to_string()))?)
                .map_err(|e| Error::Backup(e.to_string()))?;
        }
        for section in ["settings", "reader_grid"] {
            let mut values = stored_settings(storage, section)?;
            if section == "settings" {
                // Kotatsu's BackupRepository deliberately excludes credentials and incognito state.
                for key in ["app_password", "proxy_password", "proxy_login", "incognito_mode"] {
                    values.remove(key);
                }
            }
            zip.start_file(section, opts)
                .map_err(|e| Error::Backup(e.to_string()))?;
            zip.write_all(
                &serde_json::to_vec(&vec![serde_json::Value::Object(values)])
                    .map_err(|e| Error::Backup(e.to_string()))?,
            )
            .map_err(|e| Error::Backup(e.to_string()))?;
        }
        let source_settings = {
            let mut stmt = storage
                .conn
                .prepare(
                    // The browser session of this computer means nothing on another one.
                    "SELECT source, key, value FROM source_settings WHERE key NOT IN ('session_user_agent', 'session_storage') ORDER BY source, key",
                )?;
            let rows = stmt.query_map([], |r| {
                Ok(serde_json::json!({ "source": r.get::<_, String>(0)?, "key": r.get::<_, String>(1)?, "value": r.get::<_, String>(2)? }))
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        zip.start_file("rustatsu_source_settings", opts)
            .map_err(|e| Error::Backup(e.to_string()))?;
        zip.write_all(&serde_json::to_vec(&source_settings).map_err(|e| Error::Backup(e.to_string()))?)
            .map_err(|e| Error::Backup(e.to_string()))?;
        let json = |v| serde_json::to_vec(v).map_err(|e| Error::Backup(e.to_string()));
        zip.start_file("saved_filters", opts)
            .map_err(|e| Error::Backup(e.to_string()))?;
        zip.write_all(&json(&storage.saved_filters(None)?)?)
            .map_err(|e| Error::Backup(e.to_string()))?;
        // Kotatsu leaves these out of its backups and ignores the section.
        let prefs: Vec<_> = storage
            .all_manga_prefs()?
            .into_iter()
            .map(|(manga_id, prefs)| MangaPrefsBackup { manga_id, prefs })
            .collect();
        zip.start_file("rustatsu_title_settings", opts)
            .map_err(|e| Error::Backup(e.to_string()))?;
        zip.write_all(&serde_json::to_vec(&prefs).map_err(|e| Error::Backup(e.to_string()))?)
            .map_err(|e| Error::Backup(e.to_string()))?;
        // `settings` holds the settings of the Android app, which mean nothing here.
        let mut app_settings = Vec::new();
        for key in APP_SETTINGS {
            if let Some(value) = storage.app_setting(key)? {
                app_settings.push(AppSettingBackup {
                    key: (*key).to_owned(),
                    value,
                });
            }
        }
        zip.start_file("rustatsu_app_settings", opts)
            .map_err(|e| Error::Backup(e.to_string()))?;
        zip.write_all(&serde_json::to_vec(&app_settings).map_err(|e| Error::Backup(e.to_string()))?)
            .map_err(|e| Error::Backup(e.to_string()))?;
        zip.finish().map_err(|e| Error::Backup(e.to_string()))?;
    }
    Ok(cursor.into_inner())
}

fn stored_settings(storage: &Storage, section: &str) -> Result<serde_json::Map<String, serde_json::Value>> {
    let mut stmt = storage
        .conn
        .prepare("SELECT key, value FROM backup_settings WHERE section = ?1")?;
    let rows = stmt.query_map([section], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut settings = serde_json::Map::new();
    for row in rows {
        let (key, value) = row?;
        let value = serde_json::from_str(&value).unwrap_or(serde_json::Value::String(value));
        settings.insert(key, value);
    }
    Ok(settings)
}

pub(crate) fn manga_backup(m: &Manga) -> serde_json::Value {
    serde_json::json!({ "id": m.id, "title": m.title, "alt_title": m.alt_titles.iter().cloned().collect::<Vec<_>>().join("\n"),
        "url": m.url, "public_url": m.public_url, "rating": m.rating,
        "nsfw": m.content_rating == Some(ContentRating::Adult),
        "content_rating": m.content_rating.map(|v| v.as_str()), "cover_url": m.cover_url.clone().unwrap_or_default(),
        "large_cover_url": m.large_cover_url, "state": m.state.map(|v| v.as_str()),
        "author": m.authors.iter().cloned().collect::<Vec<_>>().join("\n"), "source": m.source,
        "tags": m.tags.iter().map(tag_backup).collect::<Vec<_>>() })
}

fn tag_backup(tag: &MangaTag) -> serde_json::Value {
    serde_json::json!({
        "id": tag_id(tag), "title": tag.title, "key": tag.key,
        "source": tag.source, "pinned": false
    })
}

#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub categories: usize,
    pub favourites: usize,
    pub history: usize,
    pub bookmarks: usize,
    pub sources: usize,
    pub settings: usize,
    pub reader_grid: usize,
    pub source_settings: usize,
    pub scrobbling: usize,
    pub statistics: usize,
    pub saved_filters: usize,
    /// Sections present in the backup that this version does not import.
    pub skipped_sections: Vec<String>,
    /// Records that failed to import, with the reason.
    pub errors: Vec<String>,
}

// ---- Kotatsu backup JSON models (`backups/data/model/*.kt`) ----

#[derive(Deserialize)]
pub(crate) struct MangaBackup {
    /// Called `manga_id` by the sync server.
    #[serde(alias = "manga_id")]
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
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    sort_key: i32,
    #[serde(default)]
    used_at: i64,
    #[serde(default)]
    added_in: i32,
    #[serde(default)]
    pinned: bool,
}

impl MangaBackup {
    /// Port of `MangaBackup.toEntity()` + `MangaEntity.toManga()`.
    pub(crate) fn into_manga(self) -> Manga {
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

/// App settings that go into backups. Folders, accounts and secrets of this computer do not;
/// a test in the app checks that no setting is forgotten here.
pub const APP_SETTINGS: &[&str] = &[
    "ui_prefs",
    "notify_chapters",
    "notify_downloads",
    "notify_hide_adult",
    "stats_on",
    "suggestions",
    "suggestions_notifications",
    "suggestions_exclude_nsfw",
    "suggestions_exclude_tags",
    "discord_rpc",
    "discord_rpc_skip_nsfw",
    "incognito_nsfw",
    "no_nsfw",
    "mirror_switching",
    "images_proxy",
    "tracker_no_nsfw",
    "tracker_download",
    "chapters_clear_auto",
    "backup_periodic",
    "backup_periodic_freq",
    "backup_periodic_count",
    "auto_update",
];

/// Sections in the order they are imported: categories must exist before favourites reference them.
const SECTIONS: &[&str] = &[
    "categories",
    "favourites",
    "history",
    "bookmarks",
    "sources",
    "settings",
    "reader_grid",
    "rustatsu_source_settings",
    "scrobbling",
    "statistics",
    "saved_filters",
    "rustatsu_title_settings",
    "rustatsu_app_settings",
];

/// How far an import is, in records of the whole backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ImportProgress {
    pub section: &'static str,
    pub done: usize,
    pub total: usize,
}

type Section = (&'static str, Vec<serde_json::Value>);

/// Reads every section before anything is stored, so a wrong or damaged file changes nothing.
/// Entries that are no backup section are not read at all: they may be anything.
fn read_sections<R: Read + Seek>(reader: R, skipped: &mut Vec<String>) -> Result<Vec<Section>> {
    let mut zip = zip::ZipArchive::new(reader).map_err(|_| Error::NotABackup)?;
    let mut sections: Vec<(usize, Section)> = Vec::new();
    let mut is_backup = false;
    for i in 0..zip.len() {
        let mut file = zip
            .by_index(i)
            .map_err(|e| Error::Backup(format!("entry {i}: {e}")))?;
        // Names match case-insensitively, like BackupSection.of().
        let name = file
            .name()
            .map_err(|e| Error::Backup(format!("entry {i}: {e}")))?
            .to_lowercase();
        if name == "index" {
            is_backup = true;
            continue;
        }
        let Some(order) = SECTIONS.iter().position(|s| *s == name) else {
            skipped.push(name);
            continue;
        };
        is_backup = true;
        let mut text = String::new();
        file.read_to_string(&mut text)
            .map_err(|e| Error::Backup(format!("{name}: {e}")))?;
        let items = serde_json::from_str(&text)
            .map_err(|e| Error::Backup(format!("{name} is not a JSON array: {e}")))?;
        sections.push((order, (SECTIONS[order], items)));
    }
    if !is_backup {
        return Err(Error::NotABackup);
    }
    sections.sort_by_key(|(order, _)| *order);
    Ok(sections.into_iter().map(|(_, section)| section).collect())
}

/// Imports a Kotatsu backup into `storage` in a single transaction per section.
/// Individual bad records are reported in [`ImportReport::errors`] and skipped.
pub fn import_kotatsu_backup<R: Read + Seek>(storage: &mut Storage, reader: R) -> Result<ImportReport> {
    import_with_progress(storage, reader, |_| {})
}

/// Like [`import_kotatsu_backup`]; `on_progress` is called before the first and after every record.
pub fn import_with_progress<R: Read + Seek>(
    storage: &mut Storage,
    reader: R,
    mut on_progress: impl FnMut(ImportProgress),
) -> Result<ImportReport> {
    let mut report = ImportReport::default();
    let sections = read_sections(reader, &mut report.skipped_sections)?;
    let total = sections.iter().map(|(_, items)| items.len()).sum();
    let mut done = 0;
    for (name, items) in sections {
        let mut step = |records: usize| {
            done += records;
            on_progress(ImportProgress {
                section: name,
                done,
                total,
            });
        };
        step(0);
        match name {
            "categories" => {
                report.categories = import_section(
                    storage,
                    items,
                    &mut step,
                    &mut report.errors,
                    |s, c: CategoryBackup| {
                        s.upsert_category(&Category {
                            id: c.category_id,
                            title: c.title,
                            sort_key: c.sort_key,
                            order: c.order,
                            track: c.track,
                            show_in_library: c.show_in_lib,
                            created_at: c.created_at,
                        })
                    },
                )?
            }
            "favourites" => {
                report.favourites = import_section(
                    storage,
                    items,
                    &mut step,
                    &mut report.errors,
                    |s, f: FavouriteBackup| {
                        s.upsert_manga(&f.manga.into_manga())?;
                        s.add_favourite_with(f.manga_id, f.category_id, f.sort_key, f.pinned, f.created_at)
                    },
                )?
            }
            "history" => {
                report.history = import_section(
                    storage,
                    items,
                    &mut step,
                    &mut report.errors,
                    |s, h: HistoryBackup| {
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
                    },
                )?
            }
            "bookmarks" => {
                report.bookmarks = import_section(
                    storage,
                    items,
                    &mut step,
                    &mut report.errors,
                    |s, b: BookmarkBackup| {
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
                    },
                )?
            }
            "sources" => {
                report.sources = import_section(
                    storage,
                    items,
                    &mut step,
                    &mut report.errors,
                    |s, src: SourceBackup| {
                        s.conn.execute(
                            "INSERT INTO sources (source, enabled, sort_key, used_at, added_in, pinned)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                             ON CONFLICT(source) DO UPDATE SET enabled = excluded.enabled,
                                sort_key = excluded.sort_key, used_at = excluded.used_at,
                                added_in = excluded.added_in, pinned = excluded.pinned",
                            rusqlite::params![
                                src.source,
                                src.enabled,
                                src.sort_key,
                                src.used_at,
                                src.added_in,
                                src.pinned
                            ],
                        )?;
                        Ok(())
                    },
                )?
            }
            "settings" | "reader_grid" => {
                let count = import_settings(storage, items, name, &mut report.errors)?;
                step(1);
                if name == "settings" {
                    report.settings = count;
                } else {
                    report.reader_grid = count;
                }
            }
            "rustatsu_source_settings" => {
                report.source_settings = import_section(
                    storage,
                    items,
                    &mut step,
                    &mut report.errors,
                    |s, setting: SourceSettingBackup| {
                        s.set_source_setting(&setting.source, &setting.key, Some(&setting.value))
                    },
                )?;
            }
            "scrobbling" => {
                report.scrobbling = import_section(
                    storage,
                    items,
                    &mut step,
                    &mut report.errors,
                    |s, link: Scrobbling| s.upsert_scrobbling(&link),
                )?;
            }
            "statistics" => {
                report.statistics = import_section(
                    storage,
                    items,
                    &mut step,
                    &mut report.errors,
                    |s, session: ReadingSession| s.upsert_session(&session),
                )?;
            }
            "saved_filters" => {
                report.saved_filters = import_section(
                    storage,
                    items,
                    &mut step,
                    &mut report.errors,
                    |s, filter: SavedFilter| s.save_filter(&filter),
                )?;
            }
            "rustatsu_title_settings" => {
                import_section(
                    storage,
                    items,
                    &mut step,
                    &mut report.errors,
                    |s, record: MangaPrefsBackup| match s.get_manga(record.manga_id)? {
                        Some(_) => s.set_manga_prefs(record.manga_id, &record.prefs),
                        None => Ok(()),
                    },
                )?;
            }
            "rustatsu_app_settings" => {
                import_section(
                    storage,
                    items,
                    &mut step,
                    &mut report.errors,
                    // A backup is a file from anywhere: it may not touch other settings.
                    |s, setting: AppSettingBackup| match APP_SETTINGS.contains(&setting.key.as_str()) {
                        true => s.set_app_setting(&setting.key, Some(&setting.value)),
                        false => Err(Error::Backup(format!("unknown setting {}", setting.key))),
                    },
                )?;
            }
            _ => unreachable!("not in SECTIONS"),
        }
    }
    Ok(report)
}

#[derive(Serialize, Deserialize)]
struct MangaPrefsBackup {
    manga_id: i64,
    #[serde(flatten)]
    prefs: MangaPrefs,
}

#[derive(Serialize, Deserialize)]
struct AppSettingBackup {
    key: String,
    value: String,
}

#[derive(Deserialize)]
struct SourceSettingBackup {
    source: String,
    key: String,
    value: String,
}

fn import_settings(
    storage: &mut Storage,
    items: Vec<serde_json::Value>,
    section: &str,
    errors: &mut Vec<String>,
) -> Result<usize> {
    let Some(serde_json::Value::Object(settings)) = items.into_iter().next() else {
        return Err(Error::Backup(format!(
            "{section} does not contain a settings object"
        )));
    };
    storage.transaction(|s| {
        s.conn
            .execute("DELETE FROM backup_settings WHERE section = ?1", [section])?;
        for (key, value) in &settings {
            let value = serde_json::to_string(value).map_err(|e| Error::Backup(e.to_string()))?;
            if let Err(e) = s.conn.execute(
                "INSERT INTO backup_settings (section, key, value) VALUES (?1, ?2, ?3)",
                rusqlite::params![section, key, value],
            ) {
                errors.push(format!("{section}.{key}: {e}"));
            }
        }
        Ok(settings.len())
    })
}

/// Imports each record in one transaction.
fn import_section<T: serde::de::DeserializeOwned>(
    storage: &mut Storage,
    items: Vec<serde_json::Value>,
    step: &mut impl FnMut(usize),
    errors: &mut Vec<String>,
    mut apply: impl FnMut(&Storage, T) -> Result<()>,
) -> Result<usize> {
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
            step(1);
        }
        Ok(count)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn section(archive: &mut zip::ZipArchive<Cursor<Vec<u8>>>, name: &str) -> serde_json::Value {
        let mut text = String::new();
        archive.by_name(name).unwrap().read_to_string(&mut text).unwrap();
        serde_json::from_str(&text).unwrap()
    }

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
            ("settings", r#"[{"theme":"dark"}]"#),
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
        assert_eq!(report.settings, 1);
        assert!(report.skipped_sections.is_empty());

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

    #[test]
    fn other_zip_files_are_refused_and_change_nothing() {
        let mut storage = Storage::open_in_memory().unwrap();
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("kotatsu-devel/README.md", options).unwrap();
        zip.write_all(b"text").unwrap();
        zip.start_file("kotatsu-devel/vtuber.png", options).unwrap();
        zip.write_all(&[0x89, 0x50, 0xff, 0xfe]).unwrap();
        let result = import_kotatsu_backup(&mut storage, zip.finish().unwrap());
        assert!(matches!(result, Err(Error::NotABackup)), "{result:?}");

        // A damaged section is found before the ones in front of it are stored.
        let categories = r#"[{"category_id": 7, "created_at": 1, "sort_key": 0, "title": "Reading"}]"#;
        let damaged = backup(&[("categories", categories), ("history", "[{")]);
        assert!(import_kotatsu_backup(&mut storage, damaged).is_err());
        assert!(storage.categories().unwrap().iter().all(|c| c.id != 7));
    }

    #[test]
    fn import_reports_progress_over_all_sections() {
        let mut storage = Storage::open_in_memory().unwrap();
        let zip = backup(&[
            ("settings", r#"[{"theme":"dark"}]"#),
            ("history", r#"[{"broken": true}, {"broken": true}]"#),
            (
                "Categories",
                r#"[{"category_id": 7, "created_at": 1, "sort_key": 0, "title": "A"}]"#,
            ),
        ]);
        let mut seen = Vec::new();
        import_with_progress(&mut storage, zip, |p| seen.push((p.section, p.done, p.total))).unwrap();
        assert_eq!(
            seen,
            [
                ("categories", 0, 4),
                ("categories", 1, 4),
                ("history", 1, 4),
                ("history", 2, 4),
                ("history", 3, 4),
                ("settings", 3, 4),
                ("settings", 4, 4),
            ]
        );
    }

    #[test]
    fn exported_backup_round_trips_kotatsu_sections() {
        let mut original = Storage::open_in_memory().unwrap();
        let manga: MangaBackup = serde_json::from_str(MANGA).unwrap();
        original.upsert_manga(&manga.into_manga()).unwrap();
        original
            .upsert_category(&Category {
                id: 7,
                title: "Reading".into(),
                sort_key: 2,
                order: "TITLE".into(),
                track: false,
                show_in_library: true,
                created_at: 123,
            })
            .unwrap();
        original.add_favourite_with(42, 7, 3, true, 124).unwrap();
        original
            .upsert_history(&HistoryEntry {
                manga_id: 42,
                created_at: 125,
                updated_at: 126,
                chapter_id: 100,
                page: 3,
                scroll: 0.5,
                percent: 0.25,
                chapters_count: 20,
            })
            .unwrap();
        original
            .add_bookmark(&Bookmark {
                manga_id: 42,
                page_id: 501,
                chapter_id: 100,
                page: 2,
                scroll: 4,
                image_url: "https://example.org/1.jpg".into(),
                created_at: 127,
                percent: 0.1,
            })
            .unwrap();
        original.upsert_source("MANGAPILL", true, 9, true).unwrap();
        original
            .conn
            .execute(
                "UPDATE sources SET used_at = 128, added_in = 42 WHERE source = 'MANGAPILL'",
                [],
            )
            .unwrap();
        original
            .set_source_setting("MANGAPILL", "domain", Some("mangapill.com"))
            .unwrap();
        // Logins stay on this computer.
        for key in ["session_user_agent", "session_storage"] {
            original
                .set_source_setting("MANGALIB", key, Some("secret"))
                .unwrap();
        }
        for (section_name, key, value) in [
            ("settings", "theme", "\"dark\""),
            ("reader_grid", "tap_left", "true"),
        ] {
            original
                .conn
                .execute(
                    "INSERT INTO backup_settings (section, key, value) VALUES (?1, ?2, ?3)",
                    rusqlite::params![section_name, key, value],
                )
                .unwrap();
        }
        let extra = backup(&[
            (
                "scrobbling",
                r#"[{"scrobbler":2,"id":5,"manga_id":42,"target_id":30013,"status":"CURRENT","chapter":3,"comment":null,"rating":0.5}]"#,
            ),
            (
                "statistics",
                r#"[{"manga_id":42,"started_at":1700000000000,"duration":60000,"pages":5}]"#,
            ),
            (
                "saved_filters",
                r#"[{"source":"MANGAPILL","name":"sample","filter":{"year":2020}}]"#,
            ),
        ]);
        let preserved = import_kotatsu_backup(&mut original, extra).unwrap();
        assert_eq!(preserved.saved_filters, 1);
        original
            .set_manga_prefs(
                42,
                &MangaPrefs {
                    mode: Some(2),
                    title: Some("Mine".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!((preserved.scrobbling, preserved.statistics), (1, 1));
        original
            .set_app_setting("ui_prefs", Some(r#"{"theme":"black"}"#))
            .unwrap();
        original.set_app_setting("app_lock", Some("hash")).unwrap();

        let exported = export_kotatsu_backup(&original).unwrap();
        let mut first = zip::ZipArchive::new(Cursor::new(exported.clone())).unwrap();
        let favourite_group = section(&mut first, "favourites");
        let tags = &favourite_group[0]["manga"]["tags"];
        let tag = &tags[0];
        for key in ["id", "title", "key", "source", "pinned"] {
            assert!(tag.get(key).is_some(), "Kotatsu TagBackup requires {key}");
        }
        assert_eq!(
            tag["id"],
            serde_json::json!(crate::tag_id(
                original.get_manga(42).unwrap().unwrap().tags.first().unwrap()
            ))
        );
        let bookmark_group = section(&mut first, "bookmarks");
        assert_eq!(bookmark_group[0]["tags"], *tags);

        let mut restored = Storage::open_in_memory().unwrap();
        let report = import_kotatsu_backup(&mut restored, Cursor::new(exported)).unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.saved_filters, 1);
        assert_eq!(
            restored.manga_prefs(42).unwrap().unwrap().title.as_deref(),
            Some("Mine")
        );
        assert_eq!(restored.manga_prefs(42).unwrap().unwrap().mode, Some(2));
        assert_eq!(
            restored.app_setting("ui_prefs").unwrap().as_deref(),
            Some(r#"{"theme":"black"}"#)
        );
        assert_eq!(restored.app_setting("app_lock").unwrap(), None);
        assert_eq!((report.scrobbling, report.statistics), (1, 1));
        assert_eq!(
            (
                report.categories,
                report.favourites,
                report.history,
                report.bookmarks,
                report.sources,
                report.settings,
                report.reader_grid,
                report.source_settings
            ),
            (1, 1, 1, 1, 1, 1, 1, 1)
        );
        let mut second =
            zip::ZipArchive::new(Cursor::new(export_kotatsu_backup(&restored).unwrap())).unwrap();
        for name in [
            "categories",
            "favourites",
            "history",
            "bookmarks",
            "sources",
            "settings",
            "reader_grid",
            "rustatsu_source_settings",
            "scrobbling",
            "statistics",
            "saved_filters",
            "rustatsu_title_settings",
            "rustatsu_app_settings",
        ] {
            assert_eq!(section(&mut first, name), section(&mut second, name), "{name}");
        }
    }

    #[test]
    fn a_backup_cannot_change_other_settings() {
        let mut storage = Storage::open_in_memory().unwrap();
        let zip = backup(&[(
            "rustatsu_app_settings",
            r#"[{"key":"app_lock","value":"x"},{"key":"no_nsfw","value":"true"}]"#,
        )]);
        let report = import_kotatsu_backup(&mut storage, zip).unwrap();
        assert_eq!(report.errors.len(), 1);
        assert_eq!(storage.app_setting("app_lock").unwrap(), None);
        assert_eq!(storage.app_setting("no_nsfw").unwrap().as_deref(), Some("true"));
    }
}
