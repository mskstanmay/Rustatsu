//! Komiic (GraphQL). Port of `site/zh/KomiicParser.kt`.
//!
//! Deviations: upstream sends a desktop User-Agent and browser `Sec-Fetch-*` headers,
//! warms up pages and retries "to lower the chance of being blocked". None of that is
//! ported (no anti-bot workarounds); the API answers without it. The first-page cache
//! and the sign-in token are left out as well.

use serde_json::json;

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("KOMIIC", "Komiic", "zh");

const DOMAINS: &[&str] = &["komiic.com"];
const PAGE_SIZE: usize = 20;

const COMIC_FIELDS: &str = "id title status imageUrl authors { id name } categories { id name }";

const TAGS: &[(&str, &str)] = &[
    ("愛情", "1"),
    ("神鬼", "3"),
    ("校園", "4"),
    ("搞笑", "5"),
    ("生活", "6"),
    ("懸疑", "7"),
    ("冒險", "8"),
    ("職場", "10"),
    ("魔幻", "11"),
    ("後宮", "2"),
    ("魔法", "12"),
    ("格鬥", "13"),
    ("宅男", "14"),
    ("勵志", "15"),
    ("耽美", "16"),
    ("科幻", "17"),
    ("百合", "18"),
    ("治癒", "19"),
    ("萌系", "20"),
    ("熱血", "21"),
    ("競技", "22"),
    ("推理", "23"),
    ("雜誌", "24"),
    ("偵探", "25"),
    ("偽娘", "26"),
    ("美食", "27"),
    ("恐怖", "9"),
    ("四格", "28"),
    ("社會", "31"),
    ("歷史", "32"),
    ("戰爭", "33"),
    ("舞蹈", "34"),
    ("武俠", "35"),
    ("機戰", "36"),
    ("音樂", "37"),
    ("體育", "40"),
    ("黑道", "42"),
];

pub struct Komiic {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl Komiic {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(PAGE_SIZE),
            // Upstream parses this one as UTC; `X` reads the literal `Z`.
            date_format: DateFormat::new("yyyy-MM-dd'T'HH:mm:ssX", "en"),
        }
    }

    async fn api(&self, operation: &str, query: &str, variables: Value) -> Result<Value> {
        let url = format!("https://{}/api/query", self.domain());
        let body = json!({ "operationName": operation, "variables": variables, "query": query });
        let mut json: Value = self.base.web().post_json(&url, &body, None).await?.json()?;
        if let Some(e) = json.arr("errors").and_then(|e| e.first()) {
            let message = e.str_or_null("message").unwrap_or_default();
            return Err(Error::parse(format!("Komiic API error: {message}"), url));
        }
        Ok(json["data"].take())
    }

    fn parse_list(&self, items: &Value) -> Vec<Manga> {
        items
            .as_array()
            .into_iter()
            .flatten()
            .map(|jo| {
                let id = jo.str_or_null("id").unwrap_or_default();
                let title = jo.str_or_null("title").unwrap_or_default();
                let cover = jo.str_or_null("imageUrl");
                let tags: OrderedSet<MangaTag> = jo
                    .arr("categories")
                    .into_iter()
                    .flatten()
                    .filter_map(|c| Some(self.base.tag(c.str_or_null("id")?, c.str_or_null("name")?)))
                    .collect();
                Manga {
                    id: self.base.uid(if id.is_empty() { &title } else { &id }),
                    public_url: format!("https://{}/comic/{id}", self.domain()),
                    large_cover_url: cover.clone(),
                    authors: jo
                        .arr("authors")
                        .into_iter()
                        .flatten()
                        .filter_map(|a| a.str_or_null("name"))
                        .collect(),
                    content_rating: Some(guess_rating(&tags)),
                    state: parse_state(jo),
                    tags,
                    ..self.base.manga(&id, title, cover)
                }
            })
            .collect()
    }

    fn parse_chapters(&self, manga: &Manga, items: &Value) -> Vec<MangaChapter> {
        let mut chapters: Vec<_> = items
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, jo)| {
                let id = jo
                    .str_or_null("id")
                    .unwrap_or_else(|| format!("{}-{i}", manga.url));
                let serial = jo.str_or_null("serial").unwrap_or_else(|| (i + 1).to_string());
                MangaChapter {
                    upload_date: self
                        .date_format
                        .parse_safe(jo.str_or_null("dateUpdated").as_deref()),
                    ..self.base.chapter(
                        &id,
                        Some(format!("第{serial}话")),
                        serial.parse().unwrap_or(i as f32 + 1.0),
                    )
                }
            })
            .collect();
        chapters.sort_by(|a, b| a.number.total_cmp(&b.number));
        // Deviation: upstream stores the comic id as `branch` to rebuild a Referer. The
        // branch is shown to the reader as a translation name, so it stays empty here.
        chapters
    }
}

