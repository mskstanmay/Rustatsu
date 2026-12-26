//! MagusToon. Upstream's `site/iken/en/MagusToon.kt` stopped working when the website moved
//! from the Iken platform to one of its own. This reads the JSON API of the new website
//! (December 2026); names, address and title urls are the ones upstream uses.

use crate::sites::prelude::*;
use crate::util::chapters::map_chapters;

pub static SOURCE: SourceInfo = SourceInfo::new("MAGUSMANGA", "MagusToon", "en");

const PAGE_SIZE: usize = 20;
/// The most chapters the API sends at once.
const CHAPTERS_PER_PAGE: usize = 100;

const STATES: &[(MangaState, &str)] = &[
    (MangaState::Ongoing, "ONGOING"),
    (MangaState::Finished, "COMPLETED"),
    (MangaState::Abandoned, "DROPPED"),
    (MangaState::Paused, "HIATUS"),
    (MangaState::Upcoming, "COMING_SOON"),
];

const TYPES: &[(ContentType, &str)] = &[
    (ContentType::Manga, "MANGA"),
    (ContentType::Manhua, "MANHUA"),
    (ContentType::Manhwa, "MANHWA"),
];

pub struct MagusManga {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl MagusManga {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, &["magustoon.org"]),
            paged: PagedState::new(PAGE_SIZE),
            date_format: DateFormat::new("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", "en"),
        }
    }

    fn api(&self, path: &str) -> String {
        format!("https://api.{}/api/v1/series{path}", self.domain())
    }

    /// `/series/<slug>` or `/series/<slug>/<chapter>` as an API address.
    fn api_for(&self, url: &str) -> String {
        let mut parts = url.trim_start_matches("/series").split('/').skip(1);
        let series = parts.next().unwrap_or_default();
        match parts.next() {
            Some(chapter) => self.api(&format!("/{series}/chapters/{chapter}")),
            None => self.api(&format!("/{series}")),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        if let Some(query) = filter.query() {
            return Ok(self.api(&format!(
                "/search?q={}&page={page}&perPage={PAGE_SIZE}",
                url_encoded(query)
            )));
        }
        let (sort, direction) = match order {
            SortOrder::Popularity => ("popular", "desc"),
            SortOrder::Newest => ("newest", "desc"),
            SortOrder::Alphabetical => ("alphabetical", "asc"),
            SortOrder::AlphabeticalDesc => ("alphabetical", "desc"),
            _ => ("latest", "desc"),
        };
        let mut url = self.api(&format!(
            "?page={page}&perPage={PAGE_SIZE}&sort={sort}&order={direction}"
        ));
        if !filter.tags.is_empty() {
            let tags: Vec<_> = filter.tags.iter().map(|t| url_encoded(&t.key)).collect();
            url += &format!("&genres={}", tags.join(","));
        }
        if let Some((_, name)) =
            one_or_err(&filter.states)?.and_then(|state| STATES.iter().find(|(s, _)| s == state))
        {
            url += &format!("&status={name}");
        }
        if let Some((_, name)) =
            one_or_err(&filter.types)?.and_then(|kind| TYPES.iter().find(|(t, _)| t == kind))
        {
            url += &format!("&type={name}");
        }
        Ok(url)
    }

    fn tags(&self, items: Option<&Vec<Value>>) -> OrderedSet<MangaTag> {
        items
            .into_iter()
            .flatten()
            .filter_map(|jo| Some(self.base.tag(jo.str_or_null("slug")?, jo.str_or_null("name")?)))
            .collect()
    }

    fn parse_manga(&self, jo: &Value) -> Option<Manga> {
        let status = jo.str_or_null("status").unwrap_or_default();
        Some(Manga {
            tags: self.tags(jo.arr("genres")),
            // Stars, 1 to 5.
            rating: match jo["avgRating"].as_f64().or(jo["stats"]["averageRating"].as_f64()) {
                Some(stars) if stars > 0.0 => (stars / 5.0) as f32,
                _ => RATING_UNKNOWN,
            },
            state: match status.as_str() {
                "CANCELLED" => Some(MangaState::Abandoned),
                s => STATES.iter().find(|(_, name)| *name == s).map(|(s, _)| *s),
            },
            alt_titles: jo
                .str_or_null("alternativeTitles")
                .unwrap_or_default()
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
            ..self.base.manga(
                &format!("/series/{}", jo.str_or_null("slug")?),
                jo.str_or_null("title")?.trim(),
                jo.str_or_null("cover"),
            )
        })
    }

    /// Text novels are left out: their chapters have no images.
    fn parse_list(&self, json: &Value) -> Vec<Manga> {
        json.arr("data")
            .into_iter()
            .flatten()
            .filter(|jo| jo["type"] != "NOVEL")
            .filter_map(|jo| self.parse_manga(jo))
            .collect()
    }

    fn parse_details(&self, manga: &Manga, json: &Value, chapters: Vec<MangaChapter>) -> Result<Manga> {
        let fresh = self
            .parse_manga(json)
            .ok_or_else(|| Error::parse("Title not found", &manga.url))?;
        Ok(Manga {
            description: json.str_or_null("description"),
            authors: ["author", "artist"]
                .iter()
                .filter_map(|key| json.str_or_null(key))
                .collect(),
            chapters: Some(chapters),
            id: manga.id,
            url: manga.url.clone(),
            public_url: manga.public_url.clone(),
            ..fresh
        })
    }

    /// `items` come newest first. Chapters that have to be bought are listed like on the
    /// website; opening one says so.
    fn parse_chapters(&self, manga_url: &str, items: &[Value]) -> Result<Vec<MangaChapter>> {
        map_chapters(items, true, |_, jo| {
            Ok(jo.str_or_null("slug").map(|slug| MangaChapter {
                upload_date: self
                    .date_format
                    .parse_safe(jo.str_or_null("createdAt").as_deref()),
                ..self.base.chapter(
                    &format!("{manga_url}/{slug}"),
                    jo.str_or_null("title").filter(|t| !t.is_empty()),
                    jo.float_or("number", 0.0),
                )
            }))
        })
    }

    fn parse_pages(&self, json: &Value) -> Result<Vec<MangaPage>> {
        if json.bool_or("requiresPurchase", false) {
            return Err(Error::ContentUnavailable("Need to unlock chapter!".into()));
        }
        Ok(json
            .arr("images")
            .into_iter()
            .flatten()
            .filter_map(|jo| Some(self.base.page(jo.str_or_null("url")?)))
            .collect())
    }
}

