//! HentaiCrot and PixHentai, two sites with the same theme. Port of
//! `site/id/HentaiCrot.kt` and `site/id/PixHentai.kt`.

use crate::sites::prelude::*;

pub static HENTAICROT: SourceInfo =
    SourceInfo::new("HENTAICROT", "HentaiCrot", "id").content_type(ContentType::Hentai);
pub static PIXHENTAI: SourceInfo =
    SourceInfo::new("PIXHENTAI", "PixHentai", "id").content_type(ContentType::Hentai);

pub struct HentaiCrot {
    base: ParserBase,
    paged: PagedState,
    /// Path of the tag pages.
    tag_path: &'static str,
}

impl HentaiCrot {
    pub fn main_site(ctx: ParserContext) -> Self {
        Self::new(ctx, &HENTAICROT, &["hentaicrot.com"], "category")
    }

    pub fn pix_hentai(ctx: ParserContext) -> Self {
        Self::new(ctx, &PIXHENTAI, &["pixhentai.com"], "genre")
    }

    fn new(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        tag_path: &'static str,
    ) -> Self {
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::new(8),
            tag_path,
        }
    }

    fn parse_list(&self, doc: &Document) -> Vec<Manga> {
        doc.select("div#content article")
            .into_iter()
            .filter_map(|div| {
                Some(
                    self.base.manga(
                        div.select_first("a")?.attr("href"),
                        div.select_first("h2").map(|e| e.text()).unwrap_or_default(),
                        div.select_first("img")
                            .and_then(|i| i.src())
                            .map(|src| src.replace("-200x285", "")),
                    ),
                )
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Manga {
        let item = |label: &str| {
            doc.select_first(&format!("div.entry-content ul li:contains({label}) em"))
                .and_then(|e| e.text_or_null())
        };
        Manga {
            description: doc.select_first("div.entry-content p").map(|e| e.html()),
            alt_titles: item("Alternative Name(s) :").into_iter().collect(),
            authors: item("Artists :").into_iter().collect(),
            state: None,
            chapters: Some(vec![MangaChapter {
                id: manga.id,
                ..self.base.chapter(
                    &self.base.absolute_url(&manga.url),
                    Some(manga.title.clone()),
                    1.0,
                )
            }]),
            ..manga.clone()
        }
    }
}

#[async_trait]
impl MangaParser for HentaiCrot {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Updated]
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
        let path = match (filter.query(), one_or_err(&filter.tags)?) {
            (Some(q), _) => format!("/page/{page}/?s={}", url_encoded(q)),
            (None, Some(tag)) => format!("/{}/{}/page/{page}/", self.tag_path, tag.key),
            (None, None) => format!("/page/{page}/"),
        };
        let list = self.parse_list(&self.base.get_doc(&path).await?);
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        Some(link.to_string())
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        Ok(self.parse_details(manga, &self.base.get_doc(&manga.url).await?))
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.base
            .get_doc(&chapter.url)
            .await?
            .select(".thumbnail img, figure.gallery-item img")
            .into_iter()
            .map(|img| Ok(self.base.page(img.require_src()?)))
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("ul.megamenu li")
                .iter()
                .filter_map(|li| li.select_first("a"))
                .map(|a| self.base.tag(last_path_segment(a.attr("href")), a.text()))
                .collect(),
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
        let p = HentaiCrot::pix_hentai(ctx());
        let list = p.parse_list(&doc(
            r#"<div id="content"><article><a href="https://pixhentai.com/a/"><img src="https://c/a-200x285.jpg"></a><h2>A</h2></article></div>"#,
        ));
        assert_eq!(list[0].cover_url.as_deref(), Some("https://c/a.jpg"));
        let m = p.parse_details(
            &list[0],
            &doc(r#"<div class="entry-content"><p>Text</p><ul><li>Alternative Name(s) : <em>B</em></li><li>Artists : <em>Ann</em></li></ul></div>"#),
        );
        assert_eq!((m.alt_titles[0].as_str(), m.authors[0].as_str()), ("B", "Ann"));
        assert_eq!(m.chapters.unwrap()[0].url, "https://pixhentai.com/a/");
    }
}
