//! BatCave. Port of `site/en/BatCave.kt`.

use futures::lock::Mutex;

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("BATCAVE", "BatCave", "en").content_type(ContentType::Comics);

const DOMAINS: &[&str] = &["batcave.biz"];

const GENRE_LINKS: &str = "[href*=\"/genres/\"]";

pub struct BatCave {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
    tags: Mutex<Option<OrderedSet<MangaTag>>>,
}

impl BatCave {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(20),
            date_format: DateFormat::new("dd.MM.yyyy", "en"),
            tags: Mutex::new(None),
        }
    }

    fn list_url(&self, page: i32, filter: &MangaListFilter) -> String {
        let mut url = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            let words: Vec<String> = q.split_whitespace().map(url_encoded).collect();
            url += &format!("/search/{}", words.join("%20"));
        } else {
            url += "/ComicList";
            if filter.year_from != 0 {
                url += &format!("/y[from]={}", filter.year_from);
            }
            if filter.year_to != 0 {
                url += &format!("/y[to]={}", filter.year_to);
            }
            if !filter.tags.is_empty() {
                let keys: Vec<&str> = filter.tags.iter().map(|t| t.key.as_str()).collect();
                url += &format!("/g={}", keys.join(","));
            }
            url += "/sort";
        }
        if page > 1 {
            url += &format!("/page/{page}/");
        }
        url
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.readed.d-flex.short")
            .into_iter()
            .map(|item| {
                let a = item.select_first_or_err("a.readed__img.img-fit-cover.anim")?;
                Ok(self.base.manga(
                    &a.attr_as_relative_url("href")?,
                    item.select_first_or_err("h2.readed__title a")?.text(),
                    item.select_first("img[data-src]")
                        .and_then(|i| i.attr_as_absolute_url_or_null("data-src")),
                ))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document, known: &OrderedSet<MangaTag>) -> Result<Manga> {
        let data = page_data(doc)?;
        let missing = |key: &str| Error::parse(format!("{key} is missing"), doc.url().as_str());
        let news_id = data.str_or_null("news_id").ok_or_else(|| missing("news_id"))?;
        let mut chapters = data
            .arr("chapters")
            .ok_or_else(|| missing("chapters"))?
            .iter()
            .map(|c| {
                let id = c.str_or_null("id").ok_or_else(|| missing("chapter id"))?;
                Ok(MangaChapter {
                    // The id is made from the bare numbers, not from the address.
                    id: self.base.uid(&format!("{news_id}/{id}")),
                    upload_date: self.date_format.parse_safe(c.str_or_null("date").as_deref()),
                    ..self.base.chapter(
                        &format!("/reader/{news_id}/{id}"),
                        c.str_or_null("title"),
                        c.float_or("posi", 0.0),
                    )
                })
            })
            .collect::<Result<Vec<_>>>()?;
        chapters.reverse();
        let field = |label: &str| {
            let text = doc.select_first(&format!("li:contains({label})"))?.text();
            non_empty(Some(substring_after(&text, label).trim().to_owned()))
        };
        let links = doc.select(GENRE_LINKS);
        let tags = links
            .iter()
            .filter_map(|a| {
                let title = a.text().to_lowercase();
                known.iter().find(|t| t.title.to_lowercase() == title).cloned()
            })
            .collect();
        Ok(Manga {
            authors: field("Publisher:").into_iter().collect(),
            state: Some(if field("Release type:").as_deref() == Some("Ongoing") {
                MangaState::Ongoing
            } else {
                MangaState::Finished
            }),
            description: non_empty(Some(elements_text(
                &doc.select("div.page__text.full-text.clearfix"),
            ))),
            tags: if links.is_empty() || known.is_empty() {
                manga.tags.clone()
            } else {
                tags
            },
            chapters: Some(chapters),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        Ok(page_data(doc)?
            .arr("images")
            .ok_or_else(|| Error::parse("Image data not found", doc.url().as_str()))?
            .iter()
            .filter_map(Value::as_str)
            .map(|url| self.base.page(url.trim()))
            .collect())
    }

    fn parse_tags(&self, doc: &Document) -> Result<OrderedSet<MangaTag>> {
        let script = doc
            .select_first_or_err("script:containsData(__XFILTER__)")?
            .data();
        let genres = first_json(substring_after(&script, "\"g\":"))?;
        Ok(genres
            .arr("values")
            .ok_or_else(|| Error::parse("Genres not found", doc.url().as_str()))?
            .iter()
            .filter_map(|g| {
                Some(
                    self.base
                        .tag(g.str_or_null("id")?, to_title_case(&g.str_or_null("value")?)),
                )
            })
            .collect())
    }

    async fn tags(&self) -> Result<OrderedSet<MangaTag>> {
        let mut cache = self.tags.lock().await;
        if let Some(tags) = cache.as_ref() {
            return Ok(tags.clone());
        }
        let tags = self.parse_tags(&self.base.get_doc("/comix/").await?)?;
        *cache = Some(tags.clone());
        Ok(tags)
    }
}

/// The object in `window.__DATA__ = {...};`.
fn page_data(doc: &Document) -> Result<Value> {
    let script = doc
        .select_first("script:containsData(__DATA__)")
        .ok_or_else(|| Error::parse("Script data not found", doc.url().as_str()))?
        .data();
    first_json(substring_after(substring_after(&script, "__DATA__"), "="))
}

/// Parses the JSON value at the start of `text` and ignores the code after it. Upstream cuts
/// the script at fixed character sequences instead.
fn first_json(text: &str) -> Result<Value> {
    serde_json::Deserializer::from_str(text)
        .into_iter::<Value>()
        .next()
        .unwrap_or(Ok(Value::Null))
        .map_err(Error::from)
}

#[async_trait]
impl MangaParser for BatCave {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Updated]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_multiple_tags_supported: true,
            is_year_range_supported: true,
            ..FilterCapabilities::default()
        }
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![self.base.domain_key.clone(), self.base.user_agent_key.clone()]
    }

    async fn get_list(
        &self,
        offset: usize,
        _order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let list = self.parse_list(&self.base.get_doc(&self.list_url(page, filter)).await?)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let response = self.base.web().get(&self.base.absolute_url(&manga.url)).await?;
        let has_genres = !Document::from_response(&response).select(GENRE_LINKS).is_empty();
        // Without the genre list the title keeps the tags it has.
        let known = if has_genres {
            self.tags().await.unwrap_or_default()
        } else {
            OrderedSet::default()
        };
        self.parse_details(manga, &Document::from_response(&response), &known)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(&self.base.get_doc(&chapter.url).await?)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_tags: self.tags().await?,
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn lists_details_and_pages() {
        let p = BatCave::new(ctx());
        let filter = MangaListFilter {
            tags: [p.base.tag("3", "x"), p.base.tag("4", "y")].into(),
            year_from: 1990,
            ..Default::default()
        };
        assert_eq!(
            p.list_url(2, &filter),
            "https://batcave.biz/ComicList/y[from]=1990/g=3,4/sort/page/2/"
        );
        assert_eq!(
            p.list_url(1, &MangaListFilter::search("bat  man")),
            "https://batcave.biz/search/bat%20man"
        );
        let list = p
            .parse_list(&doc(r#"<div class="readed d-flex short"><a class="readed__img img-fit-cover anim" href="https://site.test/7-a.html"><img data-src="/a.jpg"></a><h2 class="readed__title"><a>A</a></h2></div>"#))
            .unwrap();
        assert_eq!(list[0].url, "/7-a.html");
        let known = p
            .parse_tags(&doc(
                r#"<script>window.__XFILTER__ = {"filter_items":{"g":{"title":"Genre","values":[{"id":3,"value":"horror"}]}}};</script>"#,
            ))
            .unwrap();
        assert_eq!((known[0].key.as_str(), known[0].title.as_str()), ("3", "Horror"));
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<ul><li><div>Publisher:</div> DC</li><li><div>Release type:</div> Ongoing</li></ul><a href="/genres/horror/">Horror</a>
                <script>window.__DATA__ = {"news_id":7,"chapters":[{"id":22,"posi":2,"title":"A #2 };","date":"05.03.2024"},{"id":21,"posi":1,"title":"A #1"}]};</script>"#),
                &known,
            )
            .unwrap();
        assert_eq!(
            (m.state, m.authors[0].as_str()),
            (Some(MangaState::Ongoing), "DC")
        );
        assert_eq!(m.tags, known);
        let c = m.chapters.unwrap();
        assert_eq!((c[1].url.as_str(), c[1].number), ("/reader/7/22", 2.0));
        assert_eq!(c[1].upload_date, 1_709_596_800_000);
        assert_eq!(c[1].id, p.base.uid("7/22"));
        let pages = p
            .parse_pages(&doc(
                r#"<script>window.__DATA__ = {"images":["https:\/\/c.test\/1.jpg","https:\/\/c.test\/2.jpg"]};</script>"#,
            ))
            .unwrap();
        assert_eq!(pages[1].url, "https://c.test/2.jpg");
        assert!(p.parse_pages(&doc("")).is_err());
    }
}
