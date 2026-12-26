//! ReadOnePiece (HTML, one page of titles). Port of `site/en/ReadOnePiece.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("READONEPIECE", "ReadOnePiece", "en");

const DOMAINS: &[&str] = &["ww11.readonepiece.com"];

pub struct ReadOnePiece {
    base: ParserBase,
}

impl ReadOnePiece {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
        }
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        Ok(doc
            .select_first_or_err("nav ul")?
            .select("li")
            .into_iter()
            .filter_map(|li| {
                let a = li.select_first("a")?;
                let href = a.attr_as_relative_url_or_null("href").filter(|h| h != "/")?;
                Some(Manga {
                    public_url: to_absolute_url(&href, a.host().unwrap_or(&self.domain())),
                    ..self.base.manga(&href, a.text(), None)
                })
            })
            .collect())
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let content = doc
            .select_first_or_err("div>div.container.px-3")?
            .select_first_or_err("div")?;
        let info = content.select_first_or_err("div.w-full.mb-3")?;
        let list = content.select_first_or_err("div.w-full:not(.mb-3)")?;
        Ok(Manga {
            cover_url: info
                .select_first("img")
                .and_then(|i| i.attr_as_absolute_url_or_null("src")),
            description: info
                .select_first("div.text-text-muted")
                .and_then(|e| e.text_or_null()),
            chapters: Some(
                list.select_or_err("div.bg-bg-secondary.p-3")?
                    .iter()
                    .rev()
                    .filter_map(|div| {
                        let a = div.select_first("a")?;
                        let href = a.attr_as_relative_url_or_null("href")?;
                        let number = substring_after_last(&a.text(), " ").parse().unwrap_or(0.0);
                        let title = div.select_first("div.text-xs").map(|e| e.text());
                        Some(self.base.chapter(&href, title, number))
                    })
                    .collect(),
            ),
            ..manga.clone()
        })
    }
}

#[async_trait]
impl MangaParser for ReadOnePiece {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Relevance]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities::default()
    }

    async fn get_list(
        &self,
        offset: usize,
        _order: SortOrder,
        _filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        if offset > 0 {
            return Ok(Vec::new());
        }
        self.parse_list(&self.base.get_doc("/").await?)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        Ok(self
            .base
            .get_doc(&chapter.url)
            .await?
            .select_first_or_err("div#top>div.my-3>div.js-pages-container")?
            .select("div.text-center img")
            .into_iter()
            .filter_map(|i| i.attr_as_relative_url_or_null("src"))
            .map(|url| self.base.page(url))
            .collect())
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
    fn list_and_details() {
        let p = ReadOnePiece::new(ctx());
        let list = p
            .parse_list(&doc(
                r#"<nav><ul><li><a href="/">Home</a></li><li><a href="/manga/one-piece/">One Piece</a></li></ul></nav>"#,
            ))
            .unwrap();
        assert_eq!(list.len(), 1);
        let m = p
            .parse_details(
                &list[0],
                &doc(
                    r#"<div><div class="container px-3"><div><div class="w-full mb-3"><div class="text-text-muted">Pirates</div></div>
                <div class="w-full"><div class="bg-bg-secondary p-3"><a href="/chapter/2">One Piece, Chapter 2</a><div class="text-xs">Two</div></div>
                <div class="bg-bg-secondary p-3"><a href="/chapter/1">One Piece, Chapter 1</a></div></div></div></div></div>"#,
                ),
            )
            .unwrap();
        let c = m.chapters.unwrap();
        assert_eq!((c[1].number, c[1].title.as_deref()), (2.0, Some("Two")));
        assert_eq!(c[0].url, "/chapter/1");
    }
}
