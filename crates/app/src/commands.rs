//! Tauri commands: the frontend's API. Errors are returned as display strings.

use rustatsu_model::{Manga, MangaChapter, MangaListFilter, SortOrder};
use rustatsu_parsers::registry;
use rustatsu_storage::backup::{ImportReport, import_kotatsu_backup};
use rustatsu_storage::{Category, HistoryEntry, now_millis};
use serde::Serialize;
use tauri::State;

use crate::state::AppState;

type CmdResult<T> = Result<T, String>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDto {
    name: &'static str,
    title: &'static str,
    locale: &'static str,
    content_type: rustatsu_model::ContentType,
    is_broken: bool,
}

#[tauri::command]
pub fn sources() -> Vec<SourceDto> {
    registry::sources()
        .iter()
        .map(|s| SourceDto {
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
pub struct SourceMeta {
    sort_orders: &'static [SortOrder],
    default_order: SortOrder,
    can_search: bool,
}

#[tauri::command]
pub fn source_meta(state: State<'_, AppState>, source: String) -> CmdResult<SourceMeta> {
    let parser = state.parser(&source)?;
    Ok(SourceMeta {
        sort_orders: parser.available_sort_orders(),
        default_order: parser.default_sort_order(),
        can_search: parser.filter_capabilities().is_search_supported,
    })
}

#[tauri::command]
pub async fn browse(
    state: State<'_, AppState>,
    source: String,
    offset: usize,
    query: Option<String>,
    order: Option<SortOrder>,
) -> CmdResult<Vec<Manga>> {
    let parser = state.parser(&source)?;
    let order = order.unwrap_or_else(|| parser.default_sort_order());
    let filter = MangaListFilter {
        query: query.filter(|q| !q.trim().is_empty()),
        ..Default::default()
    };
    let list = parser
        .get_list(offset, order, &filter)
        .await
        .map_err(|e| e.to_string())?;
    tracing::debug!(%source, offset, count = list.len(), "browse");
    Ok(list)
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
pub async fn details(state: State<'_, AppState>, manga: Manga) -> CmdResult<DetailsDto> {
    let parser = state.parser(&manga.source)?;
    let mut full = parser.get_details(&manga).await.map_err(|e| e.to_string())?;
    if full.title.is_empty() {
        full.title = manga.title.clone();
    }
    state.db(|db| {
        db.upsert_manga(&full)?;
        db.save_chapters(full.id, full.chapters.as_deref().unwrap_or_default())?;
        Ok(DetailsDto {
            categories: db.categories_of(full.id)?,
            history: db.history_for(full.id)?,
            manga: full,
        })
    })
}

/// Stored copy of a title (works offline for library/history entries).
#[tauri::command]
pub fn cached_manga(state: State<'_, AppState>, id: i64) -> CmdResult<Option<Manga>> {
    state.db(|db| db.get_manga(id))
}

/// Resolved image URLs of a chapter's pages.
#[tauri::command]
pub async fn pages(state: State<'_, AppState>, chapter: MangaChapter) -> CmdResult<Vec<String>> {
    let parser = state.parser(&chapter.source)?;
    let pages = parser.get_pages(&chapter).await.map_err(|e| e.to_string())?;
    let mut urls = Vec::with_capacity(pages.len());
    for page in &pages {
        urls.push(parser.get_page_url(page).await.map_err(|e| e.to_string())?);
    }
    Ok(urls)
}

#[tauri::command]
pub fn save_progress(
    state: State<'_, AppState>,
    manga: Manga,
    chapter_id: i64,
    page: i32,
    percent: f32,
) -> CmdResult<()> {
    state.db(|db| {
        if db.get_manga(manga.id)?.is_none() {
            db.upsert_manga(&manga)?;
        }
        let now = now_millis();
        let created_at = db.history_for(manga.id)?.map_or(now, |h| h.created_at);
        db.upsert_history(&HistoryEntry {
            manga_id: manga.id,
            created_at,
            updated_at: now,
            chapter_id,
            page,
            scroll: 0.0,
            percent,
            chapters_count: manga.chapters.as_ref().map_or(0, |c| c.len() as i32),
        })
    })
}

#[derive(Serialize)]
pub struct HistoryItem {
    entry: HistoryEntry,
    manga: Manga,
}

#[tauri::command]
pub fn history(state: State<'_, AppState>, limit: Option<usize>) -> CmdResult<Vec<HistoryItem>> {
    state.db(|db| {
        Ok(db
            .history(limit.unwrap_or(200))?
            .into_iter()
            .map(|(entry, manga)| HistoryItem { entry, manga })
            .collect())
    })
}

#[tauri::command]
pub fn remove_history(state: State<'_, AppState>, manga_id: i64) -> CmdResult<()> {
    state.db(|db| db.delete_history(manga_id))
}

#[tauri::command]
pub fn categories(state: State<'_, AppState>) -> CmdResult<Vec<Category>> {
    state.db(|db| {
        let mut list = db.categories()?;
        if list.is_empty() {
            list.push(db.create_category("Favourites")?);
        }
        Ok(list)
    })
}

#[tauri::command]
pub fn create_category(state: State<'_, AppState>, title: String) -> CmdResult<Category> {
    let title = title.trim();
    if title.is_empty() {
        return Err("Category name cannot be empty".into());
    }
    state.db(|db| db.create_category(title))
}

#[tauri::command]
pub fn set_favourite(
    state: State<'_, AppState>,
    manga: Manga,
    category_id: i64,
    favourite: bool,
) -> CmdResult<()> {
    state.db(|db| {
        if favourite {
            db.upsert_manga(&manga)?;
            db.add_favourite(manga.id, category_id)
        } else {
            db.remove_favourite(manga.id, category_id)
        }
    })
}

#[tauri::command]
pub fn favourites(state: State<'_, AppState>, category_id: i64) -> CmdResult<Vec<Manga>> {
    state.db(|db| db.favourites(category_id))
}

/// Imports a Kotatsu backup file's bytes (read by the frontend from a file input).
#[tauri::command]
pub fn import_backup(state: State<'_, AppState>, data: Vec<u8>) -> CmdResult<ImportReport> {
    state.db(|db| import_kotatsu_backup(db, std::io::Cursor::new(data)))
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
