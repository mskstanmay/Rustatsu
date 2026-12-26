//! MangaDex (JSON API). Port of `site/all/MangaDexParser.kt`.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use futures::{StreamExt, TryStreamExt};
use indexmap::IndexMap;
use rustatsu_model::{
    ContentRating, Demographic, FilterCapabilities, FilterOptions, Locale, Manga, MangaChapter,
    MangaListFilter, MangaPage, MangaState, MangaTag, OrderedSet, RATING_UNKNOWN, SortOrder, SourceInfo,
};
use serde_json::{Map, Value};

use crate::base::ParserBase;
use crate::config::ConfigKey;
use crate::context::ParserContext;
use crate::parser::MangaParser;
use crate::util::chapters::ChaptersBuilder;
use crate::util::html::Document;
use crate::util::json::JsonExt;
use crate::util::locale::native_display_name;
use crate::util::to_title_case;
use crate::util::url::url_encoded;
use crate::{Error, Result};

pub static SOURCE: SourceInfo = SourceInfo::new("MANGADEX", "MangaDex", "");

const DOMAINS: &[&str] = &["mangadex.org"];
const PAGE_SIZE: usize = 20;
const CHAPTERS_FIRST_PAGE_SIZE: usize = 120;
const CHAPTERS_MAX_PAGE_SIZE: usize = 500;
const CHAPTERS_PARALLELISM: usize = 3;
const CHAPTERS_MAX_COUNT: usize = 10_000; // API quirk, see upstream
const LOCALE_FALLBACK: &str = "en";
const SERVER_DATA: &str = "data";
const SERVER_DATA_SAVER: &str = "data-saver";
const ALL_CONTENT_RATINGS: &str =
    "&contentRating[]=safe&contentRating[]=suggestive&contentRating[]=erotica&contentRating[]=pornographic";

const SORT_ORDERS: &[SortOrder] = &[
    SortOrder::Updated,
    SortOrder::UpdatedAsc,
    SortOrder::Popularity,
    SortOrder::PopularityAsc,
    SortOrder::Rating,
    SortOrder::RatingAsc,
    SortOrder::Newest,
    SortOrder::NewestAsc,
    SortOrder::Alphabetical,
    SortOrder::AlphabeticalDesc,
    SortOrder::Added,
    SortOrder::AddedAsc,
    SortOrder::Relevance,
];

pub struct MangaDex {
    base: ParserBase,
    preferred_server_key: ConfigKey,
}

