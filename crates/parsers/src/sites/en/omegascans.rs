//! OmegaScans. Port of `site/heancms/HeanCms.kt` and `heancms/en/OmegaScans.kt`; it is the
//! only HeanCms source that still answered in December 2026.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo =
    SourceInfo::new("OMEGASCANS", "OmegaScans", "en").content_type(ContentType::Hentai);

const DOMAINS: &[&str] = &["omegascans.org"];

const STATES: &[(MangaState, &str)] = &[
    (MangaState::Ongoing, "Ongoing"),
    (MangaState::Finished, "Completed"),
    (MangaState::Abandoned, "Dropped"),
    (MangaState::Paused, "Hiatus"),
];

pub struct OmegaScans {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl OmegaScans {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(20),
            date_format: DateFormat::new("yyyy-MM-dd", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let query = filter.query.as_deref().map(url_encoded).unwrap_or_default();
        let mut url = format!(
            "https://api.{}/query?query_string={query}&series_type=Comic&perPage=20",
            self.domain()
        );
        if let Some(state) = one_or_err(&filter.states)? {
            let name = STATES.iter().find(|(s, _)| s == state).map_or("", |(_, n)| n);
            url += &format!("&status={name}");
        }
        let (order_by, direction) = match order {
            SortOrder::Popularity => ("total_views", "desc"),
            SortOrder::PopularityAsc => ("total_views", "asc"),
            SortOrder::UpdatedAsc => ("latest", "asc"),
            SortOrder::Newest => ("created_at", "desc"),
            SortOrder::NewestAsc => ("created_at", "asc"),
            SortOrder::Alphabetical => ("title", "asc"),
            SortOrder::AlphabeticalDesc => ("title", "desc"),
            _ => ("latest", "desc"),
        };
        let tags: Vec<&str> = filter.tags.iter().map(|t| t.key.as_str()).collect();
        url += &format!(
            "&orderBy={order_by}&order={direction}&tags_ids=%5B{}%5D&page={page}",
            tags.join(",")
        );
        Ok(url)
    }

    fn parse_list(&self, json: &Value) -> Vec<Manga> {
        json.arr("data")
            .into_iter()
            .flatten()
            .filter_map(|jo| {
                let id = jo.long_or("id", -1);
                let cover = jo.str_or_null("thumbnail").map(|t| {
                    if t.starts_with("https://") {
                        t
                    } else {
                        format!("https://api.{}/{t}", self.domain())
                    }
                });
                let status = jo.str_or_null("status").unwrap_or_default();
                Some(Manga {
                    id: self.base.uid_from_id(id),
                    alt_titles: jo.str_or_null("alternative_names").into_iter().collect(),
                    public_url: self
                        .base
                        .absolute_url(&format!("/series/{}", jo.str_or_null("series_slug")?)),
                    description: jo.str_or_null("description"),
                    rating: match jo.float_or("rating", -1.0) {
                        r if r < 0.0 => RATING_UNKNOWN,
                        r => r / 5.0,
                    },
                    state: STATES.iter().find(|(_, n)| *n == status).map(|(s, _)| *s),
                    ..self.base.manga(&id.to_string(), jo.str_or_null("title")?, cover)
                })
            })
            .collect()
    }

