//! DemonicScans (HTML). Port of `site/en/DemonicScans.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("DEMONICSCANS", "DemonicScans", "en");

const DOMAINS: &[&str] = &["demonicscans.org"];

const TAGS: &[(&str, &str)] = &[
    ("Action", "1"),
    ("Adventure", "2"),
    ("Comedy", "3"),
    ("Cooking", "34"),
    ("Doujinshi", "25"),
    ("Drama", "4"),
    ("Ecchi", "19"),
    ("Fantasy", "5"),
    ("Gender Bender", "30"),
    ("Harem", "10"),
    ("Historical", "28"),
    ("Horror", "8"),
    ("Isekai", "33"),
    ("Josei", "31"),
    ("Martial Arts", "6"),
    ("Mature", "22"),
    ("Mecha", "32"),
    ("Mystery", "15"),
    ("One Shot", "26"),
    ("Psychological", "11"),
    ("Romance", "12"),
    ("School Life", "13"),
    ("Sci-fi", "16"),
    ("Seinen", "17"),
    ("Shoujo", "14"),
    ("Shoujo Ai", "23"),
    ("Shounen", "7"),
    ("Shounen Ai", "29"),
    ("Slice of Life", "21"),
    ("Smut", "27"),
    ("Sports", "20"),
    ("Supernatural", "9"),
    ("Tragedy", "18"),
    ("Webtoons", "24"),
];

/// Which of the site's three result layouts a list request returns.
#[derive(Clone, Copy, PartialEq)]
enum Layout {
    Search,
    Newest,
    Advanced,
}

pub struct DemonicScans {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl DemonicScans {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(25),
            date_format: DateFormat::new("yyyy-MM-dd", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> (String, Layout) {
        let root = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            // Deviation: upstream does not encode the query, which breaks on `&` and `#`.
            return (
                format!("{root}/search.php?manga={}", url_encoded(q)),
                Layout::Search,
            );
        }
        let sort = match order {
            SortOrder::Newest if filter.tags.is_empty() => {
                return (format!("{root}/lastupdates.php?list={page}"), Layout::Newest);
            }
            SortOrder::Alphabetical if filter.tags.is_empty() => "NAME ASC",
            SortOrder::AlphabeticalDesc if filter.tags.is_empty() => "NAME DESC",
            _ => "VIEWS DESC",
        };
        let genres: String = filter
            .tags
            .iter()
            .map(|t| format!("&genre[]={}", t.key))
            .collect();
        (
            format!("{root}/advanced.php?list={page}&status=all&orderby={sort}{genres}"),
            Layout::Advanced,
        )
    }

    fn absolute(&self, url: &str) -> String {
        if url.to_ascii_lowercase().starts_with("http") {
            url.to_owned()
        } else {
            format!("https://{}/{}", self.domain(), url.trim_start_matches('/'))
        }
    }

