//! MissKon. Port of `site/all/Misskon.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("MISSKON", "MissKon", "").content_type(ContentType::Other);

const DOMAINS: &[&str] = &["misskon.com"];

pub struct Misskon {
    base: ParserBase,
    paged: PagedState,
}

impl Misskon {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(24),
        }
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("article.item-list")
            .into_iter()
            .map(|article| {
                let title = article.select_first_or_err(".post-box-title")?;
                Ok(Manga {
                    content_rating: Some(ContentRating::Adult),
                    ..self.base.manga(
                        &title.select_first_or_err("a")?.attr_as_relative_url("href")?,
                        title.text(),
                        article
                            .select_first(".post-thumbnail img")
                            .and_then(|i| i.attr_as_absolute_url_or_null("data-src")),
                    )
                })
            })
            .collect()
    }

    fn parse_images(&self, doc: &Document) -> Vec<MangaPage> {
        doc.select("div.post-inner > div.entry > p > img")
            .iter()
            .filter_map(|img| img.attr_as_absolute_url_or_null("data-src"))
            .map(|url| self.base.page(url))
            .collect()
    }

    /// The images of a gallery's first page and the URLs of its other pages.
    fn parse_first_page(&self, doc: &Document) -> (Vec<MangaPage>, Vec<String>) {
        let root = doc
            .select_first("link[rel=canonical]")
            .and_then(|l| l.attr_as_absolute_url_or_null("href"))
            .unwrap_or_else(|| doc.url().to_string());
        let rest = doc
            .select("div.post-inner div.page-link:nth-child(1) .post-page-numbers")
            .iter()
            .skip(1)
            .map(|link| format!("{root}{}/", link.text()))
            .collect();
        (self.parse_images(doc), rest)
    }
}

#[async_trait]
impl MangaParser for Misskon {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Updated, SortOrder::Popularity]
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
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let path = match filter.query() {
            Some(q) => format!("/page/{page}/?s={}", url_encoded(q)),
            // The popular list has one page; upstream repeats it for every offset.
            None if order == SortOrder::Popularity && page > 1 => return Ok(Vec::new()),
            None if order == SortOrder::Popularity => "/top3/".to_owned(),
            None => format!("/page/{page}"),
        };
        let list = self.parse_list(&self.base.get_doc(&path).await?)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let doc = self.base.get_doc(&manga.url).await?;
        Ok(Manga {
            tags: doc
                .select_first_or_err("article > .post-inner")?
                .select(".post-tag > a")
                .iter()
                .map(|a| self.base.tag(a.text().to_lowercase(), a.text()))
                .collect(),
            chapters: Some(vec![MangaChapter {
                id: manga.id,
                ..self.base.chapter(&manga.url, Some("Oneshot".to_owned()), 1.0)
            }]),
            ..manga.clone()
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let (mut pages, rest) = {
            let doc = self.base.get_doc(&chapter.url).await?;
            self.parse_first_page(&doc)
        };
        for url in rest {
            pages.extend(self.parse_images(&self.base.get_doc(&url).await?));
        }
        Ok(pages)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn list_and_pages() {
        let p = Misskon::new(ctx());
        let list = p
            .parse_list(&doc(r#"<article class="item-list"><h2 class="post-box-title"><a href="https://site.test/a/">A</a></h2><div class="post-thumbnail"><img data-src="/a.jpg"></div></article>"#))
            .unwrap();
        assert_eq!(
            (list[0].url.as_str(), list[0].cover_url.as_deref()),
            ("/a/", Some("https://site.test/a.jpg"))
        );
        let (pages, rest) = p.parse_first_page(&doc(
            r#"<link rel="canonical" href="https://site.test/a/"><div class="post-inner"><div class="entry"><div class="page-link"><span class="post-page-numbers">1</span><a class="post-page-numbers">2</a></div><p><img data-src="/1.jpg"></p></div></div>"#,
        ));
        assert_eq!(
            (pages.len(), rest),
            (1, vec!["https://site.test/a/2/".to_owned()])
        );
    }
}
