//! MuitoHentai. Port of `site/pt/MuitoHentai.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo =
    SourceInfo::new("MUITOHENTAI", "MuitoHentai", "pt").content_type(ContentType::Hentai);

const DOMAINS: &[&str] = &["www.muitohentai.com"];

pub struct MuitoHentai {
    base: ParserBase,
    paged: PagedState,
}

impl MuitoHentai {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(24),
        }
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select_first_or_err("#archive-content")?
            .select("article")
            .into_iter()
            .map(|div| {
                Ok(self.base.manga(
                    &div.select_first_or_err("a")?.attr_as_absolute_url("href")?,
                    div.select_last("h3").map(|e| e.text()).unwrap_or_default(),
                    div.select_first("img").and_then(|i| i.src()),
                ))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        Ok(Manga {
            description: Some(
                doc.select_first_or_err(".backgroundpost:contains(Sinopse)")?
                    .html(),
            ),
            tags: doc
                .select("a.genero_btn")
                .iter()
                .map(|a| self.base.tag(last_path_segment(a.attr("href")), a.text()))
                .collect(),
            chapters: Some(map_chapters(
                &doc.select(".backgroundpost h3 a"),
                false,
                |i, a| {
                    Ok(Some(self.base.chapter(
                        &a.attr_as_absolute_url("href")?,
                        Some(a.text()),
                        i as f32 + 1.0,
                    )))
                },
            )?),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        let root = format!("https://{}/", self.domain());
        let script = doc.select_first_or_err("script:containsData(var arr =)")?.data();
        Ok(substring_before(substring_after(&script, "var arr = ["), "];")
            .replace('"', "")
            .split(',')
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(|url| {
                // Ids are made from the site-relative form.
                let url = url.strip_prefix(&root).unwrap_or(url);
                let page = self.base.page(url);
                if url.starts_with("https://") {
                    page
                } else {
                    MangaPage {
                        url: format!("{root}{url}"),
                        ..page
                    }
                }
            })
            .collect())
    }
}

#[async_trait]
impl MangaParser for MuitoHentai {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Popularity]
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
            (Some(_), _) if page > 1 => return Ok(Vec::new()),
            (Some(q), _) => format!("/buscar-manga/?q={}", url_encoded(q)),
            (None, Some(tag)) => format!("/mangas/genero/{}/{page}/", tag.key),
            (None, None) => format!("/mangas/{page}/"),
        };
        let list = self.parse_list(&self.base.get_doc(&path).await?)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(&self.base.get_doc(&chapter.url).await?)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/generos-dos-mangas/").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("div.content a.profileSideBar")
                .iter()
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
    fn details_and_pages() {
        let p = MuitoHentai::new(ctx());
        let m = p
            .parse_details(
                &p.base.manga_stub("https://www.muitohentai.com/manga/a/"),
                &doc(r#"<div class="backgroundpost">Sinopse x</div><div class="backgroundpost"><h3><a href="/a/1/">1</a></h3><h3><a href="/a/2/">2</a></h3></div>"#),
            )
            .unwrap();
        assert_eq!(m.chapters.unwrap()[1].url, "https://site.test/a/2/");
        let pages = p
            .parse_pages(&doc(
                r#"<script>var arr = ["https://www.muitohentai.com/i/1.jpg", "https://c/2.jpg", ];</script>"#,
            ))
            .unwrap();
        assert_eq!(pages[0].url, "https://www.muitohentai.com/i/1.jpg");
        assert_eq!((pages[0].id, pages.len()), (p.base.uid("i/1.jpg"), 2));
    }
}
