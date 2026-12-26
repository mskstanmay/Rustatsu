//! Scantrad Union (HTML). Port of `site/fr/ScantradUnion.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("SCANTRADUNION", "ScantradUnion", "fr");

const DOMAINS: &[&str] = &["scantrad-union.com"];

pub struct ScantradUnion {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl ScantradUnion {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS)
                .with_user_agent(rustatsu_net::user_agents::CHROME_DESKTOP),
            paged: PagedState::new(10),
            date_format: DateFormat::new("dd-MM-yyyy", "fr"),
        }
    }

    /// `None` when there is no such page (the "updated" list is a single page).
    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<Option<String>> {
        let root = format!("https://{}", self.domain());
        Ok(Some(if let Some(q) = filter.query() {
            format!("{root}/page/{page}/?s={}", url_encoded(q))
        } else if let Some(tag) = one_or_err(&filter.tags)? {
            format!("{root}/tag/{}/page/{page}/", tag.key)
        } else if order == SortOrder::Alphabetical {
            format!("{root}/manga/page/{page}/")
        } else if page > 1 {
            return Ok(None);
        } else {
            root
        }))
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        let (items, link, title, image) = match doc.element_by_id("dernierschapitres") {
            Some(root) => (
                root.select("div.colonne"),
                "a.index-top4-a",
                ".carteinfos a",
                "img.attachment-thumbnail",
            ),
            None => (
                doc.select_first_or_err("#main")?.select("article.post-outer"),
                "a.thumb-link",
                ".index-post-header a",
                "img",
            ),
        };
        items
            .into_iter()
            .map(|el| {
                Ok(self.base.manga(
                    &el.select_first_or_err(link)?.attr_as_relative_url("href")?,
                    elements_text(&el.select(title)),
                    el.select_first(image)
                        .map(|i| i.attr_as_absolute_url("src"))
                        .transpose()?,
                ))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let root = doc.select_first_or_err("#main")?;
        let read_url = format!("https://{}/read/", self.domain());
        let chapters = map_chapters(&root.select("div.chapter-list li"), true, |i, li| {
            let href = li
                .select("a")
                .into_iter()
                .filter_map(|a| a.attr_as_absolute_url_or_null("href"))
                .find(|h| h.contains(&read_url))
                .ok_or_else(|| Error::parse("Chapter link not found", doc.url().as_str()))?;
            let date = li
                .select_first(".name-chapter")
                .and_then(|e| e.children().get(2).map(Element::text));
            // Deviation: upstream has this check inverted and never shows the real name.
            let name = non_empty(Some(elements_text(&li.select(".chapter-name"))))
                .unwrap_or_else(|| format!("Chapter {i}"));
            Ok(Some(MangaChapter {
                upload_date: self.date_format.parse_safe(date.as_deref()),
                ..self.base.chapter(&href, Some(name), i as f32)
            }))
        })?;
        Ok(Manga {
            alt_titles: root
                .select_first(".divider2:contains(Noms associés :)")
                .and_then(|e| e.text_or_null())
                .into_iter()
                .collect(),
            state: match root
                .select(".label.label-primary")
                .get(2)
                .map(Element::text)
                .as_deref()
            {
                Some("En cours") => Some(MangaState::Ongoing),
                Some("Terminé" | "Abondonné" | "One Shot") => Some(MangaState::Finished),
                _ => None,
            },
            tags: root
                .select("div.project-details a[href*=tag]")
                .iter()
                .map(|a| {
                    self.base
                        .tag(last_path_segment(a.attr("href")), to_title_case(&a.text()))
                })
                .collect(),
            authors: non_empty(Some(elements_text(
                &root.select("div.project-details a[href*=auteur]"),
            )))
            .into_iter()
            .collect(),
            description: root.select_first("p.sContent").map(|e| e.html()),
            chapters: Some(chapters),
            ..manga.clone()
        })
    }
}

#[async_trait]
impl MangaParser for ScantradUnion {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Alphabetical, SortOrder::Updated]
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
        let Some(url) = self.list_url(page, order, filter)? else {
            return Ok(Vec::new());
        };
        let list = self.parse_list(&self.base.get_doc(&url).await?)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let doc = self.base.get_doc(&chapter.url).await?;
        doc.select_first_or_err("#webtoon")?
            .select("img")
            .into_iter()
            .map(|i| {
                i.attr_as_relative_url_or_null("data-src")
                    .or_else(|| i.attr_as_relative_url_or_null("src"))
                    .map(|url| self.base.page(url))
                    .ok_or_else(|| Error::parse("Image src not found", &chapter.url))
            })
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/").await?;
        let selects = doc.select(".asp_gochosen");
        let genres = selects
            .get(1)
            .ok_or_else(|| Error::parse("Genre list not found", doc.url().as_str()))?;
        Ok(FilterOptions {
            available_tags: genres
                .select("option")
                .iter()
                .map(|o| {
                    let title = o.text();
                    self.base.tag(title.to_lowercase().replace(' ', "-"), title)
                })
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
        let p = ScantradUnion::new(ctx());
        let list = p
            .parse_list(&doc(
                r#"<div id="main"><article class="post-outer"><a class="thumb-link" href="/manga/a/"><img src="/a.jpg"></a>
                <div class="index-post-header"><a>A</a></div></article></div>"#,
            ))
            .unwrap();
        assert_eq!((list[0].title.as_str(), list[0].url.as_str()), ("A", "/manga/a/"));
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<div id="main"><span class="label label-primary">1</span><span class="label label-primary">2</span>
                <span class="label label-primary">En cours</span><div class="chapter-list"><li><div class="name-chapter"><span>#2</span>
                <span class="chapter-name">Deux</span><span>05-03-2024</span></div><a href="https://scantrad-union.com/read/2">lire</a></li>
                <li><a href="https://scantrad-union.com/read/1">lire</a></li></div></div>"#),
            )
            .unwrap();
        assert_eq!(m.state, Some(MangaState::Ongoing));
        let c = m.chapters.unwrap();
        assert_eq!(c[0].title.as_deref(), Some("Chapter 0"));
        assert_eq!(c[1].title.as_deref(), Some("Deux"));
        assert!(c[1].upload_date > 0);
    }
}