fn parse_state(jo: &Value) -> Option<MangaState> {
    match jo.str_or_null("status")?.as_str() {
        "END" | "FINISHED" | "finished" => Some(MangaState::Finished),
        "ONGOING" | "ongoing" => Some(MangaState::Ongoing),
        _ => None,
    }
}

fn guess_rating(tags: &OrderedSet<MangaTag>) -> ContentRating {
    let any = |keys: &[&str]| {
        tags.iter()
            .any(|t| keys.iter().any(|k| t.title.to_lowercase().contains(k)))
    };
    if any(&["成人", "限制", "r18", "情色", "nsfw", "十八禁"]) {
        ContentRating::Adult
    } else if any(&["後宮", "福利", "性感", "誘惑", "擦邊", "肉番"]) {
        ContentRating::Suggestive
    } else {
        ContentRating::Safe
    }
}

#[async_trait]
impl MangaParser for Komiic {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::PopularityMonth,
            SortOrder::Popularity,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_search_with_filters_supported: true,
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
        let page = paginator.page_for(offset);
        let states = &filter.states;
        let status = match (
            states.contains(&MangaState::Ongoing),
            states.contains(&MangaState::Finished),
        ) {
            (true, false) => "ONGOING",
            (false, true) => "END",
            _ => "",
        };
        let order_by = match order {
            SortOrder::PopularityMonth => "MONTH_VIEWS",
            SortOrder::Popularity => "VIEWS",
            _ => "DATE_UPDATED",
        };
        let categories: Vec<&str> = filter.tags.iter().map(|t| t.key.as_str()).collect();
        let mut pagination = json!({
            "limit": PAGE_SIZE,
            "offset": (page - 1) * PAGE_SIZE as i32,
            "orderBy": order_by,
            "status": status,
            "asc": categories.is_empty(),
        });
        let level = filter
            .content_rating
            .iter()
            .map(|r| match r {
                ContentRating::Safe => 0,
                ContentRating::Suggestive => 1,
                ContentRating::Adult => 4,
            })
            .max();
        if let Some(level) = level {
            pagination["sexyLevel"] = level.into();
        }
        let items = if let Some(q) = filter.query() {
            // The search has a single page; upstream returns it for every offset.
            if page > 1 {
                return Ok(Vec::new());
            }
            let query = format!(
                "query searchComicAndAuthorQuery($keyword: String!) {{ searchComicsAndAuthors(keyword: $keyword) {{ comics {{ {COMIC_FIELDS} }} }} }}"
            );
            self.api("searchComicAndAuthorQuery", &query, json!({ "keyword": q }))
                .await?["searchComicsAndAuthors"]["comics"]
                .take()
        } else if !categories.is_empty() {
            let query = format!(
                "query comicByCategories($categoryId: [ID!]!, $pagination: Pagination!) {{ comicByCategories(categoryId: $categoryId, pagination: $pagination) {{ {COMIC_FIELDS} }} }}"
            );
            let variables = json!({ "categoryId": categories, "pagination": pagination });
            self.api("comicByCategories", &query, variables).await?["comicByCategories"].take()
        } else {
            let name = if order_by == "DATE_UPDATED" {
                "recentUpdate"
            } else {
                "hotComics"
            };
            let query = format!(
                "query {name}($pagination: Pagination!) {{ {name}(pagination: $pagination) {{ {COMIC_FIELDS} }} }}"
            );
            self.api(name, &query, json!({ "pagination": pagination }))
                .await?[name]
                .take()
        };
        let mut list = self.parse_list(&items);
        paginator.on_list_received(offset, page, list.len());
        list.retain(|m| {
            (states.is_empty() || m.state.is_some_and(|s| states.contains(&s)))
                && m.tags
                    .iter()
                    .all(|t| filter.tags_exclude.iter().all(|x| x.key != t.key))
        });
        Ok(list)
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        link.path_segments()?
            .nth(1)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let data = self
            .api(
                "comicById",
                "query comicById($id: ID!) { comicById(comicId: $id) { id title description imageUrl status } }",
                json!({ "id": manga.url }),
            )
            .await?;
        let comic = &data["comicById"];
        if comic.is_null() {
            return Ok(manga.clone());
        }
        let chapters = self
            .api(
                "chaptersByComicId",
                "query chaptersByComicId($comicId: ID!) { chaptersByComicId(comicId: $comicId) { id serial type size dateUpdated } }",
                json!({ "comicId": manga.url }),
            )
            .await?;
        let cover = comic.str_or_null("imageUrl").or_else(|| manga.cover_url.clone());
        Ok(Manga {
            title: comic.str_or_null("title").unwrap_or_else(|| manga.title.clone()),
            large_cover_url: cover.clone(),
            cover_url: cover,
            description: comic
                .str_or_null("description")
                .or_else(|| manga.description.clone()),
            state: parse_state(comic).or(manga.state),
            chapters: Some(self.parse_chapters(manga, &chapters["chaptersByComicId"])),
            ..manga.clone()
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let data = self
            .api(
                "imagesByChapterId",
                "query imagesByChapterId($chapterId: ID!) { imagesByChapterId(chapterId: $chapterId) { id kid height width } }",
                json!({ "chapterId": chapter.url }),
            )
            .await?;
        Ok(data
            .arr("imagesByChapterId")
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(i, jo)| {
                Some(MangaPage {
                    id: self.base.uid(&format!("{}/{i}", chapter.url)),
                    ..self.base.page(format!(
                        "https://{}/api/image/{}",
                        self.domain(),
                        jo.str_or_null("kid")?
                    ))
                })
            })
            .collect())
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_tags: static_tags(&self.base, TAGS),
            available_states: [MangaState::Ongoing, MangaState::Finished].into(),
            available_content_rating: [
                ContentRating::Safe,
                ContentRating::Suggestive,
                ContentRating::Adult,
            ]
            .into(),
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
        let p = Komiic::new(ctx());
        let list = p.parse_list(
            &json!([{ "id": "12", "title": "A", "status": "END", "imageUrl": "https://c/1.jpg",
            "authors": [{ "id": "1", "name": "B" }], "categories": [{ "id": "2", "name": "後宮" }] }]),
        );
        assert_eq!(list[0].state, Some(MangaState::Finished));
        assert_eq!(list[0].content_rating, Some(ContentRating::Suggestive));
        let c = p.parse_chapters(
            &list[0],
            &json!([{ "id": "9", "serial": "2", "dateUpdated": "2024-01-02T03:04:05Z" }, { "id": "8", "serial": "1" }]),
        );
        assert_eq!((c[0].url.as_str(), c[1].number), ("8", 2.0));
        assert_eq!(c[1].upload_date, 1_704_164_645_000);
    }
}