impl MangaDex {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            preferred_server_key: ConfigKey::PreferredImageServer {
                presets: &[
                    (Some(SERVER_DATA), "Original quality"),
                    (Some(SERVER_DATA_SAVER), "Compressed quality"),
                ],
                default: Some(SERVER_DATA),
            },
        }
    }

    fn api(&self) -> String {
        format!("https://api.{}", self.domain())
    }

    async fn get_json(&self, url: &str) -> Result<Value> {
        Ok(self.base.web().get(url).await?.json()?)
    }

    async fn details_by_id(&self, manga_id: &str) -> Result<Manga> {
        let url = format!(
            "{}/manga/{manga_id}?includes[]=artist&includes[]=author&includes[]=cover_art",
            self.api()
        );
        let (json, feed) = futures::try_join!(self.get_json(&url), self.load_chapters(manga_id))?;
        let data = json
            .get("data")
            .ok_or_else(|| Error::parse("missing data", &url))?;
        let chapters = self.map_chapters(&feed);
        self.parse_manga(data, Some(chapters), &url)
    }

    // ---- chapters ----

    async fn load_chapters(&self, manga_id: &str) -> Result<Vec<Value>> {
        let first = self
            .load_chapters_page(manga_id, 0, CHAPTERS_FIRST_PAGE_SIZE)
            .await?;
        if first.data.len() >= first.total {
            return Ok(first.data);
        }
        let left = first
            .total
            .min(CHAPTERS_MAX_COUNT)
            .saturating_sub(first.data.len());
        let pages = left.div_ceil(CHAPTERS_MAX_PAGE_SIZE);
        let offset0 = first.data.len();
        let tail: Vec<ChaptersPage> = futures::stream::iter(0..pages)
            .map(|page| {
                self.load_chapters_page(
                    manga_id,
                    page * CHAPTERS_MAX_PAGE_SIZE + offset0,
                    CHAPTERS_MAX_PAGE_SIZE,
                )
            })
            .buffered(CHAPTERS_PARALLELISM)
            .try_collect()
            .await?;
        let mut result = first.data;
        result.extend(tail.into_iter().flat_map(|p| p.data));
        Ok(result)
    }

    async fn load_chapters_page(&self, manga_id: &str, offset: usize, limit: usize) -> Result<ChaptersPage> {
        let limit = if offset >= CHAPTERS_MAX_COUNT {
            return Ok(ChaptersPage {
                data: Vec::new(),
                total: CHAPTERS_MAX_COUNT,
            });
        } else if offset + limit > CHAPTERS_MAX_COUNT {
            CHAPTERS_MAX_COUNT - offset
        } else {
            limit
        };
        let url = format!(
            "{}/manga/{manga_id}/feed?limit={limit}&includes[]=scanlation_group&order[volume]=asc\
             &order[chapter]=asc&offset={offset}{ALL_CONTENT_RATINGS}",
            self.api()
        );
        let json = self.get_json(&url).await?;
        if json.str_or_null("result").as_deref() == Some("ok") {
            Ok(ChaptersPage {
                data: json.arr("data").cloned().unwrap_or_default(),
                total: json.long_or("total", 0).max(0) as usize,
            })
        } else {
            let detail = json
                .arr("errors")
                .into_iter()
                .flatten()
                .filter_map(|e| e.str_or_null("detail"))
                .collect::<Vec<_>>()
                .join("\n");
            Err(Error::parse(detail, url))
        }
    }

    fn map_chapters(&self, list: &[Value]) -> Vec<MangaChapter> {
        let mut builder = ChaptersBuilder::with_capacity(list.len());
        // branch -> (volume, chapter number bits) already used in that branch
        let mut branched: HashMap<Option<String>, HashSet<(i32, u32)>> = HashMap::new();
        for jo in list {
            let Some(id) = jo.str_or_null("id") else { continue };
            let Some(attrs) = jo.obj("attributes") else {
                continue;
            };
            if !attrs.is_null_at("externalUrl") {
                continue;
            }
            let number = attrs.float_or("chapter", 0.0);
            let volume = attrs.int_or("volume", 0);
            let lc = attrs
                .str_or_null("translatedLanguage")
                .map(|l| native_display_name(&l));
            let relations = associate_by_type(jo);
            let team = relations
                .get("scanlation_group")
                .and_then(|v| v.first())
                .and_then(|g| g.obj("attributes"))
                .and_then(|a| a.str_or_null("name"));
            // Same naming as upstream: "<lang>", then "<lang> (1)", "<lang> (2)", ...
            // for duplicate (volume, number) pairs. Upstream skips a null first
            // candidate, so chapters without a language start at "null (1)".
            let key = (volume, number.to_bits());
            let branch = (0..list.len().max(1)).find_map(|i| {
                let candidate = if i == 0 {
                    lc.clone()?
                } else {
                    format!("{} ({i})", lc.as_deref().unwrap_or("null"))
                };
                let candidate = Some(candidate);
                let taken = branched.get(&candidate).is_some_and(|used| used.contains(&key));
                (!taken).then_some(candidate)
            });
            let Some(branch) = branch else { continue };
            let chapter = MangaChapter {
                id: self.base.uid(&id),
                title: attrs.str_or_null("title"),
                number,
                volume,
                url: id,
                scanlator: team,
                upload_date: attrs.str_or_null("publishAt").as_deref().map_or(0, parse_date),
                branch: branch.clone(),
                source: SOURCE.name.to_owned(),
            };
            if builder.add(Some(chapter)) {
                branched.entry(branch).or_default().insert(key);
            }
        }
        builder.into_vec()
    }

    // ---- manga ----

    fn parse_manga(&self, jo: &Value, chapters: Option<Vec<MangaChapter>>, url: &str) -> Result<Manga> {
        let domain = self.domain();
        let id = jo
            .str_or_null("id")
            .ok_or_else(|| Error::parse("manga without id", url))?;
        let attrs = jo
            .obj("attributes")
            .ok_or_else(|| Error::parse("manga without attributes", url))?;
        let relations = associate_by_type(jo);
        let cover = relations
            .get("cover_art")
            .and_then(|v| v.first())
            .and_then(|c| c.obj("attributes"))
            .and_then(|a| a.str_or_null("fileName"))
            .map(|file| format!("https://uploads.{domain}/covers/{id}/{file}"));
        let authors: OrderedSet<String> = relations
            .get("author")
            .or_else(|| relations.get("artist"))
            .into_iter()
            .flatten()
            .filter_map(|r| r.obj("attributes").and_then(|a| a.str_or_null("name")))
            .collect();
        let title = attrs
            .obj("title")
            .and_then(|t| self.select_by_locale(t))
            .ok_or_else(|| Error::parse("Title should not be null", url))?;
        let alt_titles: OrderedSet<String> = attrs
            .arr("altTitles")
            .map(|a| flatten(a))
            .and_then(|m| self.select_by_locale(&m))
            .into_iter()
            .collect();
        let tags: OrderedSet<MangaTag> = attrs
            .arr("tags")
            .into_iter()
            .flatten()
            .filter_map(|tag| {
                Some(MangaTag {
                    title: to_title_case(&first_string_value(tag.obj("attributes")?.obj("name")?)?),
                    key: tag.str_or_null("id")?,
                    source: SOURCE.name.to_owned(),
                })
            })
            .collect();
        Ok(Manga {
            id: self.base.uid(&id),
            title,
            alt_titles,
            public_url: format!("https://{domain}/title/{id}"),
            rating: RATING_UNKNOWN,
            content_rating: match attrs.str_or_null("contentRating").as_deref() {
                Some("pornographic") => Some(ContentRating::Adult),
                Some("erotica" | "suggestive") => Some(ContentRating::Suggestive),
                Some("safe") => Some(ContentRating::Safe),
                _ => None,
            },
            cover_url: cover.as_ref().map(|c| format!("{c}.256.jpg")),
            large_cover_url: cover,
            description: attrs.obj("description").and_then(|d| self.select_by_locale(d)),
            tags,
            state: match attrs.str_or_null("status").as_deref() {
                Some("ongoing") => Some(MangaState::Ongoing),
                Some("completed") => Some(MangaState::Finished),
                Some("hiatus") => Some(MangaState::Paused),
                Some("cancelled") => Some(MangaState::Abandoned),
                _ => None,
            },
            authors,
            chapters,
            url: id,
            source: SOURCE.name.to_owned(),
        })
    }

    /// Port of `selectByLocale`: preferred languages, then English, then anything.
    fn select_by_locale(&self, obj: &Map<String, Value>) -> Option<String> {
        for locale in &self.base.ctx.preferred_locales {
            if let Some(v) = obj
                .str_or_null(locale.language())
                .or_else(|| obj.str_or_null(locale.tag()))
            {
                return Some(v);
            }
        }
        obj.str_or_null(LOCALE_FALLBACK)
            .or_else(|| first_string_value(obj).filter(|s| !s.is_empty()))
    }

    // ---- filter options ----

    async fn fetch_available_tags(&self) -> Result<OrderedSet<MangaTag>> {
        let json = self.get_json(&format!("{}/manga/tag", self.api())).await?;
        Ok(json
            .arr("data")
            .into_iter()
            .flatten()
            .filter_map(|jo| {
                Some(MangaTag {
                    title: to_title_case(&first_string_value(jo.obj("attributes")?.obj("name")?)?),
                    key: jo.str_or_null("id")?,
                    source: SOURCE.name.to_owned(),
                })
            })
            .collect())
    }

    async fn fetch_available_locales(&self) -> Result<OrderedSet<Locale>> {
        let response = self
            .base
            .web()
            .get(&format!("https://{}/", self.domain()))
            .await?;
        let doc = Document::from_response(&response);
        Ok(doc
            .select(r#"head meta[property="og:locale:alternate"]"#)
            .into_iter()
            .filter_map(|meta| meta.attr_or_null("content"))
            .map(Locale::new)
            .collect())
    }
}

