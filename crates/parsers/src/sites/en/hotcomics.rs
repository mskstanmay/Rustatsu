//! HotComics and DayComics. Port of `site/hotcomics/HotComicsParser.kt`,
//! `hotcomics/en/HotComics.kt` and `hotcomics/en/DayComics.kt` (the two are identical;
//! DayComics' address was gone in December 2026).
//!
//! Upstream also sends the name of a desktop Chrome. These sites check their visitors, so the
//! app keeps its own name here, or that of the window in which the user passed the check.

use futures::lock::Mutex;
use indexmap::IndexMap;

use crate::sites::prelude::*;

pub static SOURCES: &[(SourceInfo, &[&str])] = &[
    (
        SourceInfo::new("HOTCOMICS", "HotComics", "en"),
        &["hotcomics.me/en"],
    ),
    (
        SourceInfo::new("DAYCOMICS", "DayComics", "en"),
        &["daycomics.me/en"],
    ),
];

pub struct HotComics {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
    /// Genre title -> tag (`tagCache`).
    tags: Mutex<Option<IndexMap<String, MangaTag>>>,
}

impl HotComics {
    pub fn new(ctx: ParserContext, info: &'static SourceInfo, domains: &'static [&'static str]) -> Self {
        Self {
            base: ParserBase::new(ctx, info, domains),
            paged: PagedState::new(24),
            date_format: DateFormat::new("MMM dd, yyyy", "en"),
            tags: Mutex::new(None),
        }
    }

    fn list_url(&self, page: i32, filter: &MangaListFilter) -> Result<String> {
        let root = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            return Ok(format!("{root}/search?keyword={}&page={page}", url_encoded(q)));
        }
        let genre = one_or_err(&filter.tags)?.map_or(String::new(), |t| format!("/{}", t.key));
        Ok(format!("{root}/genres{genre}?page={page}"))
    }

    fn parse_list(&self, doc: &Document, tags: &IndexMap<String, MangaTag>) -> Result<Vec<Manga>> {
        doc.select("li[itemtype*=ComicSeries]:not(.no-comic)")
            .into_iter()
            .map(|li| {
                let a = li.select_first_or_err("a")?;
                let text = |css: &str| li.select_first(css).and_then(|e| e.text_or_null());
                Ok(Manga {
                    description: text("p[itemprop*=description]"),
                    tags: li
                        .select(".etc span")
                        .iter()
                        .filter_map(|e| tags.get(&e.text()).cloned())
                        .collect(),
                    authors: text(".writer").into_iter().collect(),
                    // Upstream marks the whole page as finished when one title on it is.
                    state: Some(if li.select_first(".ico_fin").is_some() {
                        MangaState::Finished
                    } else {
                        MangaState::Ongoing
                    }),
                    content_rating: a.select_first(".ico-18plus").map(|_| ContentRating::Adult),
                    ..self.base.manga(
                        &without_language(a.attr("href")),
                        text(".title").unwrap_or_default(),
                        li.select_first("img").and_then(|i| i.src()),
                    )
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        Ok(Manga {
            description: doc
                .select_first("div.title_content_box h2")
                .map(|e| e.text())
                .or_else(|| manga.description.clone()),
            chapters: Some(map_chapters(&doc.select("#tab-chapter a"), false, |i, a| {
                let url = substring_before(substring_after(a.attr("onclick"), "popupLogin('"), "'");
                let text = |css: &str| a.select_first(css).map(|e| e.text());
                let number = text(".num").and_then(|n| n.trim().parse().ok());
                Ok(Some(MangaChapter {
                    upload_date: self.date_format.parse_safe(text(".cell-time").as_deref()),
                    ..self.base.chapter(
                        url,
                        Some(text(".cell-num").unwrap_or_else(|| "Unknown".into())),
                        number.unwrap_or(i as f32 + 1.0),
                    )
                }))
            })?),
            ..manga.clone()
        })
    }

    fn parse_tags(&self, doc: &Document) -> IndexMap<String, MangaTag> {
        doc.select(".genres-list li:not(.on) a")
            .iter()
            .map(|a| (a.text(), substring_after_last(a.attr("href"), "/")))
            .filter(|(title, key)| !title.is_empty() && !key.is_empty())
            .map(|(title, key)| (title.clone(), self.base.tag(key, title)))
            .collect()
    }

    async fn tags(&self) -> Result<IndexMap<String, MangaTag>> {
        let mut cache = self.tags.lock().await;
        if let Some(tags) = cache.as_ref() {
            return Ok(tags.clone());
        }
        let tags = self.parse_tags(&self.base.get_doc("/genres").await?);
        *cache = Some(tags.clone());
        Ok(tags)
    }
}

/// "/en/title/1" -> "/title/1"; the language is part of the source's domain.
fn without_language(href: &str) -> String {
    match href.strip_prefix('/') {
        Some(path) => format!("/{}", substring_after(path, "/")),
        None => href.to_owned(),
    }
}

#[async_trait]
impl MangaParser for HotComics {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Newest]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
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
        _order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let tags = self.tags().await?;
        let list = self.parse_list(&self.base.get_doc(&self.list_url(page, filter)?).await?, &tags)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let url = self.base.absolute_url(&manga.url);
        let headers = rustatsu_net::headers([("Referer", url.as_str())]);
        let response = self.base.web().get_with_headers(&url, Some(&headers)).await?;
        self.parse_details(manga, &Document::from_response(&response))
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.base
            .get_doc(&chapter.url)
            .await?
            .select("#viewer-img img")
            .into_iter()
            .map(|img| Ok(self.base.page(img.require_src()?)))
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_tags: self.tags().await?.into_values().collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn list_and_details() {
        let (info, domains) = &SOURCES[0];
        let p = HotComics::new(ctx(), info, domains);
        assert_eq!(
            p.list_url(2, &MangaListFilter::default()).unwrap(),
            "https://hotcomics.me/en/genres?page=2"
        );
        let tags = p.parse_tags(&doc(
            r#"<ul class="genres-list"><li class="on"><a href="/en/genres">All</a></li><li><a href="/en/genres/Drama">Drama</a></li></ul>"#,
        ));
        let list = p
            .parse_list(
                &doc(r#"<li itemtype="https://schema.org/ComicSeries"><a href="/en/a/1.html"><img src="/a.jpg"><span class="ico-18plus"></span></a><p class="title">A</p><p class="writer">Ann</p><p class="etc"><span>Drama</span></p></li>
                <li itemtype="https://schema.org/ComicSeries"><a href="/en/b/2.html"><i class="ico_fin"></i></a></li>"#),
                &tags,
            )
            .unwrap();
        assert_eq!(list[0].url, "/a/1.html");
        assert_eq!(list[0].public_url, "https://hotcomics.me/en/a/1.html");
        assert_eq!(list[0].tags.len(), 1);
        assert_eq!(
            (list[0].state, list[1].state),
            (Some(MangaState::Ongoing), Some(MangaState::Finished))
        );
        assert_eq!(
            (list[0].content_rating, list[1].content_rating),
            (Some(ContentRating::Adult), None)
        );
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<div class="title_content_box"><h2>Text</h2></div><div id="tab-chapter"><a onclick="popupLogin('https://hotcomics.me/en/a/1/1.html', 1)"><span class="cell-num"><span class="num">1.5</span></span><span class="cell-time">Mar 05, 2024</span></a></div>"#),
            )
            .unwrap();
        let c = &m.chapters.unwrap()[0];
        assert_eq!(c.url, "https://hotcomics.me/en/a/1/1.html");
        assert_eq!((c.number, c.upload_date), (1.5, 1_709_596_800_000));
    }
}
