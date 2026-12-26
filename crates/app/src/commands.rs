//! Tauri commands: the frontend's API. Errors are returned as display strings.

use rustatsu_model::{Manga, MangaChapter};
use rustatsu_parsers::{MangaParser, registry};
use rustatsu_storage::{Bookmark, Category, HistoryEntry, LibraryRow, MangaPrefs, now_millis};
use serde::Serialize;
use tauri::State;
use tauri_plugin_dialog::DialogExt;

use crate::explore::with_mirrors;
use crate::ipc::{Id, Js};
use crate::local::LOCAL;
use crate::state::AppState;

pub type CmdResult<T> = Result<T, CmdError>;

/// An error for the UI: a message, and what the user can do about it if that is known.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CmdError {
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    browser: Option<BrowserHint>,
}

/// The website wants to be opened in a browser window first.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserHint {
    source: String,
    url: String,
    /// A login, not a check.
    login: bool,
    /// The site showed a browser check, as opposed to a plain refusal.
    challenge: bool,
}

impl CmdError {
    pub fn from_source(parser: &dyn MangaParser, error: rustatsu_parsers::Error) -> Self {
        use rustatsu_net::NetError;
        use rustatsu_parsers::Error;
        let challenge = matches!(
            error,
            Error::Net(NetError::CloudflareChallenge { .. } | NetError::UnexpectedHtml { .. })
        );
        let login = matches!(error, Error::AuthRequired { .. });
        let url = match parser.auth() {
            Some(auth) if login => Some(auth.auth_url()),
            _ => error.browser_url(),
        };
        Self {
            message: error.to_string(),
            browser: url.map(|url| BrowserHint {
                source: parser.source().name.to_owned(),
                url,
                login,
                challenge,
            }),
        }
    }
}

impl std::fmt::Display for CmdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<String> for CmdError {
    fn from(message: String) -> Self {
        Self {
            message,
            browser: None,
        }
    }
}

impl From<rustatsu_services::Error> for CmdError {
    fn from(e: rustatsu_services::Error) -> Self {
        e.to_string().into()
    }
}

