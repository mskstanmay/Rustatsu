//! Photo gallery engine. Port of `site/gallery/GalleryParser.kt`.

use std::sync::Arc;

use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::sites::prelude::*;

/// The upstream subclasses that still answered in December 2026.
///
/// Not ported: `Kiutaku.intercept`, which spaces image downloads 500 ms apart.
pub const HAND_PACK: &str = r#"
[[source]]
name = "BUONDUA"
title = "Buon Dua"
locale = "vi"
content_type = "OTHER"
domains = ["buondua.com", "buondua.us"]
origin = "gallery/vi/BuonDua.kt"

[[source]]
name = "XIUTAKU"
title = "Xiutaku"
locale = "zh"
content_type = "OTHER"
domains = ["xiutaku.com"]
has_tags = true
origin = "gallery/zh/Xiutaku.kt"

[[source]]
name = "KIUTAKU"
title = "Kiutaku"
content_type = "OTHER"
domains = ["kiutaku.com"]
origin = "gallery/all/Kiutaku.kt"
"#;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GalleryConfig {
    /// Offer the navigation bar links as tags.
    pub has_tags: bool,
    pub origin: Option<String>,
}

pub struct Gallery {
    base: ParserBase,
    def: Arc<SourceDef<GalleryConfig>>,
    date_format: DateFormat,
}

impl Engine for Gallery {
    type Config = GalleryConfig;

    fn validate(_def: &SourceDef<GalleryConfig>) -> Result<(), String> {
        Ok(())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<GalleryConfig>>,
    ) -> Self {
        Self {
            base: ParserBase::new(ctx, source, domains),
            date_format: DateFormat::new("HH:mm dd-MM-yyyy", "en"),
            def,
        }
    }
}

impl Gallery {
    fn list_url(&self, offset: usize, order: SortOrder, filter: &MangaListFilter) -> String {
        let root = format!("https://{}/", self.domain());
        if let Some(q) = filter.query() {
            format!("{root}?search={}&start={offset}", url_encoded(q))
        } else if let Some(tag) = filter.tags.first() {
            format!("{root}{}?start={offset}", tag.key)
        } else if order == SortOrder::Popularity {
            format!("{root}hot?start={offset}")
        } else {
            format!("{root}?start={offset}")
        }
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        static TITLE_PAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"page (\d+) ").expect("regex"));
        let current = doc
            .select_first("a.pagination-link.is-current")
            .and_then(|a| a.text().parse::<u32>().ok());
        let title = doc
            .select_first("head > title")
            .and_then(|t| find_group(&TITLE_PAGE, &t.text())?.parse::<u32>().ok());
        // Past the end the site shows its last page again.
        if title.is_some() && title != current {
            return Ok(Vec::new());
        }
        doc.select("div.items-row")
            .into_iter()
            .map(|el| {
                let a = el.select_first_or_err("div.page-header a.item-link")?;
                let href = a
                    .attr_or_null("href")
                    .ok_or_else(|| Error::parse("Missing href", doc.url().as_str()))?;
                Ok(Manga {
                    content_rating: Some(ContentRating::Adult),
                    tags: el
                        .select("div.item-tags > a.tag")
                        .iter()
                        .filter_map(|t| {
                            let key = t.attr_as_relative_url_or_null("href")?;
                            Some(self.base.tag(key.strip_prefix('/').unwrap_or(&key), t.text()))
                        })
                        .collect(),
                    state: Some(MangaState::Finished),
                    ..self.base.manga(
                        &href,
                        a.text(),
                        el.select_first("div.item-thumb img")
                            .map(|i| i.attr("src").to_owned()),
                    )
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let time = doc.select_first("div.article-info > small").map(|e| e.text());
        let date = self.date_format.parse_safe(time.as_deref());
        let links = doc
            .select_first("nav.pagination")
            .map(|n| n.select("a.pagination-link"))
            .unwrap_or_default();
        Ok(Manga {
            description: Some(
                doc.select_first("div.article-info")
                    .map(|e| e.text())
                    .unwrap_or_default(),
            ),
            chapters: Some(map_chapters(&links, false, |i, a| {
                Ok(Some(MangaChapter {
                    upload_date: date,
                    ..self
                        .base
                        .chapter(&a.attr_as_relative_url("href")?, None, i as f32 + 1.0)
                }))
            })?),
            ..manga.clone()
        })
    }
}

#[async_trait]
impl MangaParser for Gallery {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Newest, SortOrder::Popularity]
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
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        self.parse_list(&self.base.get_doc(&self.list_url(offset, order, filter)).await?)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        Ok(self
            .base
            .get_doc(&chapter.url)
            .await?
            .select_first_or_err("div.article-fulltext")?
            .select("p > img")
            .into_iter()
            .filter_map(|i| i.attr_or_null("src"))
            .map(|url| self.base.page(url))
            .collect())
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        if !self.def.config.has_tags {
            return Ok(FilterOptions::default());
        }
        let doc = self.base.get_doc("/").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("div#navbar-main a.navbar-item")
                .iter()
                .map(|a| {
                    let href = a.attr("href");
                    self.base.tag(href.strip_prefix('/').unwrap_or(href), a.text())
                })
                .collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::doc;

    #[test]
    fn list_and_details() {
        let p: Gallery = super::super::testing::from_pack(HAND_PACK, "KIUTAKU");
        let row = r#"<a class="pagination-link is-current">2</a><div class="items-row"><div class="page-header"><a class="item-link" href="/a-1">A</a></div>
            <div class="item-thumb"><img src="https://c/1.jpg"></div><div class="item-tags"><a class="tag" href="/tag/x-1">X</a></div></div>"#;
        let list = p
            .parse_list(&doc(&format!(
                "<head><title>Site page 2 of 9</title></head>{row}"
            )))
            .unwrap();
        assert_eq!(list[0].tags[0].key, "tag/x-1");
        let past_the_end = format!("<head><title>Site page 3 of 9</title></head>{row}");
        assert!(p.parse_list(&doc(&past_the_end)).unwrap().is_empty());
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<div class="article-info">Info <small>10:20 05-01-2024</small></div>
                <nav class="pagination"><a class="pagination-link" href="/a-1?page=1">1</a><a class="pagination-link" href="/a-1?page=2">2</a></nav>"#),
            )
            .unwrap();
        let c = m.chapters.unwrap();
        assert_eq!((c.len(), c[1].url.as_str()), (2, "/a-1?page=2"));
        assert!(c[0].upload_date > 0);
    }
}
