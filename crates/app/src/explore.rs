//! Browsing sources: lists and filters, related titles, web links and saved filters.
//! Ports of `ParserMangaRepository`, `LinkResolver` and `SavedFiltersRepository`.

use futures::future::BoxFuture;
use rustatsu_model::{ContentType, FilterOptions, Manga, MangaListFilter, SortOrder};
use rustatsu_parsers::explore::{resolve_link, source_of_link};
use rustatsu_parsers::{MangaParser, registry};
use rustatsu_storage::SavedFilter;
use serde::Serialize;
use tauri::State;
use url::Url;

use crate::commands::{CmdError, CmdResult};
use crate::ipc::Js;
use crate::notify::is_adult;
use crate::privacy::NO_ADULT;
use crate::state::AppState;

pub const MIRROR_SWITCHING: &str = "mirror_switching";

/// Runs `load`; if the site does not answer and the user allows it, tries its other addresses.
pub async fn with_mirrors<'a, T: Send>(
    state: &AppState,
    parser: &'a dyn MangaParser,
    valid: impl Fn(&T) -> bool + Send,
    load: impl Fn() -> BoxFuture<'a, rustatsu_parsers::Result<T>> + Send,
) -> CmdResult<T> {
    let first = load().await;
    if !first.as_ref().is_ok_and(&valid)
        && state.is_on(MIRROR_SWITCHING)?
        && let Some(found) = state.mirrors.retry(parser, valid, load).await
    {
        return Ok(found);
    }
    first.map_err(|e| CmdError::from_source(parser, e))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceMeta {
    sort_orders: &'static [SortOrder],
    default_order: SortOrder,
    can_search: bool,
    can_filter_search: bool,
    multiple_tags: bool,
    exclude_tags: bool,
    year: bool,
    year_range: bool,
    original_language: bool,
    author: bool,
}

#[tauri::command(async)]
pub fn source_meta(state: State<'_, AppState>, source: String) -> CmdResult<SourceMeta> {
    let parser = state.parser(&source)?;
    let caps = parser.filter_capabilities();
    Ok(SourceMeta {
        sort_orders: parser.available_sort_orders(),
        default_order: parser.default_sort_order(),
        can_search: caps.is_search_supported,
        can_filter_search: caps.is_search_with_filters_supported,
        multiple_tags: caps.is_multiple_tags_supported,
        exclude_tags: caps.is_tags_exclusion_supported,
        year: caps.is_year_supported,
        year_range: caps.is_year_range_supported,
        original_language: caps.is_original_locale_supported,
        author: caps.is_author_search_supported,
    })
}

#[derive(Serialize)]
pub struct Listing {
    items: Vec<Manga>,
    /// How far the list has been read, which is more than `items` when some were hidden.
    count: usize,
}

#[tauri::command]
pub async fn browse(
    state: State<'_, AppState>,
    source: String,
    offset: usize,
    order: Option<SortOrder>,
    filter: MangaListFilter,
) -> CmdResult<Js<Listing>> {
    let parser = state.parser(&source)?;
    let order = order.unwrap_or_else(|| parser.default_sort_order());
    let filter = MangaListFilter {
        query: filter.query.filter(|q| !q.trim().is_empty()),
        ..filter
    };
    // An empty first page may be a dead address; an empty search is just that.
    let may_be_empty = offset > 0 || !filter.is_empty();
    let mut items = with_mirrors(
        state.inner(),
        parser.as_ref(),
        |list: &Vec<Manga>| may_be_empty || !list.is_empty(),
        || parser.get_list(offset, order, &filter),
    )
    .await?;
    let count = items.len();
    tracing::debug!(%source, offset, count, "browse");
    if state.is_on(NO_ADULT)? {
        items.retain(|m| !is_adult(m));
    }
    Ok(Js(Listing { items, count }))
}

#[tauri::command]
pub async fn filter_options(state: State<'_, AppState>, source: String) -> CmdResult<FilterOptions> {
    let parser = state.parser(&source)?;
    with_mirrors(
        state.inner(),
        parser.as_ref(),
        |_| true,
        || parser.get_filter_options(),
    )
    .await
}

/// Titles like this one, from the same source.
#[tauri::command]
pub async fn related(state: State<'_, AppState>, manga: Js<Manga>) -> CmdResult<Js<Vec<Manga>>> {
    // An instance of its own: the one for browsing remembers which page comes next.
    let parser = registry::create(&manga.0.source, state.ctx.clone()).map_err(|e| e.to_string())?;
    let mut list = parser
        .get_related(&manga.0)
        .await
        .map_err(|e| CmdError::from_source(parser.as_ref(), e))?;
    list.retain(|m| m.id != manga.0.id);
    if state.is_on(NO_ADULT)? {
        list.retain(|m| !is_adult(m));
    }
    Ok(Js(list))
}

/// What a Kotatsu link says: `kotatsu.app/manga?source=..&name=..&url=..`.
fn kotatsu_link(link: &Url) -> Option<(String, String, String)> {
    let host = link.host_str()?;
    let ours = match link.scheme() {
        "kotatsu" => host == "manga",
        _ => host == "kotatsu.app" && link.path().trim_end_matches('/') == "/manga",
    };
    let get = |key: &str| {
        let mut pairs = link.query_pairs();
        pairs.find(|(k, _)| k == key).map(|(_, v)| v.into_owned())
    };
    ours.then(|| Some((get("source")?, get("url")?, get("name").unwrap_or_default())))?
}

/// Finds the title at a web address.
#[tauri::command]
pub async fn open_link(state: State<'_, AppState>, link: String) -> CmdResult<Js<Manga>> {
    let link = link.trim();
    let link = Url::parse(link)
        .or_else(|_| Url::parse(&format!("https://{link}")))
        .ok()
        .filter(|u| u.host_str().is_some() && matches!(u.scheme(), "http" | "https" | "kotatsu"))
        .ok_or("This is not a web address")?;
    if let Some((source, url, name)) = kotatsu_link(&link) {
        let parser = state.parser(&source)?;
        let title = Manga {
            title: name,
            ..parser.base().manga_stub(&url)
        };
        return Ok(Js(state.db(|db| db.get_manga(title.id))?.unwrap_or(title)));
    }
    if let Some(known) = state.db(|db| db.manga_by_public_url(link.as_str()))? {
        return Ok(Js(known));
    }
    let ctx = state.ctx.clone();
    let page = link.clone();
    let entry = tauri::async_runtime::spawn_blocking(move || source_of_link(&ctx, &page))
        .await
        .map_err(|e| e.to_string())?
        .ok_or("None of the sources reads this website")?;
    if state.is_on(NO_ADULT)? && entry.info.content_type == ContentType::Hentai {
        return Err("This is an 18+ website, and those are switched off in the settings".into());
    }
    let parser = registry::create(entry.info.name, state.ctx.clone()).map_err(|e| e.to_string())?;
    let manga = resolve_link(parser.as_ref(), &link)
        .await
        .map_err(|e| CmdError::from_source(parser.as_ref(), e))?;
    Ok(Js(manga))
}

#[tauri::command(async)]
pub fn saved_filters(state: State<'_, AppState>, source: String) -> CmdResult<Vec<SavedFilter>> {
    state.db(|db| db.saved_filters(Some(&source)))
}

#[tauri::command(async)]
pub fn save_filter(state: State<'_, AppState>, filter: SavedFilter) -> CmdResult<()> {
    state.db(|db| db.save_filter(&filter))
}

#[tauri::command(async)]
pub fn delete_filter(state: State<'_, AppState>, source: String, name: String) -> CmdResult<()> {
    state.db(|db| db.delete_filter(&source, &name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kotatsu_links_name_the_title() {
        let read = |s: &str| kotatsu_link(&Url::parse(s).unwrap());
        let expected = Some(("MANGADEX".to_owned(), "/title/1".to_owned(), "A B".to_owned()));
        let query = "source=MANGADEX&name=A%20B&url=%2Ftitle%2F1";
        assert_eq!(read(&format!("https://kotatsu.app/manga?{query}")), expected);
        assert_eq!(read(&format!("kotatsu://manga?{query}")), expected);
        assert_eq!(read("https://kotatsu.app/manga?source=X"), None);
        assert_eq!(read(&format!("https://other.test/manga?{query}")), None);
    }
}
