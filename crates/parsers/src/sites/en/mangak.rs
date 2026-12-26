//! MangaK, Comizy and ToonTop, three sites with the same JSON API. Port of `site/mangak/MangaKParser.kt`
//! of kotatsu-parsers-redo and its subclasses.

use std::collections::HashSet;

use crate::parser::PageImage;
use crate::sites::prelude::*;

pub static SOURCES: &[(SourceInfo, &[&str])] = &[
    (SourceInfo::new("MANGAKIO", "MangaKIO", "en"), &["mangak.io"]),
    (SourceInfo::new("COMIZYIO", "Comizy.io", "en"), &["comizy.io"]),
    (
        SourceInfo::new("TOONTOPIO", "ToonTop.io", "en").content_type(ContentType::Hentai),
        &["toontop.io"],
    ),
];

const PAGE_SIZE: usize = 24;
/// The API refuses longer searches (its message claims 200).
const MAX_QUERY_LENGTH: usize = 50;
const TYPES: &[(ContentType, &str)] = &[
    (ContentType::Manga, "manga"),
    (ContentType::Manhwa, "manhwa"),
    (ContentType::Manhua, "manhua"),
];
const DEMOGRAPHICS: &[(Demographic, &str)] = &[
    (Demographic::Shoujo, "shoujo"),
    (Demographic::Seinen, "seinen"),
    (Demographic::Shounen, "shounen"),
    (Demographic::Josei, "josei"),
];
const RATINGS: &[(ContentRating, &str)] = &[
    (ContentRating::Safe, "safe"),
    (ContentRating::Suggestive, "suggestive"),
    (ContentRating::Adult, "erotica,pornographic"),
];

static NOT_IN_SLUG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9\s-]").unwrap());
static CHAPTER_SLUG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^chapter-(\d+)(?:-(\d+))?(?:-|$)").unwrap());
static IMAGE_HOST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^rx\.qvzr[a-z]\.org$").unwrap());

pub struct MangaK {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl MangaK {
    pub fn new(ctx: ParserContext, source: &'static SourceInfo, domains: &'static [&'static str]) -> Self {
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::new(PAGE_SIZE),
            date_format: DateFormat::new("yyyy-MM-dd'T'HH:mm:ss", "en"),
        }
    }