#[async_trait]
impl MangaParser for MagusManga {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Popularity,
            SortOrder::Newest,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_multiple_tags_supported: true,
            ..FilterCapabilities::default()
        }
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![self.base.domain_key.clone(), self.base.user_agent_key.clone()]
    }

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let mut page = paginator.page_for(offset);
        loop {
            let json = self.base.get_json(&self.list_url(page, order, filter)?).await?;
            let list = self.parse_list(&json);
            // A page with nothing but novels is not the end of the list.
            if list.is_empty() && json["next"].is_i64() {
                page += 1;
                continue;
            }
            paginator.on_list_received(offset, page, list.len());
            return Ok(list);
        }
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let url = self.api_for(&manga.url);
        let details = self.base.get_json(&url).await?;
        let mut items = Vec::new();
        let mut page = Some(1);
        while let Some(number) = page {
            let mut json = self
                .base
                .get_json(&format!(
                    "{url}/chapters?page={number}&perPage={CHAPTERS_PER_PAGE}&sort=desc"
                ))
                .await?;
            if let Value::Array(list) = json["data"].take() {
                items.extend(list);
            }
            page = json["next"].as_i64().filter(|next| *next > number);
        }
        self.parse_details(manga, &details, self.parse_chapters(&manga.url, &items)?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(&self.base.get_json(&self.api_for(&chapter.url)).await?)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let genres = self.base.get_json(&self.api("/genres")).await?;
        Ok(FilterOptions {
            available_tags: self.tags(genres.as_array()),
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
    use serde_json::json;

    #[test]
    fn list_details_and_chapters() {
        let p = MagusManga::new(ctx());
        let item = json!({ "id": 1, "slug": "a-b", "title": " A ", "alternativeTitles": "B\n", "cover": "https://m.test/a.webp",
            "type": "MANHWA", "status": "HIATUS", "avgRating": 4.5 });
        let list =
            p.parse_list(&json!({ "data": [item, { "slug": "n", "title": "N [Novel]", "type": "NOVEL" }] }));
        assert_eq!(list.len(), 1);
        let a = &list[0];
        assert_eq!(
            (a.title.as_str(), a.url.as_str(), a.rating, a.state),
            ("A", "/series/a-b", 0.9, Some(MangaState::Paused))
        );
        let chapters = p
            .parse_chapters(
                &a.url,
                &[
                    json!({ "slug": "chapter-2", "number": 2, "title": "", "createdAt": "2024-01-02T00:00:00.000Z" }),
                    json!({ "slug": "chapter-1", "number": 1, "title": "Start", "createdAt": null }),
                ],
            )
            .unwrap();
        assert_eq!(
            (
                chapters[1].url.as_str(),
                chapters[1].title.as_deref(),
                chapters[1].upload_date
            ),
            ("/series/a-b/chapter-2", None, 1_704_153_600_000)
        );
        assert_eq!(chapters[0].title.as_deref(), Some("Start"));
        let details = p
            .parse_details(
                a,
                &json!({ "slug": "a-b", "title": "A", "status": "ONGOING", "author": "X", "artist": null,
                    "genres": [{ "id": 6, "name": "Drama", "slug": "drama" }], "stats": { "averageRating": 5 } }),
                chapters,
            )
            .unwrap();
        assert_eq!((details.tags[0].key.as_str(), details.rating), ("drama", 1.0));
        assert_eq!((details.authors.len(), details.id), (1, a.id));
    }

    #[test]
    fn pages_and_addresses() {
        let p = MagusManga::new(ctx());
        assert_eq!(
            p.api_for("/series/a-b/chapter-2"),
            "https://api.magustoon.org/api/v1/series/a-b/chapters/chapter-2"
        );
        let pages = p
            .parse_pages(
                &json!({ "requiresPurchase": false, "images": [{ "url": "https://m.test/1.webp" }] }),
            )
            .unwrap();
        assert_eq!(pages.len(), 1);
        let locked = p.parse_pages(&json!({ "requiresPurchase": true, "images": [] }));
        assert!(matches!(locked, Err(Error::ContentUnavailable(_))));
        let filter = MangaListFilter {
            tags: [p.base.tag("drama", ""), p.base.tag("shoujo", "")]
                .into_iter()
                .collect(),
            states: [MangaState::Finished].into_iter().collect(),
            types: [ContentType::Manhwa].into_iter().collect(),
            ..MangaListFilter::default()
        };
        assert_eq!(
            p.list_url(2, SortOrder::Popularity, &filter).unwrap(),
            "https://api.magustoon.org/api/v1/series?page=2&perPage=20&sort=popular&order=desc&genres=drama,shoujo&status=COMPLETED&type=MANHWA"
        );
    }
}
