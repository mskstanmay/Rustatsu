//! HoneyManga (JSON API). Port of `site/uk/HoneyMangaParser.kt`.

use futures::lock::Mutex;
use serde_json::json;

use crate::sites::prelude::*;
use crate::util::to_title_case_locale;

pub static SOURCE: SourceInfo = SourceInfo::new("HONEYMANGA", "HoneyManga", "uk");

const DOMAINS: &[&str] = &["honey-manga.com.ua"];
const PAGE_SIZE: usize = 20;
const IMAGE_BASEURL_FALLBACK: &str = "https://hmvolumestorage.b-cdn.net/public-resources";

pub struct HoneyManga {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
    image_storage: Mutex<Option<String>>,
}

impl HoneyManga {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(PAGE_SIZE),
            date_format: DateFormat::new("yyyy-MM-dd'T'HH:mm:ss", "en"),
            image_storage: Mutex::new(None),
        }
    }

    fn api(&self) -> String {
        format!("https://data.api.{}", self.domain())
    }

    async fn post(&self, path: &str, body: &Value) -> Result<Value> {
        let url = format!("{}{path}", self.api());
        Ok(self.base.web().post_json(&url, body, None).await?.json()?)
    }

    /// The CDN address is a constant in the site's `_app-*.js` bundle.
    async fn image_base_url(&self) -> String {
        let mut cache = self.image_storage.lock().await;
        if let Some(url) = cache.as_ref() {
            return url.clone();
        }
        match self.fetch_image_base_url().await {
            Ok(url) => cache.insert(url).clone(),
            Err(e) => {
                tracing::debug!("image base URL not found, using the default: {e}");
                IMAGE_BASEURL_FALLBACK.to_owned()
            }
        }
    }

    async fn fetch_image_base_url(&self) -> Result<String> {
        static STORAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""vg":"([^"]+)""#).expect("regex"));
        let not_found = || Error::parse("Image baseUrl not found", self.domain());
        let script = self
            .base
            .get_doc("/")
            .await?
            .select("script[src]")
            .iter()
            .map(|s| s.attr("src").to_owned())
            .find(|src| src.contains("_app-"))
            .ok_or_else(not_found)?;
        let text = self
            .base
            .web()
            .get(&self.base.absolute_url(&script))
            .await?
            .text();
        find_group(&STORAGE, &text).ok_or_else(not_found)
    }

    fn parse_list(&self, items: &[Value], images: &str) -> Result<Vec<Manga>> {
        items
            .iter()
            .map(|jo| {
                let field = |k: &str| {
                    jo.str_or_null(k)
                        .ok_or_else(|| Error::parse(format!("missing {k:?}"), self.api()))
                };
                let id = field("id")?;
                let poster = field("posterUrl")?;
                let adult = jo
                    .str_or_null("adult")
                    .and_then(|a| a.strip_suffix('+').unwrap_or(&a).parse::<i32>().ok())
                    .is_some_and(|age| age >= 18);
                Ok(Manga {
                    alt_titles: jo.str_or_null("alternativeTitle").into_iter().collect(),
                    public_url: format!("https://{}/book/{id}", self.domain()),
                    content_rating: adult.then_some(ContentRating::Adult),
                    tags: jo
                        .arr("genresAndTags")
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(|t| self.base.tag(t, to_title_case_locale(t, SOURCE.locale)))
                        .collect(),
                    state: match jo.str_or_null("titleStatus").as_deref() {
                        Some("Онгоінг") => Some(MangaState::Ongoing),
                        Some("Завершено") => Some(MangaState::Finished),
                        _ => None,
                    },
                    large_cover_url: Some(cover_url(images, &poster, 1080)),
                    description: jo.str_or_null("description"),
                    ..self
                        .base
                        .manga(&id, field("title")?, Some(cover_url(images, &poster, 256)))
                })
            })
            .collect()
    }

    fn parse_chapters(&self, json: &Value) -> Vec<MangaChapter> {
        json.arr("data")
            .into_iter()
            .flatten()
            .map(|jo| MangaChapter {
                id: self.base.uid(&jo.str_or_null("id").unwrap_or_default()),
                volume: jo.int_or("volume", 0),
                upload_date: self
                    .date_format
                    .parse_safe(jo.str_or_null("lastUpdated").as_deref()),
                ..self.base.chapter(
                    &jo.str_or_null("chapterResourcesId").unwrap_or_default(),
                    jo.str_or_null("title"),
                    jo.float_or("chapterNum", 0.0),
                )
            })
            .collect()
    }
}

fn cover_url(base: &str, id: &str, w: u32) -> String {
    format!(
        "{}/{}?optimizer=image&width={w}&height={w}",
        base.trim_end_matches('/'),
        id.trim_start_matches('/')
    )
}

#[async_trait]
impl MangaParser for HoneyManga {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Popularity, SortOrder::Newest]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
            is_search_supported: true,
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
        let page = paginator.page_for(offset);
        let items = match filter.query() {
            Some(q) if filter.tags.is_empty() => {
                if q.chars().count() < 3 {
                    return Err(Error::Unsupported(
                        "The query must contain at least 3 characters (Запит має містити щонайменше 3 символи)"
                            .into(),
                    ));
                }
                if page > 1 {
                    return Ok(Vec::new());
                }
                let url = format!(
                    "https://search.api.{}/v2/manga/pattern?query={}",
                    self.domain(),
                    url_encoded(q)
                );
                self.base.get_json(&url).await?
            }
            _ => {
                let titles: Vec<&str> = filter.tags.iter().map(|t| t.title.as_str()).collect();
                let filters = if titles.is_empty() {
                    json!([])
                } else {
                    json!([{ "filterBy": "genres", "filterOperator": "ALL", "filterValue": titles }])
                };
                let sort = if order == SortOrder::Newest {
                    "lastUpdated"
                } else {
                    "likes"
                };
                let body = json!({
                    "page": page,
                    "pageSize": PAGE_SIZE,
                    "sort": { "sortBy": sort, "sortOrder": "DESC" },
                    "filters": filters,
                });
                self.post("/v2/manga/cursor-list", &body).await?["data"].take()
            }
        };
        let images = self.image_base_url().await;
        let list = self.parse_list(items.as_array().map_or(&[][..], |a| a), &images)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        link.path_segments()?.rfind(|s| !s.is_empty()).map(str::to_owned)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let body = json!({ "mangaId": manga.url, "pageSize": 999_999, "page": 1, "sortOrder": "ASC" });
        let json = self.post("/v2/chapter/cursor-list", &body).await?;
        Ok(Manga {
            chapters: Some(self.parse_chapters(&json)),
            ..manga.clone()
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let url = format!("{}/chapter/frames/{}", self.api(), chapter.url);
        let json = self.base.get_json(&url).await?;
        let ids = json
            .obj("resourceIds")
            .ok_or_else(|| Error::parse("resourceIds missing", &url))?;
        let images = self.image_base_url().await;
        (0..ids.len())
            .map(|i| {
                let item = ids
                    .str_or_null(&i.to_string())
                    .ok_or_else(|| Error::parse(format!("page {i} missing"), &url))?;
                Ok(MangaPage {
                    id: self.base.uid(&item),
                    preview: Some(cover_url(&images, &item, 256)),
                    ..self.base.page(format!("{images}/{item}"))
                })
            })
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let json = self
            .base
            .get_json(&format!("{}/genres-tags/genres-list", self.api()))
            .await?;
        Ok(FilterOptions {
            available_tags: json
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|t| self.base.tag(t, t))
                .collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::ctx;

    #[test]
    fn list_and_chapters() {
        let p = HoneyManga::new(ctx());
        let items = json!([{ "id": "a-1", "title": "A", "posterUrl": "p1", "adult": "18+",
            "titleStatus": "Онгоінг", "genresAndTags": ["драма"] }]);
        let list = p
            .parse_list(items.as_array().unwrap(), IMAGE_BASEURL_FALLBACK)
            .unwrap();
        assert_eq!(list[0].content_rating, Some(ContentRating::Adult));
        assert_eq!(list[0].state, Some(MangaState::Ongoing));
        assert_eq!(list[0].tags[0].title, "Драма");
        assert_eq!(
            list[0].cover_url.as_deref(),
            Some(
                "https://hmvolumestorage.b-cdn.net/public-resources/p1?optimizer=image&width=256&height=256"
            )
        );
        let c = p.parse_chapters(&json!({ "data": [{ "id": "c", "chapterNum": 1.5, "volume": 2,
            "chapterResourcesId": "r", "lastUpdated": "2024-01-02T03:04:05.678" }] }));
        assert_eq!((c[0].url.as_str(), c[0].number, c[0].volume), ("r", 1.5, 2));
        assert_eq!(c[0].id, p.base.uid("c"));
        assert!(c[0].upload_date > 0);
    }
}