    fn parse_list(&self, doc: &Document, layout: Layout) -> Result<Vec<Manga>> {
        let selector = match layout {
            Layout::Search => "body > a[href]",
            Layout::Newest => "div#updates-container > div.updates-element",
            Layout::Advanced => "div#advanced-content > div.advanced-element",
        };
        doc.select(selector)
            .into_iter()
            .map(|el| {
                let (anchor, title, image) = match layout {
                    Layout::Search => (
                        el,
                        el.select_first("div.seach-right > div").map(|e| e.text()),
                        el.select_first("img"),
                    ),
                    Layout::Newest => {
                        let a = el.select_first_or_err("div.updates-element-info a")?;
                        (a, Some(a.own_text()), el.select_first("div.thumb img"))
                    }
                    Layout::Advanced => {
                        let a = el.select_first_or_err("a")?;
                        (
                            a,
                            el.select_first("h1").map(|e| e.own_text()),
                            a.select_first("img"),
                        )
                    }
                };
                Ok(self.base.manga(
                    &self.absolute(anchor.attr("href")),
                    title.unwrap_or_default(),
                    image.map(|i| self.absolute(i.attr("src"))),
                ))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let info = doc.select_first("div#manga-info-container");
        let text = |css: &str| info.and_then(|i| i.select_first(css));
        // `div#manga-info-stats > div:has(> li:eq(0):contains(name)) > li:eq(1)`
        let stat = |name: &str| {
            info?
                .select("div#manga-info-stats > div")
                .into_iter()
                .map(|d| d.children())
                .find(|c| c.first().is_some_and(|li| li.text().contains(name)))?
                .get(1)?
                .text_or_null()
        };
        let chapters = map_chapters(&doc.select("div#chapters-list a.chplinks"), true, |i, a| {
            Ok(Some(MangaChapter {
                upload_date: self
                    .date_format
                    .parse_safe(a.select_first("span").map(|e| e.text()).as_deref()),
                ..self
                    .base
                    .chapter(&self.absolute(a.attr("href")), Some(a.own_text()), i as f32 + 1.0)
            }))
        })?;
        Ok(Manga {
            title: text("h1.big-fat-titles")
                .map(|e| e.own_text())
                .unwrap_or_default(),
            cover_url: text("div#manga-page img").and_then(|i| i.attr_as_absolute_url_or_null("src")),
            tags: info
                .map(|i| i.select("div.genres-list > li"))
                .unwrap_or_default()
                .iter()
                .filter_map(Element::text_or_null)
                .map(|t| {
                    let title = to_title_case(&t.to_lowercase().replace(' ', "-"));
                    self.base.tag(t, title)
                })
                .collect(),
            description: text("div#manga-info-rightColumn > div > div.white-font")
                .and_then(|e| e.text_or_null()),
            state: match stat("Status").as_deref() {
                Some("Ongoing") => Some(MangaState::Ongoing),
                Some("Completed") => Some(MangaState::Finished),
                _ => None,
            },
            authors: stat("Author").into_iter().collect(),
            chapters: Some(chapters),
            ..manga.clone()
        })
    }
}

#[async_trait]
impl MangaParser for DemonicScans {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Newest,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_search_with_filters_supported: true,
            is_multiple_tags_supported: true,
            ..FilterCapabilities::default()
        }
    }

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let (url, layout) = self.list_url(page, order, filter);
        let list = self.parse_list(&self.base.get_doc(&url).await?, layout)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.base
            .get_doc(&chapter.url)
            .await?
            .select("div > img.imgholder")
            .into_iter()
            .map(|img| Ok(self.base.page(img.require_src()?)))
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_tags: static_tags(&self.base, TAGS),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn list_layouts_and_details() {
        let p = DemonicScans::new(ctx());
        let newest = p
            .parse_list(
                &doc(
                    r#"<div id="updates-container"><div class="updates-element"><div class="thumb"><img src="/t.jpg"></div>
                <div class="updates-element-info"><h2><a href="/manga/A">A title</a></h2></div></div></div>"#,
                ),
                Layout::Newest,
            )
            .unwrap();
        assert_eq!(newest[0].url, "https://demonicscans.org/manga/A");
        assert_eq!(newest[0].title, "A title");
        let m = p
            .parse_details(
                &newest[0],
                &doc(r#"<div id="manga-info-container"><h1 class="big-fat-titles">A</h1><div class="genres-list"><li>Martial Arts</li></div>
                <div id="manga-info-stats"><div><li>Author</li><li>Who</li></div><div><li>Status</li><li>Ongoing</li></div></div></div>
                <div id="chapters-list"><a class="chplinks" href="/c/2">Chapter 2<span>2024-02-02</span></a><a class="chplinks" href="/c/1">Chapter 1</a></div>"#),
            )
            .unwrap();
        assert_eq!(m.authors.first().map(String::as_str), Some("Who"));
        assert_eq!(m.state, Some(MangaState::Ongoing));
        assert_eq!(m.tags[0].title, "Martial-arts");
        let chapters = m.chapters.unwrap();
        assert_eq!(chapters[1].title.as_deref(), Some("Chapter 2"));
        assert_eq!(chapters[1].number, 2.0);
        assert!(chapters[1].upload_date > 0);
    }
}