    fn api(&self, path: &str) -> String {
        format!("https://api.{}/{path}", self.domain())
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> String {
        let mut url = self.api(&format!("titles/search?page={page}&limit={PAGE_SIZE}"));
        match filter.query().map(search_query).filter(|q| !q.is_empty()) {
            // Without an order the best match comes first.
            Some(query) => url += &format!("&q={}", url_encoded(&query)),
            None => {
                url += "&sort=";
                url += match order {
                    SortOrder::Popularity => "popular",
                    SortOrder::PopularityToday => "views_today",
                    SortOrder::PopularityWeek => "views_7days",
                    SortOrder::PopularityMonth => "views_30days",
                    SortOrder::Newest => "newest",
                    SortOrder::Rating => "rating",
                    _ => "latest",
                };
            }
        }
        let author = NOT_IN_SLUG
            .replace_all(&filter.author.as_deref().unwrap_or_default().to_lowercase(), "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("-");
        let mut add = |name: &str, values: Vec<&str>| {
            if !values.is_empty() {
                url += &format!("&{name}={}", values.join(","));
            }
        };
        add(
            "author",
            Some(author.as_str())
                .filter(|a| !a.is_empty())
                .into_iter()
                .collect(),
        );
        add("genres", filter.tags.iter().map(|t| t.key.as_str()).collect());
        add(
            "exclude",
            filter.tags_exclude.iter().map(|t| t.key.as_str()).collect(),
        );
        add("type", names(TYPES, &filter.types));
        add("content_rating", names(RATINGS, &filter.content_rating));
        add("demographic", names(DEMOGRAPHICS, &filter.demographics));
        // The API takes one state; both together are every title.
        if filter.states.len() == 1 {
            match filter.states.iter().next() {
                Some(MangaState::Ongoing) => add("status", vec!["ongoing"]),
                Some(MangaState::Finished) => add("status", vec!["completed"]),
                _ => {}
            }
        }
        url
    }

    fn tags(&self, items: Option<&Vec<Value>>) -> OrderedSet<MangaTag> {
        items
            .into_iter()
            .flatten()
            .filter_map(|g| {
                let title = to_title_case(&g.str_or_null("name")?);
                Some(self.base.tag(g.str_or_null("slug")?, title))
            })
            .collect()
    }

    fn parse_manga(&self, jo: &Value) -> Option<Manga> {
        let id = jo.str_or_null("id")?;
        let rating = jo.float_or("rating", 0.0);
        let people = |key| {
            jo.arr(key)
                .into_iter()
                .flatten()
                .filter_map(|a| a.str_or_null("name"))
        };
        Some(Manga {
            alt_titles: people("alt_names").chain(jo.str_or_null("alt_name")).collect(),
            public_url: self.base.absolute_url(&jo.str_or_null("url")?),
            rating: if rating > 0.0 {
                rating / 5.0
            } else {
                RATING_UNKNOWN
            },
            content_rating: match jo.str_or_null("content_rating").as_deref() {
                Some("safe") => Some(ContentRating::Safe),
                Some("suggestive") => Some(ContentRating::Suggestive),
                Some("erotica" | "pornographic") => Some(ContentRating::Adult),
                // Lists only have this; upstream leaves the rating open there.
                _ => jo.bool_or("is_adult", false).then_some(ContentRating::Adult),
            },
            tags: self.tags(jo.arr("genres")),
            state: match jo.str_or_null("status")?.to_lowercase().as_str() {
                "ongoing" => Some(MangaState::Ongoing),
                "completed" => Some(MangaState::Finished),
                "hiatus" => Some(MangaState::Paused),
                "cancelled" => Some(MangaState::Abandoned),
                _ => None,
            },
            authors: people("authors").chain(people("artists")).collect(),
            description: jo.str_or_null("summary"),
            ..self
                .base
                .manga(&id, jo.str_or_null("name")?, jo.str_or_null("cover"))
        })
    }

    /// The API lists the newest first.
    fn parse_chapters(&self, json: &Value) -> Vec<MangaChapter> {
        let mut seen = HashSet::new();
        let mut items: Vec<(String, String, &Value)> = json["data"]
            .arr("chapters")
            .into_iter()
            .flatten()
            .filter_map(|jo| Some((jo.str_or_null("id")?, jo.str_or_null("url")?, jo)))
            .filter(|(id, ..)| seen.insert(id.clone()))
            .collect();
        items.reverse();
        let mut used = HashSet::new();
        items
            .into_iter()
            .enumerate()
            .map(|(index, (id, url, jo))| {
                // The hash is the same for ids that differ in two neighbouring letters in a certain
                // way. The older chapter keeps the usual id then.
                let mut uid = self.base.uid(&id);
                let mut attempt = 0;
                while !used.insert(uid) {
                    uid = self.base.uid(&if attempt == 0 {
                        url.clone()
                    } else {
                        format!("{url}#{attempt}")
                    });
                    attempt += 1;
                }
                let date = jo.str_or_null("updated_at").unwrap_or_default();
                MangaChapter {
                    id: uid,
                    upload_date: self.date_format.parse_safe(Some(substring_before(&date, "."))),
                    ..self
                        .base
                        .chapter(&url, jo.str_or_null("name"), chapter_number(jo, index))
                }
            })
            .collect()
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        let json: Value = serde_json::from_str(&doc.select_first_or_err("script#__NEXT_DATA__")?.data())?;
        let chapter = &json["props"]["pageProps"]["initialChapter"];
        let urls: Vec<String> = ["images", "pages"]
            .iter()
            .flat_map(|key| chapter.arr(key).map(|items| (*key, items)))
            .map(|(_, items)| {
                items
                    .iter()
                    .filter_map(|i| i.as_str().map(str::to_owned).or_else(|| i.str_or_null("url")))
                    .filter(|u| !u.is_empty())
                    .collect::<Vec<_>>()
            })
            .find(|urls| !urls.is_empty())
            .ok_or_else(|| Error::parse("Cannot find chapter pages", doc.url().as_str()))?;
        Ok(urls.into_iter().map(|url| self.base.page(url)).collect())
    }
}

/// Upstream reads `chapter_number`, which is gone; `number` counts entries, so extras shift it. The
/// real number is in the slug ("chapter-10-5" is 10.5).
fn chapter_number(jo: &Value, index: usize) -> f32 {
    let slug = jo.str_or_null("slug").unwrap_or_default();
    CHAPTER_SLUG
        .captures(&slug)
        .and_then(|c| {
            format!("{}.{}", &c[1], c.get(2).map_or("0", |m| m.as_str()))
                .parse()
                .ok()
        })
        .unwrap_or_else(|| jo.float_or("chapter_number", index as f32 + 1.0))
}

fn names<'a, T: PartialEq>(all: &[(T, &'a str)], chosen: &OrderedSet<T>) -> Vec<&'a str> {
    all.iter()
        .filter(|(value, _)| chosen.iter().any(|c| c == value))
        .map(|(_, name)| *name)
        .collect()
}

