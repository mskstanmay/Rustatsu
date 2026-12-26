//! CloneManga (HTML, one page of titles). Port of `site/en/CloneMangaParser.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("CLONEMANGA", "CloneManga", "en");

const DOMAINS: &[&str] = &["manga.clone-army.org"];

pub struct CloneManga {
    base: ParserBase,
}

impl CloneManga {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
        }
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        let mut out = Vec::new();
        for item in doc.select(".comicPreviewContainer") {
            let style = item
                .select_first_or_err(".comicPreview")?
                .style_value_or_null("background");
            let (Some(a), Some(title)) = (item.select_first("a"), item.select_first("h3")) else {
                continue;
            };
            let cover = style.as_deref().and_then(|s| {
                let path = &s[s.find("site/themes")?..];
                Some(format!("https://{}/{}", self.domain(), &path[..path.find(')')?]))
            });
            out.push(Manga {
                authors: ["Dan Kim".to_owned()].into(),
                ..self
                    .base
                    .manga(&a.attr_as_relative_url("href")?, title.text(), cover)
            });
        }
        Ok(out)
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        static PAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new("&page=(.*)&lang=").expect("regex"));
        let series = doc.url().as_str();
        // The fourth link in the fourth script points at the last page.
        let last: i32 = doc
            .select("script")
            .get(3)
            .and_then(|s| {
                PAGE.captures_iter(&s.data())
                    .nth(3)?
                    .get(1)?
                    .as_str()
                    .parse()
                    .ok()
            })
            .ok_or_else(|| Error::parse("Cannot find the number of pages", series))?;
        Ok(Manga {
            chapters: Some(
                (0..=last)
                    .map(|i| {
                        self.base
                            .chapter(&format!("{series}&page={i}"), None, i as f32 + 1.0)
                    })
                    .collect(),
            ),
            ..manga.clone()
        })
    }
}

#[async_trait]
impl MangaParser for CloneManga {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Popularity]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities::default()
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![self.base.domain_key.clone(), self.base.user_agent_key.clone()]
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
        self.parse_list(&self.base.get_doc("/viewer_landing.php").await?)
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        Some(format!("viewer.php?{}", link.query()?))
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.public_url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let doc = self.base.get_doc(&chapter.url).await?;
        let url = doc
            .select_first_or_err(".subsectionContainer")?
            .select_first_or_err("img")?
            .attr_as_absolute_url("src")?;
        Ok(vec![self.base.page(url)])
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
        let p = CloneManga::new(ctx());
        let list = p
            .parse_list(&doc(
                r#"<div class="comicPreviewContainer"><div class="comicPreview" style="background:url(site/themes/a.jpg) top"></div>
                <h3>A</h3><a href="/viewer.php?start=1&series=a">Read</a></div>"#,
            ))
            .unwrap();
        assert_eq!(
            list[0].cover_url.as_deref(),
            Some("https://manga.clone-army.org/site/themes/a.jpg")
        );
        let links = "x='&page=1&lang=';\nx='&page=2&lang=';\nx='&page=3&lang=';\nx='&page=2&lang=';";
        let html = format!("<script></script><script></script><script></script><script>{links}</script>");
        let c = p.parse_details(&list[0], &doc(&html)).unwrap().chapters.unwrap();
        assert_eq!(c.len(), 3);
        assert_eq!(c[2].url, "https://site.test/page&page=2");
    }
}
