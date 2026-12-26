//! Asura Scans (JSON API). Port of `site/en/AsuraScansParser.kt` of kotatsu-parsers-redo. Chapters that
//! are still sold as early access are left out.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::sites::prelude::*;
use crate::util::bitmap::{self, Bitmap, Rect};

pub static SOURCE: SourceInfo = SourceInfo::new("ASURASCANS", "AsuraComic", "en");

const PAGE_SIZE: usize = 20;
/// Marks the tile order in a page address. It is never sent to the server.
const TILES: &str = "tiles=";
const STATES: &[(MangaState, &str)] = &[
    (MangaState::Ongoing, "ongoing"),
    (MangaState::Finished, "completed"),
    (MangaState::Abandoned, "dropped"),
    (MangaState::Paused, "hiatus"),
];
const TYPES: &[(ContentType, &str)] = &[
    (ContentType::Manga, "manga"),
    (ContentType::Manhwa, "manhwa"),
    (ContentType::Manhua, "manhua"),
];

/// The site adds the same changing token to the name of every series.
static SLUG_TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new("-[0-9a-f]{8}$").unwrap());
static CHAPTER_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"/(?:comics|series)/([^/]+)/chapter/([^/?#]+)").unwrap());

pub struct AsuraScans {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl AsuraScans {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, &["asurascans.com"]),
            paged: PagedState::new(PAGE_SIZE),
            date_format: DateFormat::new("yyyy-MM-dd'T'HH:mm:ss", "en"),
        }
    }

    fn api(&self, path: &str) -> String {
        format!("https://api.{}/api/{path}", self.domain())
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let offset = (page - 1) * PAGE_SIZE as i32;
        let mut url = self.api(&format!("series?offset={offset}&limit={PAGE_SIZE}"));
        if let Some(query) = filter.query() {
            url += &format!("&search={}", url_encoded(query));
        }
        if !filter.tags.is_empty() {
            let keys: Vec<&str> = filter.tags.iter().map(|t| t.key.as_str()).collect();
            url += &format!("&genres={}", keys.join(","));
        }
        let state = one_or_err(&filter.states)?;
        if let Some((_, name)) = STATES.iter().find(|(s, _)| Some(s) == state) {
            url += &format!("&status={name}");
        }
        let kind = one_or_err(&filter.types)?;
        if let Some((_, name)) = TYPES.iter().find(|(t, _)| Some(t) == kind) {
            url += &format!("&type={name}");
        }
        let (by, direction) = match order {
            SortOrder::Rating => ("rating", "desc"),
            SortOrder::Popularity => ("popular", "desc"),
            // By the date the series was added.
            SortOrder::Newest => ("update", "desc"),
            SortOrder::Alphabetical => ("title", "asc"),
            SortOrder::AlphabeticalDesc => ("title", "desc"),
            _ => ("latest", "desc"),
        };
        url += &format!("&sort={by}&order={direction}");
        Ok(url)
    }

    fn tags(&self, items: Option<&Vec<Value>>) -> OrderedSet<MangaTag> {
        items
            .into_iter()
            .flatten()
            .filter_map(|g| Some(self.base.tag(g.str_or_null("slug")?, g.str_or_null("name")?)))
            .collect()
    }

    fn parse_manga(&self, jo: &Value) -> Option<Manga> {
        let url = format!("/comics/{}", jo.str_or_null("slug")?);
        let rating = jo.float_or("rating", 0.0);
        let status = jo.str_or_null("status").unwrap_or_default().to_lowercase();
        Some(Manga {
            alt_titles: jo
                .arr("alt_titles")
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            rating: if rating > 0.0 {
                (rating / 10.0).min(1.0)
            } else {
                RATING_UNKNOWN
            },
            tags: self.tags(jo.arr("genres")),
            authors: ["author", "artist"]
                .iter()
                .filter_map(|key| non_empty(Some(jo.str_or_null(key)?.trim().to_owned())))
                .collect(),
            state: match status.as_str() {
                "axed" => Some(MangaState::Abandoned),
                s => STATES.iter().find(|(_, n)| *n == s).map(|(s, _)| *s),
            },
            description: jo.str_or_null("description"),
            ..self
                .base
                .manga(&url, jo.str_or_null("title")?, jo.str_or_null("cover"))
        })
    }

    /// `now` in milliseconds.
    fn parse_chapters(&self, slug: &str, json: &Value, now: i64) -> Result<Vec<MangaChapter>> {
        let items = json.arr("data").map(Vec::as_slice).unwrap_or_default();
        let date = |jo: &Value, key| self.date_format.parse_safe(jo.str_or_null(key).as_deref());
        map_chapters(items, true, |_, jo| {
            if jo.bool_or("is_premium", false)
                || jo.bool_or("is_locked", false)
                || date(jo, "early_access_until") > now
            {
                return Ok(None);
            }
            let Some(number) = jo.str_or_null("number") else {
                return Ok(None);
            };
            let number = number.strip_suffix(".0").unwrap_or(&number);
            let mut title = format!("Chapter {number}");
            if let Some(name) = jo.str_or_null("title").filter(|t| !t.trim().is_empty()) {
                title += &format!(" - {}", name.trim());
            }
            let url = format!("/comics/{slug}/chapter/{number}");
            let published = date(jo, "published_at");
            Ok(Some(MangaChapter {
                upload_date: if published > 0 {
                    published
                } else {
                    date(jo, "created_at")
                },
                ..self
                    .base
                    .chapter(&url, Some(title), number.parse().unwrap_or(0.0))
            }))
        })
    }

    fn parse_pages(&self, json: &Value) -> Result<Vec<MangaPage>> {
        let data = json.field("data").unwrap_or(json);
        let pages = data["chapter"]
            .arr("pages")
            .map(Vec::as_slice)
            .unwrap_or_default();
        if pages.is_empty() && data.bool_or("is_locked", false) {
            return Err(Error::ContentUnavailable(
                "This chapter is in early access and needs a paid account for now".into(),
            ));
        }
        Ok(pages
            .iter()
            .filter_map(|jo| {
                let url = jo.str_or_null("url")?;
                let tiles: Vec<String> = jo
                    .arr("tiles")
                    .into_iter()
                    .flatten()
                    .map(Value::to_string)
                    .collect();
                if tiles.len() < 2 {
                    return Some(self.base.page(url));
                }
                let (columns, rows) = (jo.int_or("tile_cols", 4), jo.int_or("tile_rows", 5));
                Some(MangaPage {
                    id: self.base.uid(&url),
                    ..self
                        .base
                        .page(format!("{url}#{TILES}{columns}x{rows}:{}", tiles.join(",")))
                })
            })
            .collect())
    }
}