/// Cuts a long search after the last whole word that fits.
fn search_query(query: &str) -> String {
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
    if query.chars().count() <= MAX_QUERY_LENGTH {
        return query;
    }
    let cut: String = query.chars().take(MAX_QUERY_LENGTH + 1).collect();
    match cut.rsplit_once(' ') {
        Some((words, _)) => words.to_owned(),
        None => cut.chars().take(MAX_QUERY_LENGTH).collect(),
    }
}

/// Other addresses of an image that does not load. Port of `MangaK.intercept`.
fn image_mirrors(url: &str) -> Vec<String> {
    let Ok(parsed) = url::Url::parse(url) else {
        return Vec::new();
    };
    if !parsed.host_str().is_some_and(|host| IMAGE_HOST.is_match(host)) {
        return Vec::new();
    }
    let mut versioned = parsed.clone();
    versioned.set_query(Some("v=1"));
    let mut fallback = parsed;
    let moved = fallback.set_host(Some("rx.rzyn.net")).is_ok();
    std::iter::once(versioned)
        .chain(moved.then_some(fallback))
        .map(String::from)
        .collect()
}

#[async_trait]
impl MangaParser for MangaK {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Newest,
            SortOrder::Rating,
            SortOrder::Popularity,
            SortOrder::PopularityToday,
            SortOrder::PopularityWeek,
            SortOrder::PopularityMonth,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_search_with_filters_supported: true,
            is_multiple_tags_supported: true,
            is_tags_exclusion_supported: true,
            is_author_search_supported: true,
            ..FilterCapabilities::default()
        }
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![self.base.domain_key.clone(), self.base.user_agent_key.clone()]
    }

    /// Only the site's new addresses, `/titles/<id>-<name>`. Upstream asks the API about old ones.
    fn link_url(&self, link: &url::Url) -> Option<String> {
        let mut segments = link.path_segments()?;
        if segments.next()? != "titles" {
            return None;
        }
        non_empty(segments.next().map(|s| substring_before(s, "-").to_owned()))
    }

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let json = self.base.get_json(&self.list_url(page, order, filter)).await?;
        let list: Vec<Manga> = json["data"]
            .arr("items")
            .into_iter()
            .flatten()
            .filter_map(|jo| self.parse_manga(jo))
            .collect();
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let json = self
            .base
            .get_json(&self.api(&format!("titles/{}", manga.url)))
            .await?;
        let title = &json["data"]["title"];
        let details = self
            .parse_manga(title)
            .ok_or_else(|| Error::parse("Title not found", &manga.url))?;
        // `cv` names the version of the list, so that an old copy is not sent.
        let url = self.api(&format!(
            "titles/{}/chapters?cv={}",
            manga.url,
            title.long_or("cv", 0)
        ));
        let chapters = self.base.get_json(&url).await?;
        Ok(Manga {
            id: manga.id,
            url: manga.url.clone(),
            chapters: Some(self.parse_chapters(&chapters)),
            ..details
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(&self.base.get_doc(&chapter.url).await?)
    }

    async fn load_image(&self, url: &str) -> Result<PageImage> {
        let web = self.web_client();
        let mut result = web.get(url).await;
        for mirror in image_mirrors(url) {
            if result.is_ok() {
                break;
            }
            result = web.get(&mirror).await;
        }
        let response = result?;
        Ok(PageImage {
            mime: response
                .content_type()
                .unwrap_or("application/octet-stream")
                .to_owned(),
            bytes: response.body,
        })
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let genres = self.base.get_json(&self.api("genres")).await?;
        // No title of ToonTop has a demographic.
        let demographics = if self.base.source.is_nsfw() {
            &[]
        } else {
            DEMOGRAPHICS
        };
        Ok(FilterOptions {
            available_tags: self.tags(genres["data"].arr("items")),
            // The API rejects the other two states of the site.
            available_states: [MangaState::Ongoing, MangaState::Finished].into_iter().collect(),
            available_content_types: TYPES.iter().map(|(t, _)| *t).collect(),
            available_demographics: demographics.iter().map(|(d, _)| *d).collect(),
            available_content_rating: RATINGS.iter().map(|(r, _)| *r).collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};
    use serde_json::json;

    fn parser() -> MangaK {
        MangaK::new(ctx(), &SOURCES[0].0, SOURCES[0].1)
    }

    #[test]
    fn titles() {
        let m = parser()
            .parse_manga(&json!({ "id": "j8", "url": "/titles/j8-a", "name": "A", "alt_names": [{ "name": "B" }],
                "alt_name": "B", "cover": "https://c.test/a.webp", "status": "Ongoing", "rating": 4, "is_adult": true,
                "genres": [{ "name": "slice of life", "slug": "slice-of-life" }], "authors": [{ "name": "N" }] }))
            .unwrap();
        assert_eq!(
            (m.url.as_str(), m.public_url.as_str()),
            ("j8", "https://mangak.io/titles/j8-a")
        );
        assert_eq!(
            (m.alt_titles.len(), m.rating, m.state),
            (1, 0.8, Some(MangaState::Ongoing))
        );
        assert_eq!(m.content_rating, Some(ContentRating::Adult));
        assert_eq!(m.tags[0].title, "Slice of life");
    }

    #[test]
    fn chapters_are_numbered_by_name_and_have_different_ids() {
        let up = |id: &str, slug: &str| {
            json!({ "id": id, "url": format!("/titles/j8-a/{id}-{slug}"), "name": slug, "slug": slug,
                "updated_at": "2026-09-01T21:13:38.000Z", "number": 199 })
        };
        // These two ids have the same hash.
        let c = parser().parse_chapters(&json!({ "data": { "chapters": [
            up("QDwlnxN2", "chapter-10-5"), up("QDwlnwm2", "chapter-10"), up("x", "notice"), up("x", "notice")] } }));
        let numbers: Vec<_> = c.iter().map(|c| c.number).collect();
        assert_eq!(numbers, [1.0, 10.0, 10.5]);
        assert_ne!(c[1].id, c[2].id);
        assert_eq!(c[2].upload_date, 1_788_297_218_000);
    }

    #[test]
    fn pages_and_mirrors() {
        let page = |chapter: &str| {
            doc(&format!(
                r#"<script id="__NEXT_DATA__" type="application/json">{{"props":{{"pageProps":{{"initialChapter":{chapter}}}}}}}</script>"#
            ))
        };
        let p = parser();
        let images = p
            .parse_pages(&page(r#"{"images":["https://i.test/1.webp"]}"#))
            .unwrap();
        assert_eq!(images[0].url, "https://i.test/1.webp");
        let pages = p
            .parse_pages(&page(
                r#"{"images":[],"pages":[{"url":"https://i.test/2.webp"}]}"#,
            ))
            .unwrap();
        assert_eq!(pages[0].url, "https://i.test/2.webp");
        assert!(p.parse_pages(&page("{}")).is_err());
        assert_eq!(
            image_mirrors("https://rx.qvzra.org/a/1.webp"),
            [
                "https://rx.qvzra.org/a/1.webp?v=1",
                "https://rx.rzyn.net/a/1.webp"
            ]
        );
        assert!(image_mirrors("https://rx.resmk.org/a.webp").is_empty());
    }

    #[test]
    fn addresses() {
        let p = parser();
        let filter = MangaListFilter {
            author: Some("O'Neil Lee".into()),
            types: [ContentType::Manhwa, ContentType::Manga].into_iter().collect(),
            states: [MangaState::Finished].into_iter().collect(),
            ..MangaListFilter::default()
        };
        assert_eq!(
            p.list_url(1, SortOrder::Updated, &filter),
            "https://api.mangak.io/titles/search?page=1&limit=24&sort=latest&author=oneil-lee&type=manga,manhwa&status=completed"
        );
        let long = "word ".repeat(20);
        assert_eq!(search_query(&long).len(), 49);
        assert_eq!(search_query(&"x".repeat(80)).len(), MAX_QUERY_LENGTH);
        let link = url::Url::parse("https://mangak.io/titles/j8-a/Y-chapter-1").unwrap();
        assert_eq!(p.link_url(&link).as_deref(), Some("j8"));
    }
}