struct ChaptersPage {
    data: Vec<Value>,
    total: usize,
}

/// `relationships` grouped by their `type`, in order.
fn associate_by_type(jo: &Value) -> IndexMap<String, Vec<&Value>> {
    let mut out: IndexMap<String, Vec<&Value>> = IndexMap::new();
    for item in jo.arr("relationships").into_iter().flatten() {
        if let Some(t) = item.str_or_null("type") {
            out.entry(t).or_default().push(item);
        }
    }
    out
}

/// Port of the private `JSONArray.flatten()`: merges an array of objects.
fn flatten(array: &[Value]) -> Map<String, Value> {
    let mut out = Map::new();
    for item in array {
        if let Some(obj) = item.as_object() {
            for (k, v) in obj {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

fn first_string_value(obj: &Map<String, Value>) -> Option<String> {
    obj.values().next().map(|v| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    })
}

/// `2022-01-02T00:27:11+00:00` to epoch millis, 0 on failure (port of `parseSafe`).
///
/// Upstream parses with a `SimpleDateFormat` in the JVM's default time zone, which
/// is a bug; this parses the offset correctly. Run the oracle with
/// `-Duser.timezone=UTC` when diffing upload dates.
fn parse_date(s: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(s).map_or(0, |d| d.timestamp_millis())
}

/// Port of `toQueryParam` for languages: `in` is MangaDex's `id`.
fn lang_param(locale: &Locale) -> &str {
    match locale.language() {
        "in" => "id",
        other => other,
    }
}

fn sort_param(order: SortOrder) -> &'static str {
    match order {
        SortOrder::Updated => "[latestUploadedChapter]=desc",
        SortOrder::UpdatedAsc => "[latestUploadedChapter]=asc",
        SortOrder::Rating => "[rating]=desc",
        SortOrder::RatingAsc => "[rating]=asc",
        SortOrder::Alphabetical => "[title]=asc",
        SortOrder::AlphabeticalDesc => "[title]=desc",
        SortOrder::Newest => "[year]=desc",
        SortOrder::NewestAsc => "[year]=asc",
        SortOrder::Popularity => "[followedCount]=desc",
        SortOrder::PopularityAsc => "[followedCount]=asc",
        SortOrder::Added => "[createdAt]=desc",
        SortOrder::AddedAsc => "[createdAt]=asc",
        SortOrder::Relevance => "&order[relevance]=desc",
        _ => "[latestUploadedChapter]=desc",
    }
}

#[async_trait]
impl MangaParser for MangaDex {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        SORT_ORDERS
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
            is_tags_exclusion_supported: true,
            is_search_supported: true,
            is_search_with_filters_supported: true,
            is_year_supported: true,
            is_year_range_supported: false,
            is_original_locale_supported: true,
            is_author_search_supported: true,
        }
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![
            self.base.domain_key.clone(),
            self.base.user_agent_key.clone(),
            self.preferred_server_key.clone(),
        ]
    }

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let mut url = format!(
            "{}/manga?limit={PAGE_SIZE}&offset={offset}&includes[]=cover_art&includes[]=author\
             &includes[]=artist&includedTagsMode=AND&excludedTagsMode=OR",
            self.api()
        );
        if let Some(q) = filter.query() {
            url += &format!("&title={}", url_encoded(q));
        }
        for tag in &filter.tags {
            url += &format!("&includedTags[]={}", tag.key);
        }
        for tag in &filter.tags_exclude {
            url += &format!("&excludedTags[]={}", tag.key);
        }
        for state in &filter.states {
            let value = match state {
                MangaState::Ongoing => "ongoing",
                MangaState::Finished => "completed",
                MangaState::Abandoned => "cancelled",
                MangaState::Paused => "hiatus",
                _ => continue,
            };
            url += &format!("&status[]={value}");
        }
        for rating in &filter.content_rating {
            url += match rating {
                ContentRating::Safe => "&contentRating[]=safe",
                ContentRating::Suggestive => "&contentRating[]=suggestive&contentRating[]=erotica",
                ContentRating::Adult => "&contentRating[]=pornographic",
            };
        }
        if filter.content_rating.is_empty() {
            url += ALL_CONTENT_RATINGS;
        }
        for demographic in &filter.demographics {
            let value = match demographic {
                Demographic::Shounen => "shounen",
                Demographic::Shoujo => "shoujo",
                Demographic::Seinen => "seinen",
                Demographic::Josei => "josei",
                Demographic::None => "none",
                Demographic::Kodomo => continue,
            };
            url += &format!("&publicationDemographic[]={value}");
        }
        if let Some(locale) = &filter.original_locale {
            url += &format!("&originalLanguage[]={}", lang_param(locale));
        }
        if let Some(locale) = &filter.locale {
            url += &format!("&availableTranslatedLanguage[]={}", lang_param(locale));
        }
        if filter.year != rustatsu_model::YEAR_UNKNOWN {
            url += &format!("&year={}", filter.year);
        }
        if let Some(author) = filter.author.as_deref().filter(|a| !a.is_empty()) {
            url += &format!("&authors[]={}", url_encoded(author));
        }
        url += "&order";
        url += sort_param(order);

        let json = self.get_json(&url).await?;
        json.arr("data")
            .into_iter()
            .flatten()
            .map(|jo| self.parse_manga(jo, None, &url))
            .collect()
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        let is_id = |s: &str| s.len() >= 10 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        link.path_segments()?.find(|s| is_id(s)).map(str::to_owned)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let id = manga.url.strip_prefix('/').unwrap_or(&manga.url);
        self.details_by_id(id).await
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let url = format!("{}/at-home/server/{}?forcePort443=false", self.api(), chapter.url);
        let json = self.get_json(&url).await?;
        let ch = json
            .obj("chapter")
            .ok_or_else(|| Error::parse("missing chapter", &url))?;
        let server = self
            .base
            .config()
            .get(&self.preferred_server_key)
            .unwrap_or_else(|| SERVER_DATA.to_owned());
        let pages = ch
            .arr(if server == SERVER_DATA_SAVER {
                "dataSaver"
            } else {
                "data"
            })
            .cloned()
            .unwrap_or_default();
        let base_url = json
            .str_or_null("baseUrl")
            .ok_or_else(|| Error::parse("missing baseUrl", &url))?;
        let hash = ch
            .str_or_null("hash")
            .ok_or_else(|| Error::parse("missing hash", &url))?;
        let prefix = format!("{base_url}/{server}/{hash}/");
        Ok(pages
            .iter()
            .filter_map(Value::as_str)
            .map(|file| {
                let url = format!("{prefix}{file}");
                MangaPage {
                    id: self.base.uid(&url),
                    url,
                    preview: None,
                    source: SOURCE.name.to_owned(),
                }
            })
            .collect())
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let (tags, locales) =
            futures::try_join!(self.fetch_available_tags(), self.fetch_available_locales())?;
        Ok(FilterOptions {
            available_tags: tags,
            available_states: [
                MangaState::Ongoing,
                MangaState::Finished,
                MangaState::Paused,
                MangaState::Abandoned,
            ]
            .into_iter()
            .collect(),
            available_content_rating: ContentRating::ALL.iter().copied().collect(),
            available_demographics: [
                Demographic::Shounen,
                Demographic::Shoujo,
                Demographic::Seinen,
                Demographic::Josei,
                Demographic::None,
            ]
            .into_iter()
            .collect(),
            available_locales: locales,
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parser() -> MangaDex {
        MangaDex::new(ParserContext::new(rustatsu_net::HttpClient::new().unwrap()))
    }

    #[test]
    fn parses_manga_json() {
        let jo = json!({
            "id": "abc-123",
            "attributes": {
                "title": {"ja-ro": "Wanpisu", "en": "One Piece"},
                "altTitles": [{"ja": "ワンピース"}, {"en": "OP"}],
                "description": {"en": "Pirates."},
                "contentRating": "safe",
                "status": "ongoing",
                "tags": [{"id": "t1", "attributes": {"name": {"en": "action"}}}]
            },
            "relationships": [
                {"type": "author", "attributes": {"name": "Oda"}},
                {"type": "cover_art", "attributes": {"fileName": "c.jpg"}}
            ]
        });
        let m = parser().parse_manga(&jo, None, "test").unwrap();
        assert_eq!(m.title, "One Piece");
        assert_eq!(m.alt_titles.first().map(String::as_str), Some("OP"));
        assert_eq!(m.id, rustatsu_model::generate_uid("MANGADEX", "abc-123"));
        assert_eq!(
            m.cover_url.as_deref(),
            Some("https://uploads.mangadex.org/covers/abc-123/c.jpg.256.jpg")
        );
        assert_eq!(m.state, Some(MangaState::Ongoing));
        assert_eq!(m.tags.first().unwrap().title, "Action");
        assert!(m.authors.contains("Oda"));
    }

    #[test]
    fn duplicate_chapters_get_numbered_branches() {
        let ch = |id: &str, lang: &str| {
            json!({"id": id, "attributes": {"chapter": "1", "volume": null, "translatedLanguage": lang,
                   "publishAt": "2022-01-02T00:27:11+00:00", "externalUrl": null}, "relationships": []})
        };
        let list = vec![ch("a", "en"), ch("b", "en"), ch("c", "pt-br"), ch("d", "en")];
        let chapters = parser().map_chapters(&list);
        let branches: Vec<_> = chapters.iter().map(|c| c.branch.clone().unwrap()).collect();
        assert_eq!(
            branches,
            ["English", "English (1)", "Português (Brasil)", "English (2)"]
        );
        assert_eq!(chapters[0].upload_date, 1_641_083_231_000);
    }
}