/// Columns, rows, and for every tile of the served image the place where it belongs.
fn parse_tiles(text: &str) -> Option<(u32, u32, Vec<u32>)> {
    let (grid, order) = text.split_once(':')?;
    let (columns, rows) = grid.split_once('x')?;
    let (columns, rows): (u32, u32) = (columns.parse().ok()?, rows.parse().ok()?);
    let count = columns.checked_mul(rows).filter(|n| *n > 0)?;
    let order: Vec<u32> = order.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    order.iter().all(|n| *n < count).then_some((columns, rows, order))
}

fn restore(image: &Bitmap, columns: u32, rows: u32, order: &[u32]) -> Bitmap {
    let (width, height) = (image.width() / columns, image.height() / rows);
    let mut result = Bitmap::new(width * columns, height * rows);
    for (from, to) in (0..).zip(order) {
        let source = Rect::new(from % columns * width, from / columns * height, width, height);
        result.draw(image, source, to % columns * width, to / columns * height);
    }
    result
}

fn series_slug(url: &str) -> Option<&str> {
    let mut segments = url.split(['?', '#']).next()?.split('/');
    segments.find(|s| matches!(*s, "comics" | "series"))?;
    segments.next().filter(|s| !s.is_empty())
}

#[async_trait]
impl MangaParser for AsuraScans {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Rating,
            SortOrder::Updated,
            SortOrder::Popularity,
            SortOrder::Newest,
            SortOrder::AlphabeticalDesc,
            SortOrder::Alphabetical,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
            is_search_supported: true,
            is_search_with_filters_supported: true,
            ..FilterCapabilities::default()
        }
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![self.base.domain_key.clone(), self.base.user_agent_key.clone()]
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        let mut segments = link.path_segments()?;
        if segments.next()? != "comics" {
            return None;
        }
        let slug = SLUG_TOKEN.replace(segments.next()?, "").into_owned();
        (!slug.is_empty()).then(|| format!("/comics/{slug}"))
    }

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let json = self.base.get_json(&self.list_url(page, order, filter)?).await?;
        let list: Vec<Manga> = json
            .arr("data")
            .into_iter()
            .flatten()
            .filter_map(|jo| self.parse_manga(jo))
            .collect();
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let missing = || Error::parse("Series not found", &manga.url);
        let slug = series_slug(&manga.url).ok_or_else(missing)?;
        let json = self.base.get_json(&self.api(&format!("series/{slug}"))).await?;
        // Some series come inside `data`, others do not.
        let series = &json.field("data").unwrap_or(&json)["series"];
        let details = self.parse_manga(series).ok_or_else(missing)?;
        let slug = series.str_or_null("slug").ok_or_else(missing)?;
        let chapters = self
            .base
            .get_json(&self.api(&format!("series/{slug}/chapters")))
            .await?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        Ok(Manga {
            id: manga.id,
            url: manga.url.clone(),
            chapters: Some(self.parse_chapters(&slug, &chapters, now)?),
            ..details
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let found = CHAPTER_URL
            .captures(&chapter.url)
            .ok_or_else(|| Error::parse("Unexpected chapter address", &chapter.url))?;
        let url = self.api(&format!("series/{}/chapters/{}", &found[1], &found[2]));
        self.parse_pages(&self.base.get_json(&url).await?)
    }

    fn redraw_image(&self, url: &str, bytes: &[u8]) -> Result<Option<Vec<u8>>> {
        let Some(tiles) = url.split_once('#').and_then(|(_, f)| f.strip_prefix(TILES)) else {
            return Ok(None);
        };
        let (columns, rows, order) =
            parse_tiles(tiles).ok_or_else(|| Error::Image("unknown tile order".into()))?;
        bitmap::redraw(bytes, |image| Ok(restore(image, columns, rows, &order))).map(Some)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let genres = self.base.get_json(&self.api("genres")).await?;
        Ok(FilterOptions {
            available_tags: self.tags(genres.arr("data")),
            available_states: STATES.iter().map(|(s, _)| *s).collect(),
            available_content_types: TYPES.iter().map(|(t, _)| *t).collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::ctx;
    use crate::util::bitmap::testing::{bands, value_at};
    use serde_json::json;

    #[test]
    fn titles_and_links() {
        let p = AsuraScans::new(ctx());
        let m = p
            .parse_manga(
                &json!({ "slug": "a", "title": "A", "cover": "https://c.test/a.webp", "rating": 8.5,
                "status": "axed", "author": " N ", "artist": "", "alt_titles": ["B"],
                "genres": [{ "id": 1, "name": "Action", "slug": "action" }] }),
            )
            .unwrap();
        assert_eq!((m.url.as_str(), m.rating), ("/comics/a", 0.85));
        assert_eq!((m.state, m.authors.len()), (Some(MangaState::Abandoned), 1));
        let link = url::Url::parse("https://asurascans.com/comics/a-b-6e0e08db/chapter/3").unwrap();
        assert_eq!(p.link_url(&link).as_deref(), Some("/comics/a-b"));
        assert_eq!(series_slug("/series/a-b?x=1"), Some("a-b"));
    }

    #[test]
    fn early_access_is_left_out() {
        let p = AsuraScans::new(ctx());
        let json = json!({ "data": [
            { "number": 4, "is_premium": true },
            { "number": 3, "early_access_until": "2026-12-18T22:22:14.928745Z" },
            { "number": 2.5, "title": "X", "early_access_until": "2026-01-01T00:00:00Z", "published_at": "2025-05-10T15:39:02Z" },
            { "number": 1, "title": "" }] });
        let c = p.parse_chapters("a", &json, 1_780_000_000_000).unwrap();
        let titles: Vec<_> = c.iter().map(|c| c.title.as_deref().unwrap()).collect();
        assert_eq!(titles, ["Chapter 1", "Chapter 2.5 - X"]);
        assert_eq!(
            (c[1].url.as_str(), c[1].upload_date),
            ("/comics/a/chapter/2.5", 1_746_891_542_000)
        );
        assert_eq!(p.parse_chapters("a", &json, i64::MAX).unwrap().len(), 3);
        assert!(
            p.parse_pages(&json!({ "data": { "is_locked": true, "chapter": {} } }))
                .is_err()
        );
    }

    #[test]
    fn tiles_are_put_back() {
        let p = AsuraScans::new(ctx());
        let pages = p
            .parse_pages(&json!({ "data": { "chapter": { "pages": [
                { "url": "https://c.test/1.webp", "tiles": [1, 0], "tile_cols": 1, "tile_rows": 2 },
                { "url": "https://c.test/2.webp" }] } } }))
            .unwrap();
        assert_eq!(pages[0].url, "https://c.test/1.webp#tiles=1x2:1,0");
        assert_eq!(pages[0].id, p.base.uid("https://c.test/1.webp"));
        let shuffled = bands(32, &[(32, 200), (32, 50)]);
        let restored = Bitmap::decode(&p.redraw_image(&pages[0].url, &shuffled).unwrap().unwrap()).unwrap();
        assert_eq!([8, 56].map(|y| value_at(&restored, 16, y)), [50, 200]);
        assert!(p.redraw_image(&pages[1].url, &shuffled).unwrap().is_none());
        assert!(
            p.redraw_image("https://c.test/1.webp#tiles=1x2:0,2", &shuffled)
                .is_err()
        );
    }
}
