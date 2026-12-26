//! XoxoComics. Port of `site/wpcomics/en/XoxoComics.kt`, which overrides nearly all of
//! `WpComicsParser.kt`; it is the only live WpComics source left to port.

use crate::sites::prelude::*;
use crate::util::chapters::ChaptersBuilder;

pub static SOURCE: SourceInfo =
    SourceInfo::new("XOXOCOMICS", "XoxoComics", "en").content_type(ContentType::Comics);

const DOMAINS: &[&str] = &["xoxocomic.com"];

const ONGOING: &[&str] = &["Ongoing", "Updating"];
const FINISHED: &[&str] = &["Complete", "Completed"];

pub struct XoxoComics {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl XoxoComics {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(36),
            date_format: DateFormat::new("MM/dd/yyyy", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let root = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            return Ok(format!(
                "{root}/search-comic?keyword={}&page={page}",
                url_encoded(q)
            ));
        }
        let state = one_or_err(&filter.states)?;
        let section = match (one_or_err(&filter.tags)?, state) {
            (Some(tag), _) => Some(format!("/{}-comic", tag.key)),
            (None, Some(MangaState::Ongoing)) => Some("/ongoing-comic".to_owned()),
            (None, Some(MangaState::Finished)) => Some("/completed-comic".to_owned()),
            (None, Some(_)) => Some("/comic-list".to_owned()),
            (None, None) => None,
        };
        let path = match (section, order) {
            (Some(s), SortOrder::Popularity) => s + "/popular",
            (Some(s), SortOrder::Newest) => s + "/newest",
            (Some(s), SortOrder::Alphabetical) => s,
            (Some(s), _) => s + "/latest",
            (None, SortOrder::Popularity) => "/popular-comic".to_owned(),
            (None, SortOrder::Newest) => "/new-comic".to_owned(),
            (None, SortOrder::Alphabetical) => "/comic-list".to_owned(),
            (None, _) => "/comic-update".to_owned(),
        };
        Ok(format!("{root}{path}?page={page}"))
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        // Popular (article.item), ongoing/completed (div.item) and list (li.row) layouts.
        doc.select("div.items article.item, div.row div.item, li.row")
            .into_iter()
            .map(|el| {
                let a = ["figcaption h3 a", "h3 a", "a"]
                    .iter()
                    .find_map(|css| el.select_first(css))
                    .ok_or_else(|| Error::parse("Could not find main link", doc.url().as_str()))?;
                let cover = el.select_first("img").and_then(|img| {
                    ["data-original", "data-src", "src"]
                        .iter()
                        .find(|name| img.has_attr(name))
                        .and_then(|name| img.attr_or_null(name))
                        .filter(|src| !src.contains("data:image"))
                });
                Ok(self.base.manga(&a.attr_as_relative_url("href")?, a.text(), cover))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let state = doc
            .select_first("div.col-info li.status p:not(.name)")
            .map(|e| e.text())
            .unwrap_or_default();
        Ok(Manga {
            tags: doc
                .select("div.col-info li.kind p:not(.name) a, li.kind p.col-xs-8 a")
                .iter()
                .map(|a| {
                    self.base
                        .tag(last_path_segment(a.attr("href")), to_title_case(&a.text()))
                })
                .collect(),
            description: Some(doc.select_first_or_err("div.detail-content p")?.html()),
            authors: non_empty(Some(elements_text(
                &doc.select("div.col-info li.author p:not(.name), li.author p.col-xs-8"),
            )))
            .into_iter()
            .collect(),
            state: if ONGOING.contains(&state.as_str()) {
                Some(MangaState::Ongoing)
            } else if FINISHED.contains(&state.as_str()) {
                Some(MangaState::Finished)
            } else {
                None
            },
            ..manga.clone()
        })
    }

    fn parse_chapters(&self, doc: &Document) -> Result<Vec<MangaChapter>> {
        map_chapters(
            &doc.select("#nt_listchapter nav ul li:not(.heading)"),
            false,
            |_, li| {
                let a = li.select_first_or_err("a")?;
                let date = li.select_first("div.col-xs-3").map(|e| e.text());
                Ok(Some(MangaChapter {
                    upload_date: self.date_format.parse_safe(date.as_deref()),
                    ..self.base.chapter(a.attr("href"), Some(a.text()), 0.0)
                }))
            },
        )
    }

    async fn load_chapters(&self, url: &str) -> Result<Vec<MangaChapter>> {
        let mut all = ChaptersBuilder::default();
        for page in 1.. {
            let doc = self.base.get_doc(&format!("{url}?page={page}")).await?;
            let mut added = false;
            for chapter in self.parse_chapters(&doc)? {
                added |= all.add(Some(chapter));
            }
            // Upstream stops at an empty page only; a repeated page would loop forever.
            if !added {
                break;
            }
        }
        all.reverse();
        let mut chapters = all.into_vec();
        for (i, chapter) in chapters.iter_mut().enumerate() {
            chapter.number = i as f32 + 1.0;
        }
        Ok(chapters)
    }
}

#[async_trait]
impl MangaParser for XoxoComics {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Newest,
            SortOrder::Popularity,
            SortOrder::Alphabetical,
        ]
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
        let list = self.parse_list(&self.base.get_doc(&self.list_url(page, order, filter)?).await?)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let url = self.base.absolute_url(&manga.url);
        let details = self.parse_details(manga, &self.base.get_doc(&url).await?)?;
        Ok(Manga {
            chapters: Some(self.load_chapters(&url).await?),
            ..details
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let url = self.base.absolute_url(&chapter.url) + "/all";
        Ok(self
            .base
            .get_doc(&url)
            .await?
            .select("img[data-original]")
            .into_iter()
            .filter_map(|img| img.attr_or_null("data-original"))
            .map(|url| self.base.page(url.replace(['[', ']'], "")))
            .collect())
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/comic-list").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("div.genres ul li:not(.active)")
                .iter()
                .filter_map(|li| li.select_first("a"))
                .map(|a| self.base.tag(last_path_segment(a.attr("href")), a.text()))
                .collect(),
            available_states: [MangaState::Ongoing, MangaState::Finished].into(),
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
        let p = XoxoComics::new(ctx());
        let list = p
            .parse_list(&doc(r#"<div class="items"><article class="item"><img src="data:image/png" data-original="https://c/1.jpg"><figure><figcaption><h3><a href="https://site.test/comic/a">A</a></h3></figcaption></figure></article></div>"#))
            .unwrap();
        assert_eq!(list[0].url, "/comic/a");
        assert_eq!(list[0].cover_url.as_deref(), Some("https://c/1.jpg"));
        let page = doc(
            r#"<div class="col-info"><ul><li class="status"><p class="name">Status</p><p>Ongoing</p></li></ul></div><div class="detail-content"><p>Text</p></div>
            <div id="nt_listchapter"><nav><ul><li class="heading"></li><li><a href="https://site.test/comic/a/1">#1</a><div class="col-xs-3">03/05/2024</div></li></ul></nav></div>"#,
        );
        assert_eq!(
            p.parse_details(&list[0], &page).unwrap().state,
            Some(MangaState::Ongoing)
        );
        assert_eq!(p.parse_chapters(&page).unwrap()[0].upload_date, 1_709_596_800_000);
    }
}