impl From<&str> for CmdError {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDto {
    name: &'static str,
    title: &'static str,
    locale: &'static str,
    content_type: rustatsu_model::ContentType,
    is_broken: bool,
    /// Works only after the user opened the site in the app's browser window.
    needs_browser: bool,
}

#[tauri::command]
pub fn sources() -> Vec<SourceDto> {
    let enabled = registry::sources().iter().map(|s| (s, false));
    let browser = registry::browser_sources().iter().map(|s| (*s, true));
    enabled
        .chain(browser)
        .map(|(s, needs_browser)| SourceDto {
            needs_browser,
            name: s.info.name,
            title: s.info.title,
            locale: s.info.locale,
            content_type: s.info.content_type,
            is_broken: s.info.is_broken,
        })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSettingDto {
    key: &'static str,
    value: Option<String>,
    default_value: Option<String>,
}

#[tauri::command(async)]
pub fn source_settings(state: State<'_, AppState>, source: String) -> CmdResult<Vec<SourceSettingDto>> {
    let parser = state.parser(&source)?;
    let keys = parser.config_keys();
    state.db(|db| {
        Ok(keys
            .iter()
            .map(|key| SourceSettingDto {
                key: key.key(),
                value: db.source_setting(&source, key.key()).ok().flatten(),
                default_value: key.default_value(),
            })
            .collect())
    })
}

#[tauri::command(async)]
pub fn set_source_setting(
    state: State<'_, AppState>,
    source: String,
    key: String,
    value: Option<String>,
) -> CmdResult<()> {
    let parser = state.parser(&source)?;
    if !parser.config_keys().iter().any(|config| config.key() == key) {
        return Err(format!("{source} does not expose setting {key}").into());
    }
    state.db(|db| db.set_source_setting(&source, &key, value.as_deref()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailsDto {
    manga: Manga,
    categories: Vec<i64>,
    history: Option<HistoryEntry>,
}

/// Loads full details and caches the title + chapters in the library DB.
#[tauri::command]
pub async fn details(state: State<'_, AppState>, manga: Js<Manga>) -> CmdResult<Js<DetailsDto>> {
    let manga = manga.0;
    let mut full = if manga.source == LOCAL {
        let id = manga.id;
        let found = crate::local::find(state.inner(), id)?;
        found.ok_or("The files of this title are gone")?.manga
    } else {
        let parser = state.parser(&manga.source)?;
        with_mirrors(
            state.inner(),
            parser.as_ref(),
            |_| true,
            || parser.get_details(&manga),
        )
        .await?
    };
    if full.title.is_empty() {
        full.title = manga.title.clone();
    }
    state.db(|db| {
        db.upsert_manga(&full)?;
        db.save_chapters(full.id, full.chapters.as_deref().unwrap_or_default())?;
        Ok(Js(DetailsDto {
            categories: db.categories_of(full.id)?,
            history: db.history_for(full.id)?,
            manga: full,
        }))
    })
}

/// Stored copy of a title with its library state (works offline).
#[tauri::command(async)]
pub fn cached_manga(state: State<'_, AppState>, id: Id) -> CmdResult<Option<Js<DetailsDto>>> {
    state.db(|db| {
        let Some(manga) = db.get_manga(id.0)? else {
            return Ok(None);
        };
        Ok(Some(Js(DetailsDto {
            categories: db.categories_of(id.0)?,
            history: db.history_for(id.0)?,
            manga,
        })))
    })
}

#[derive(Serialize)]
pub struct PageDto {
    pub id: i64,
    pub url: String,
}

/// Resolved image URLs of a chapter's pages.
#[tauri::command]
pub async fn pages(state: State<'_, AppState>, chapter: Js<MangaChapter>) -> CmdResult<Js<Vec<PageDto>>> {
    let chapter = chapter.0;
    if chapter.source == LOCAL {
        let roots = state.roots()?;
        let read = tauri::async_runtime::spawn_blocking(move || crate::local::pages(&roots, &chapter));
        return Ok(Js(read.await.map_err(|e| e.to_string())??));
    }
    let parser = state.parser(&chapter.source)?;
    let pages = with_mirrors(
        state.inner(),
        parser.as_ref(),
        |pages: &Vec<_>| !pages.is_empty(),
        || parser.get_pages(&chapter),
    )
    .await?;
    let mut urls = Vec::with_capacity(pages.len());
    for page in &pages {
        urls.push(PageDto {
            id: page.id,
            url: parser.get_page_url(page).await.map_err(|e| e.to_string())?,
        });
    }
    Ok(Js(urls))
}

/// `scroll` is the position inside the page as a fraction (`0.0..1.0`). Kotatsu
/// stores device pixels here, which mean nothing on another screen; a fraction is
/// harmless when exported and lets long webtoon pages resume in the right place.
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)] // Tauri maps each to a named invoke argument.
pub fn save_progress(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    manga: Js<Manga>,
    chapter_id: Id,
    page: i32,
    scroll: f32,
    percent: f32,
    chapters_count: i32,
) -> CmdResult<()> {
    let manga = manga.0;
    let now = now_millis();
    let new_chapter = state.db(|db| {
        if crate::privacy::is_private(db, &manga)? {
            return Ok(false);
        }
        if db.get_manga(manga.id)?.is_none() {
            db.upsert_manga(&manga)?;
        }
        let previous = db.history_for(manga.id)?;
        db.upsert_history(&HistoryEntry {
            manga_id: manga.id,
            created_at: previous.as_ref().map_or(now, |h| h.created_at),
            updated_at: now,
            chapter_id: chapter_id.0,
            page,
            scroll,
            percent,
            chapters_count,
        })?;
        let new_chapter = previous.is_none_or(|h| h.chapter_id != chapter_id.0);
        if new_chapter {
            crate::tracker::on_chapter_read(db, manga.id, chapter_id.0)?;
        }
        if db.app_setting(crate::stats::STATS_ENABLED)?.as_deref() == Some("true")
            && let Some(session) = state.stats.on_state(manga.id, chapter_id.0, page, now)
        {
            db.upsert_session(&session)?;
        }
        let label = match db.chapter_label(manga.id, chapter_id.0)? {
            Some((name, _)) if !name.is_empty() => name,
            Some((_, number)) if number > 0.0 => format!("Chapter {number}"),
            _ => "Reading".into(),
        };
        state.presence.update(db, &manga, label)?;
        Ok(new_chapter)
    })?;
    if new_chapter {
        tauri::async_runtime::spawn(async move {
            crate::scrobbling::report(&app, manga.id, chapter_id.0).await;
        });
    }
    Ok(())
}

/// The reader was closed: ends the reading session and the Discord status.
#[tauri::command]
pub fn reader_closed(state: State<'_, AppState>) {
    state.stats.end();
    state.presence.clear();
}

#[derive(Serialize)]
pub struct HistoryItem {
    entry: HistoryEntry,
    manga: Manga,
    /// Name of the chapter being read, when its chapter list is stored.
    chapter: Option<String>,
}

#[tauri::command(async)]
pub fn history(state: State<'_, AppState>, limit: Option<usize>) -> CmdResult<Js<Vec<HistoryItem>>> {
    state.db(|db| {
        let mut items = Vec::new();
        for (entry, manga) in db.history(limit.unwrap_or(200))? {
            let chapter =
                db.chapter_label(entry.manga_id, entry.chapter_id)?
                    .map(|(name, number)| match name.is_empty() {
                        false => name,
                        true => format!("Chapter {number}"),
                    });
            items.push(HistoryItem {
                entry,
                manga,
                chapter,
            });
        }
        Ok(Js(items))
    })
}

/// Port of `MarkAsReadUseCase`. `false` if the chapters are not known yet.
#[tauri::command(async)]
pub fn mark_completed(state: State<'_, AppState>, manga_id: Id) -> CmdResult<bool> {
    let id = manga_id.0;
    state.db(|db| {
        let Some(manga) = db.get_manga(id)? else {
            return Ok(false);
        };
        let previous = db.history_for(id)?;
        let branch = crate::library::preferred_branch(&manga, previous.as_ref().map(|h| h.chapter_id));
        let chapters = manga.chapters_in_branch(branch.as_deref());
        let Some(last) = chapters.last() else {
            return Ok(false);
        };
        let now = now_millis();
        db.upsert_history(&HistoryEntry {
            manga_id: id,
            created_at: previous.map_or(now, |h| h.created_at),
            updated_at: now,
            chapter_id: last.id,
            page: 0,
            scroll: 0.0,
            percent: 1.0,
            chapters_count: chapters.len() as i32,
        })?;
        crate::tracker::on_chapter_read(db, id, last.id)?;
        Ok(true)
    })
}

/// Makes a chapter the one to continue with; those before it count as read.
/// Port of `ChaptersPagesViewModel.markChapterAsCurrent`.
#[tauri::command(async)]
pub fn mark_current(state: State<'_, AppState>, manga_id: Id, chapter_id: Id) -> CmdResult<()> {
    let (id, chapter_id) = (manga_id.0, chapter_id.0);
    let found = state.db(|db| {
        let Some(manga) = db.get_manga(id)? else {
            return Ok(false);
        };
        let branch = crate::library::preferred_branch(&manga, Some(chapter_id));
        let chapters = manga.chapters_in_branch(branch.as_deref());
        let Some(index) = chapters.iter().position(|c| c.id == chapter_id) else {
            return Ok(false);
        };
        let now = now_millis();
        db.upsert_history(&HistoryEntry {
            manga_id: id,
            created_at: db.history_for(id)?.map_or(now, |h| h.created_at),
            updated_at: now,
            chapter_id,
            page: 0,
            scroll: 0.0,
            percent: index as f32 / chapters.len() as f32,
            chapters_count: chapters.len() as i32,
        })?;
        crate::tracker::on_chapter_read(db, id, chapter_id)?;
        Ok(true)
    })?;
    if found {
        Ok(())
    } else {
        Err("This chapter is not in the stored list. Open the title again first.".into())
    }
}

#[tauri::command(async)]
pub fn remove_history(state: State<'_, AppState>, manga_id: Id) -> CmdResult<()> {
    state.db(|db| db.delete_history(manga_id.0))
}

/// Undoes `remove_history`.
#[tauri::command(async)]
pub fn restore_history(state: State<'_, AppState>, manga_id: Id) -> CmdResult<()> {
    state.db(|db| db.restore_history(manga_id.0))
}

#[tauri::command(async)]
pub fn categories(state: State<'_, AppState>) -> CmdResult<Vec<Category>> {
    state.db(|db| {
        let mut list = db.categories()?;
        if list.is_empty() {
            list.push(db.create_category("Favourites")?);
        }
        Ok(list)
    })
}

#[tauri::command(async)]
pub fn create_category(state: State<'_, AppState>, title: String) -> CmdResult<Category> {
    let title = title.trim();
    if title.is_empty() {
        return Err("Category name cannot be empty".into());
    }
    state.db(|db| db.create_category(title))
}

#[tauri::command(async)]
pub fn set_favourite(
    state: State<'_, AppState>,
    manga: Js<Manga>,
    category_id: i64,
    favourite: bool,
) -> CmdResult<()> {
    let manga = manga.0;
    state.db(|db| {
        if favourite {
            db.upsert_manga(&manga)?;
            db.add_favourite(manga.id, category_id)
        } else {
            db.remove_favourite(manga.id, category_id)
        }
    })
}

#[tauri::command(async)]
pub fn rename_category(state: State<'_, AppState>, id: i64, title: String) -> CmdResult<()> {
    let title = title.trim();
    if title.is_empty() {
        return Err("Category name cannot be empty".into());
    }
    state.db(|db| db.rename_category(id, title))
}

#[tauri::command(async)]
pub fn delete_category(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    state.db(|db| db.delete_category(id))
}

#[tauri::command(async)]
pub fn set_category_track(state: State<'_, AppState>, id: i64, track: bool) -> CmdResult<()> {
    state.db(|db| db.set_category_track(id, track))
}

/// Titles of a category, or with `None` of every category shown under "All".
#[tauri::command(async)]
pub fn library(state: State<'_, AppState>, category_id: Option<i64>) -> CmdResult<Js<Vec<LibraryRow>>> {
    state.db(|db| Ok(Js(db.library(category_id)?)))
}

#[tauri::command(async)]
pub fn set_favourite_pinned(state: State<'_, AppState>, manga_id: Id, pinned: bool) -> CmdResult<()> {
    state.db(|db| db.set_favourite_pinned(manga_id.0, pinned))
}

#[tauri::command(async)]
pub fn set_category_order(state: State<'_, AppState>, id: i64, order: String) -> CmdResult<()> {
    state.db(|db| db.set_category_order(id, &order))
}

#[tauri::command(async)]
pub fn set_category_visible(state: State<'_, AppState>, id: i64, visible: bool) -> CmdResult<()> {
    state.db(|db| db.set_category_visible(id, visible))
}

#[tauri::command(async)]
pub fn reorder_categories(state: State<'_, AppState>, ids: Vec<i64>) -> CmdResult<()> {
    state.db(|db| db.reorder_categories(&ids))
}

/// Forgets what was read since `since`, optionally not for titles in the library.
#[tauri::command(async)]
pub fn clear_history(state: State<'_, AppState>, since: i64, keep_library: bool) -> CmdResult<usize> {
    state.db(|db| db.clear_history(since, keep_library))
}

/// What the user changed about a title: page colours, name, cover, rating.
#[tauri::command(async)]
pub fn manga_prefs(state: State<'_, AppState>, manga_id: Id) -> CmdResult<MangaPrefs> {
    state.db(|db| Ok(db.manga_prefs(manga_id.0)?.unwrap_or_default()))
}

#[tauri::command(async)]
pub fn set_manga_prefs(state: State<'_, AppState>, manga: Js<Manga>, prefs: MangaPrefs) -> CmdResult<()> {
    state.db(|db| {
        if db.get_manga(manga.0.id)?.is_none() {
            db.upsert_manga(&manga.0)?;
        }
        db.set_manga_prefs(manga.0.id, &prefs)
    })
}

/// Names, covers and ratings the user gave titles, by title id.
#[tauri::command(async)]
pub fn title_overrides(
    state: State<'_, AppState>,
) -> CmdResult<std::collections::HashMap<String, MangaPrefs>> {
    let all = state.db(|db| db.all_manga_prefs())?;
    Ok(all
        .into_iter()
        .filter(|(_, p)| p.title.is_some() || p.cover_url.is_some() || p.content_rating.is_some())
        .map(|(id, p)| (id.to_string(), p))
        .collect())
}

/// Milliseconds the user takes per page of a title, 0 if unknown.
#[tauri::command(async)]
pub fn time_per_page(state: State<'_, AppState>, manga_id: Id) -> CmdResult<i64> {
    state.db(|db| db.time_per_page(manga_id.0))
}

/// Moves favourites and reading progress from one title to the same title on another
/// source. Port of `MigrateUseCase`. Uses the stored chapters of the old title only:
/// people migrate because its source no longer answers.
#[tauri::command]
pub async fn migrate_manga(state: State<'_, AppState>, from: Id, to: Js<Manga>) -> CmdResult<()> {
    let parser = state.parser(&to.0.source)?;
    let new = parser
        .get_details(&to.0)
        .await
        .map_err(|e| CmdError::from_source(parser.as_ref(), e))?;
    if from.0 == new.id {
        return Err("This is the same title".into());
    }
    state.db(|db| {
        let old = db
            .get_manga(from.0)?
            .ok_or_else(|| rustatsu_storage::Error::NotFound("the old title".into()))?;
        db.transaction(|db| {
            db.upsert_manga(&new)?;
            db.save_chapters(new.id, new.chapters.as_deref().unwrap_or_default())?;
            for category in db.categories_of(old.id)? {
                db.add_favourite(new.id, category)?;
                db.remove_favourite(old.id, category)?;
            }
            if let Some(history) = db.history_for(old.id)?
                && let Some(moved) = crate::library::migrated_history(&old, &new, &history)
            {
                db.upsert_history(&moved)?;
                db.delete_history(old.id)?;
            }
            db.move_records(old.id, new.id)?;
            Ok(())
        })
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkGroup {
    manga: Manga,
    bookmarks: Vec<Bookmark>,
}

#[tauri::command(async)]
pub fn bookmarks(state: State<'_, AppState>) -> CmdResult<Js<Vec<BookmarkGroup>>> {
    state.db(|db| {
        let mut groups = Vec::new();
        for manga in db.bookmarked_manga()? {
            groups.push(BookmarkGroup {
                bookmarks: db.bookmarks(manga.id)?,
                manga,
            });
        }
        Ok(Js(groups))
    })
}

#[tauri::command(async)]
pub fn manga_bookmarks(state: State<'_, AppState>, manga_id: Id) -> CmdResult<Js<Vec<Bookmark>>> {
    state.db(|db| Ok(Js(db.bookmarks(manga_id.0)?)))
}

#[tauri::command(async)]
pub fn add_bookmark(state: State<'_, AppState>, manga: Js<Manga>, bookmark: Js<Bookmark>) -> CmdResult<()> {
    state.db(|db| {
        if db.get_manga(manga.0.id)?.is_none() {
            db.upsert_manga(&manga.0)?;
        }
        db.add_bookmark(&bookmark.0)
    })
}

#[tauri::command(async)]
pub fn remove_bookmark(state: State<'_, AppState>, manga_id: Id, page_id: Id) -> CmdResult<()> {
    state.db(|db| db.remove_bookmark(manga_id.0, page_id.0))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceUsage {
    name: String,
    pinned: bool,
    used_at: i64,
}

#[tauri::command(async)]
pub fn source_usage(state: State<'_, AppState>) -> CmdResult<Vec<SourceUsage>> {
    state.db(|db| {
        Ok(db
            .source_usage()?
            .into_iter()
            .map(|(name, pinned, used_at)| SourceUsage {
                name,
                pinned,
                used_at,
            })
            .collect())
    })
}

#[tauri::command(async)]
pub fn set_source_pinned(state: State<'_, AppState>, source: String, pinned: bool) -> CmdResult<()> {
    state.db(|db| db.set_source_pinned(&source, pinned))
}

#[tauri::command(async)]
pub fn mark_source_used(state: State<'_, AppState>, source: String) -> CmdResult<()> {
    state.db(|db| {
        if db.app_setting(crate::privacy::INCOGNITO)?.as_deref() == Some("true") {
            return Ok(());
        }
        db.mark_source_used(&source)
    })
}

#[tauri::command(async)]
pub fn set_source_enabled(state: State<'_, AppState>, source: String, enabled: bool) -> CmdResult<()> {
    state.db(|db| db.set_source_enabled(&source, enabled))
}

/// Sources the user does not want to see.
#[tauri::command(async)]
pub fn switched_off_sources(state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    state.db(|db| db.switched_off_sources())
}

#[tauri::command]
pub fn set_fullscreen(window: tauri::WebviewWindow, fullscreen: bool) -> CmdResult<()> {
    window
        .set_fullscreen(fullscreen)
        .map_err(|e| e.to_string().into())
}

/// Opens a title's website in the default browser.
#[tauri::command(async)]
pub fn open_external(url: String) -> CmdResult<()> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("Only web addresses can be opened".into());
    }
    open::that_detached(url).map_err(|e| e.to_string().into())
}

/// Folders used while the user has not chosen others.
#[derive(Serialize)]
pub struct DefaultFolders {
    downloads: std::path::PathBuf,
    backups: std::path::PathBuf,
}

#[tauri::command]
pub fn default_folders(state: State<'_, AppState>) -> DefaultFolders {
    DefaultFolders {
        downloads: state.default_downloads_dir.clone(),
        backups: crate::backups::default_dir(&state),
    }
}

/// Shows a folder in the file manager; for a file, the folder it is in. Never opens a file itself.
#[tauri::command]
pub async fn open_folder(state: State<'_, AppState>, path: std::path::PathBuf) -> CmdResult<()> {
    // The app only creates it with the first backup.
    if path == crate::backups::default_dir(&state) {
        std::fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    let folder = match path.parent() {
        Some(parent) if path.is_file() => parent,
        _ => &path,
    };
    if !folder.is_dir() {
        return Err(format!("This folder does not exist any more: {}", folder.display()).into());
    }
    open::that_detached(folder).map_err(|e| e.to_string().into())
}

#[derive(Serialize)]
pub struct StorageUsage {
    images: u64,
    downloads: u64,
    library: u64,
}

fn size_of(path: &std::path::Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    let entries = std::fs::read_dir(path).into_iter().flatten().flatten();
    entries.map(|e| size_of(&e.path())).sum()
}

/// Bytes on disk.
#[tauri::command]
pub async fn storage_usage(state: State<'_, AppState>) -> CmdResult<StorageUsage> {
    let downloads = state.roots()?.downloads;
    let (images, library) = (state.image_cache_dir.clone(), state.data_dir.join("library.db"));
    let sizes = tauri::async_runtime::spawn_blocking(move || StorageUsage {
        images: size_of(&images),
        downloads: size_of(&downloads),
        // Recent changes sit in a file of their own.
        library: size_of(&library) + size_of(&library.with_extension("db-wal")),
    });
    sizes.await.map_err(|e| e.to_string().into())
}

/// Saves a page image where the user says, and returns its file. `None` if they cancelled.
#[tauri::command]
pub async fn save_page(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    source: String,
    url: String,
    name: String,
) -> CmdResult<Option<std::path::PathBuf>> {
    let image = crate::images::load(state.inner(), &source, &url).await?;
    let extension = match image.mime.split(';').next().unwrap_or_default() {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/avif" => "avif",
        "image/bmp" => "bmp",
        _ => "jpg",
    };
    let name = crate::downloads::safe_name(&name);
    let folder = state.db(|db| db.app_setting(PAGES_DIR))?;
    let path = match folder {
        Some(folder) => free_path(std::path::Path::new(&folder), &name, extension),
        None => {
            let dialog = app.dialog().file().set_file_name(format!("{name}.{extension}"));
            let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_save_file());
            match picked.await.map_err(|e| e.to_string())? {
                Some(path) => path.into_path().map_err(|e| e.to_string())?,
                None => return Ok(None),
            }
        }
    };
    std::fs::write(&path, image.bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Some(path))
}

/// `name.jpg`, or `name (2).jpg` if that exists.
fn free_path(folder: &std::path::Path, name: &str, extension: &str) -> std::path::PathBuf {
    let mut path = folder.join(format!("{name}.{extension}"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{name} ({n}).{extension}"));
        n += 1;
    }
    path
}

#[tauri::command(async)]
pub fn clear_image_cache(state: State<'_, AppState>) -> CmdResult<()> {
    let files = std::fs::read_dir(&state.image_cache_dir).map_err(|e| e.to_string())?;
    for file in files.flatten() {
        // A file being written right now is simply left for the next time.
        let _ = std::fs::remove_file(file.path());
    }
    Ok(())
}

/// Folder for saved pages. Without one the app asks each time.
pub const PAGES_DIR: &str = "pages_dir";

/// What the page keeps about its looks and the reader, as one JSON object. The page also has a
/// copy in its own storage, to draw the first screen with.
pub const UI_PREFS: &str = "ui_prefs";

/// App settings the UI may read and change. Tokens and other secrets stay out of this list.
pub const UI_SETTINGS: &[&str] = &[
    crate::notify::NOTIFY_CHAPTERS,
    crate::notify::NOTIFY_DOWNLOADS,
    crate::notify::NOTIFY_HIDE_ADULT,
    crate::stats::STATS_ENABLED,
    crate::suggestions::SUGGESTIONS_ENABLED,
    crate::suggestions::SUGGESTIONS_NOTIFY,
    crate::suggestions::SUGGESTIONS_SKIP_ADULT,
    crate::suggestions::SUGGESTIONS_SKIP_TAGS,
    crate::presence::DISCORD_ENABLED,
    crate::presence::DISCORD_APP_ID,
    crate::presence::DISCORD_SKIP_ADULT,
    crate::privacy::INCOGNITO,
    crate::privacy::INCOGNITO_ADULT,
    crate::privacy::NO_ADULT,
    crate::explore::MIRROR_SWITCHING,
    crate::network::IMAGE_PROXY,
    crate::tracker::TRACKER_NO_ADULT,
    crate::tracker::TRACKER_DOWNLOAD,
    crate::local::DOWNLOADS_DIR,
    crate::local::LOCAL_DIRS,
    crate::local::DELETE_READ,
    crate::backups::BACKUP_ENABLED,
    crate::backups::BACKUP_FREQUENCY,
    crate::backups::BACKUP_COUNT,
    crate::backups::BACKUP_DIR,
    PAGES_DIR,
    crate::update::AUTO_UPDATE,
    UI_PREFS,
];

#[tauri::command(async)]
pub fn app_settings(
    state: State<'_, AppState>,
) -> CmdResult<std::collections::HashMap<&'static str, String>> {
    state.db(|db| {
        let mut out = std::collections::HashMap::new();
        for key in UI_SETTINGS {
            if let Some(value) = db.app_setting(key)? {
                out.insert(*key, value);
            }
        }
        Ok(out)
    })
}

#[tauri::command(async)]
pub fn set_app_setting(state: State<'_, AppState>, key: String, value: Option<String>) -> CmdResult<()> {
    if !UI_SETTINGS.contains(&key.as_str()) {
        return Err(format!("Unknown setting {key}").into());
    }
    state.db(|db| db.set_app_setting(&key, value.as_deref()))
}

/// Frontend errors and diagnostics, forwarded to the Rust log.
#[tauri::command]
pub fn frontend_log(level: String, message: String) {
    match level.as_str() {
        "error" => tracing::error!(target: "rustatsu::ui", "{message}"),
        "warn" => tracing::warn!(target: "rustatsu::ui", "{message}"),
        _ => tracing::info!(target: "rustatsu::ui", "{message}"),
    }
}

/// Development aid: `RUSTATSU_START_ROUTE=#/browse/MANGAPILL` opens that page on launch.
#[tauri::command]
pub fn start_route() -> Option<String> {
    std::env::var("RUSTATSU_START_ROUTE")
        .ok()
        .filter(|r| r.starts_with("#/"))
}

#[cfg(test)]
mod settings_tests {
    use rustatsu_storage::backup::APP_SETTINGS;

    /// Settings that stay out of backups: folders and accounts of this computer, and whether the
    /// user reads without history right now (Kotatsu leaves that one out as well).
    const NOT_IN_BACKUPS: &[&str] = &[
        super::PAGES_DIR,
        crate::local::DOWNLOADS_DIR,
        crate::local::LOCAL_DIRS,
        crate::backups::BACKUP_DIR,
        crate::presence::DISCORD_APP_ID,
        crate::privacy::INCOGNITO,
    ];

    #[test]
    fn every_setting_is_in_backups_or_left_out_on_purpose() {
        for key in super::UI_SETTINGS {
            assert_ne!(
                APP_SETTINGS.contains(key),
                NOT_IN_BACKUPS.contains(key),
                "{key} must be in exactly one of the lists"
            );
        }
        for key in APP_SETTINGS.iter().chain(NOT_IN_BACKUPS) {
            assert!(super::UI_SETTINGS.contains(key), "{key} is no setting");
        }
    }
}