    fn parse_chapters(&self, json: &Value) -> Result<Vec<MangaChapter>> {
        let items = json.arr("data").map(Vec::as_slice).unwrap_or_default();
        map_chapters(items, true, |i, jo| {
            let slugs = jo["series"]
                .str_or_null("series_slug")
                .zip(jo.str_or_null("chapter_slug"));
            let Some((series, chapter)) = slugs else {
                return Ok(None);
            };
            let created = jo.str_or_null("created_at").unwrap_or_default();
            Ok(Some(MangaChapter {
                id: self.base.uid_from_id(jo.long_or("id", 0)),
                upload_date: self.date_format.parse_safe(Some(substring_before(&created, "T"))),
                ..self.base.chapter(
                    &format!("/series/{series}/{chapter}"),
                    jo.str_or_null("chapter_name"),
                    i as f32 + 1.0,
                )
            }))
        })
    }
}

#[async_trait]
impl MangaParser for OmegaScans {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
            SortOrder::UpdatedAsc,
            SortOrder::Newest,
            SortOrder::NewestAsc,
            SortOrder::Popularity,
            SortOrder::PopularityAsc,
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

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let list = self.parse_list(&self.base.get_json(&self.list_url(page, order, filter)?).await?);
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let url = format!(
            "https://api.{}/chapter/query?page=1&perPage=9999&series_id={}",
            self.domain(),
            manga.url
        );
        Ok(Manga {
            chapters: Some(self.parse_chapters(&self.base.get_json(&url).await?)?),
            ..manga.clone()
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.base
            .get_doc(&chapter.url)
            .await?
            .select(".flex > img:not([alt])")
            .into_iter()
            .map(|img| Ok(self.base.page(img.require_src()?)))
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/comics").await?;
        Ok(FilterOptions {
            available_tags: parse_tags(&doc)
                .into_iter()
                .map(|(id, name)| self.base.tag(id, to_title_case(&name)))
                .collect(),
            available_states: STATES.iter().map(|(s, _)| *s).collect(),
            ..FilterOptions::default()
        })
    }
}

/// `(id, name)` pairs from the JSON embedded in the page's Next.js scripts.
fn parse_tags(doc: &Document) -> Vec<(String, String)> {
    static TAGS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""tags\\?":\s*\[(.+?)\]\s*[},]"#).expect("regex"));
    static CHUNK_BREAK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""\]\)\s*self\.__next_f\.push\(\[\d+,""#).expect("regex"));
    let scripts: String = doc.select("script").iter().map(Element::data).collect();
    let scripts = CHUNK_BREAK.replace_all(&scripts, "");
    let Some(raw) = find_group(&TAGS, &scripts) else {
        return Vec::new();
    };
    // The JSON is usually escaped inside a JavaScript string.
    let raw = serde_json::from_str::<String>(&format!("\"{raw}\"")).unwrap_or(raw);
    serde_json::from_str::<Vec<Value>>(&format!("[{raw}]"))
        .unwrap_or_default()
        .iter()
        .filter_map(|t| Some((t.str_or_null("id")?, t.str_or_null("name")?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};
    use serde_json::json;

    #[test]
    fn list_chapters_and_tags() {
        let p = OmegaScans::new(ctx());
        let list = p.parse_list(
            &json!({ "data": [{ "id": 7, "series_slug": "a", "title": "A", "thumbnail": "c.webp",
            "alternative_names": "", "status": "Hiatus", "rating": 4 }] }),
        );
        assert_eq!((list[0].url.as_str(), list[0].rating), ("7", 0.8));
        assert_eq!(
            list[0].cover_url.as_deref(),
            Some("https://api.omegascans.org/c.webp")
        );
        let c = p
            .parse_chapters(&json!({ "data": [
                { "id": 2, "chapter_name": "Chapter 2", "chapter_slug": "chapter-2", "created_at": "2024-01-02T03:04:05Z", "series": { "series_slug": "a" } },
                { "id": 1, "chapter_name": "Chapter 1", "chapter_slug": "chapter-1", "created_at": "2024-01-01T00:00:00Z", "series": { "series_slug": "a" } }] }))
            .unwrap();
        assert_eq!((c[1].url.as_str(), c[1].number), ("/series/a/chapter-2", 2.0));
        assert_eq!(c[1].upload_date, 1_704_153_600_000);
        let page = doc(
            r#"<script>self.__next_f.push([1,"x:{\"tags\":[{\"id\":1,\"name\":\"acti"])</script><script>self.__next_f.push([1,"on\"},{\"id\":2,\"name\":\"b\"}],\"z\":1}"])</script>"#,
        );
        assert_eq!(parse_tags(&page)[0], ("1".to_owned(), "action".to_owned()));
    }
}
