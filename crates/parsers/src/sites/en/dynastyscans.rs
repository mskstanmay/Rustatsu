//! DynastyScans. Port of `site/en/DynastyScans.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("DYNASTYSCANS", "DynastyScans", "en");

const DOMAINS: &[&str] = &["dynasty-scans.com"];

pub struct DynastyScans {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl DynastyScans {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS)
                .with_user_agent(rustatsu_net::user_agents::CHROME_DESKTOP),
            paged: PagedState::new(117),
            date_format: DateFormat::new("MMM dd yy", "en"),
        }
    }

    fn list_url(&self, page: i32, filter: &MangaListFilter) -> Result<String> {
        let domain = self.domain();
        if let Some(query) = filter.query() {
            return Ok(format!(
                "https://{domain}/search?q={}&classes[]=Series&page={page}",
                url_encoded(query)
            ));
        }
        Ok(match one_or_err(&filter.tags)? {
            Some(tag) => format!("https://{domain}/tags/{}?view=groupings&page={page}", tag.key),
            None => format!("https://{domain}/series?view=cover&page={page}"),
        })
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("li.span2")
            .into_iter()
            .map(|li| {
                Ok(self.base.manga(
                    &li.select_first_or_err("a")?.attr_as_relative_url("href")?,
                    li.select_first_or_err("div.caption")?.text(),
                    li.select_first_or_err("img")?.attr_as_absolute_url_or_null("src"),
                ))
            })
            .collect()
    }

    fn parse_search(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("dl.chapter-list dd")
            .into_iter()
            .map(|dd| {
                let a = dd.select_first_or_err("a")?;
                Ok(Manga {
                    tags: dd
                        .select("span.tags a")
                        .iter()
                        .map(|a| self.base.tag(last_path_segment(a.attr("href")), a.text()))
                        .collect(),
                    ..self.base.manga(&a.attr_as_relative_url("href")?, a.text(), None)
                })
            })
            .collect()
    }

    fn parse_tags(&self, root: &Element) -> OrderedSet<MangaTag> {
        root.select("a")
            .iter()
            .map(|a| {
                self.base
                    .tag(last_path_segment(a.attr("href")), to_title_case(&a.text()))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let root = doc
            .element_by_id("main")
            .ok_or_else(|| Error::parse("Element #main not found", doc.url().as_str()))?;
        let licensed = root
            .select("h4")
            .iter()
            .find(|h4| h4.own_text() == "This manga has been licensed")
            .and_then(Element::next_element_sibling)
            .map(|e| e.html());
        let state = root.select_last("h2.tag-title small").map(|e| e.text());
        Ok(Manga {
            state: match state.as_deref().unwrap_or_default() {
                "— Ongoing" => Some(MangaState::Ongoing),
                "— Completed" | "— Completed and Licensed" => Some(MangaState::Finished),
                "— Dropped" | "— Licensed and Removed" | "— Abandoned" => Some(MangaState::Abandoned),
                "— On Hiatus" => Some(MangaState::Paused),
                _ => None,
            },
            cover_url: root.select_first("img.thumbnail").and_then(|img| img.src()),
            tags: self.parse_tags(&root.select_first_or_err("div.tag-tags")?),
            // Upstream only shows the licence note and ignores the description.
            description: licensed.or_else(|| root.select_first("div.description").map(|e| e.html())),
            chapters: Some(self.parse_chapters(doc)?),
            ..manga.clone()
        })
    }

    fn parse_chapters(&self, doc: &Document) -> Result<Vec<MangaChapter>> {
        map_chapters(&doc.select("dl.chapter-list dd"), false, |i, dd| {
            let a = dd.select_first_or_err("a")?;
            let date = dd
                .select_last("small")
                .map(|e| e.text().replace("released ", "").replace('\'', ""));
            Ok(Some(MangaChapter {
                upload_date: self.date_format.parse_safe(date.as_deref()),
                ..self
                    .base
                    .chapter(&a.attr_as_relative_url("href")?, Some(a.text()), i as f32 + 1.0)
            }))
        })
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        let script = doc
            .select_first_or_err("script:containsData(var pages =)")?
            .data();
        let json: Vec<Value> =
            serde_json::from_str(substring_before_last(substring_after(&script, "="), ";").trim())?;
        // Upstream expects strings here and fails: the entries are objects.
        Ok(json
            .iter()
            .filter_map(|jo| jo.str_or_null("image"))
            .map(|image| self.base.page(self.base.absolute_url(&image)))
            .collect())
    }
}

#[async_trait]
impl MangaParser for DynastyScans {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Alphabetical]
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
        let is_search = filter.query().is_some();
        let paginator = self.paged.for_query(is_search);
        let page = paginator.page_for(offset);
        let doc = self.base.get_doc(&self.list_url(page, filter)?).await?;
        let list = if is_search {
            self.parse_search(&doc)?
        } else {
            self.parse_list(&doc)?
        };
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
        let mut available_tags = OrderedSet::new();
        for page in 1..=3 {
            let doc = self.base.get_doc(&format!("/tags?page={page}")).await?;
            available_tags.extend(self.parse_tags(&doc.select_first_or_err(".tag-list")?));
        }
        Ok(FilterOptions {
            available_tags,
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn list_and_search() {
        let p = DynastyScans::new(ctx());
        let list = p
            .parse_list(&doc(
                r#"<div class="span2">x</div><ul><li class='span2'><a class='thumbnail' href='/series/a'><img src="/c.jpg"><div class='caption'><b>A</b></div></a></li></ul>"#,
            ))
            .unwrap();
        assert_eq!((list[0].url.as_str(), list[0].title.as_str()), ("/series/a", "A"));
        let found = p
            .parse_search(&doc(
                r#"<dl class='chapter-list'><dd><a href="/series/b" class="name">B</a> by <a href="/authors/x">X</a>
                <span class='tags'><a href="/tags/full_color">Full color</a></span></dd></dl>"#,
            ))
            .unwrap();
        assert_eq!(
            (found[0].title.as_str(), found[0].tags[0].key.as_str()),
            ("B", "full_color")
        );
    }

    #[test]
    fn details_and_pages() {
        let p = DynastyScans::new(ctx());
        let m = p
            .parse_details(
                &p.base.manga_stub("/series/a"),
                &doc(r#"<div id='main'><h2 class='tag-title'><b>A</b> <small>&mdash; Ongoing</small></h2>
                <div class='tag-tags'><a href="/tags/age_gap">Age gap</a></div><img class="thumbnail" src="/c.jpg">
                <div class='description'><p>D</p></div>
                <dl class='chapter-list'><dt>Volume 1</dt>
                <dd><a href="/chapters/a_ch01" class="name">Chapter 1: X</a> <small>released Jan  2 '24</small></dd>
                <dd><a href="/chapters/a_ch02" class="name">Chapter 2</a> <small>released Jan 20 '24</small></dd></dl></div>"#),
            )
            .unwrap();
        assert_eq!(m.state, Some(MangaState::Ongoing));
        assert_eq!(m.description.as_deref(), Some("<p>D</p>"));
        let c = m.chapters.unwrap();
        assert_eq!((c[0].title.as_deref(), c[1].number), (Some("Chapter 1: X"), 2.0));
        assert_eq!(c[0].upload_date, 1_704_153_600_000);
        let pages = p
            .parse_pages(&doc(
                "<script>\n//<![CDATA[\n var pages = [{\"image\":\"/system/1.webp\",\"name\":\"01\"}];\n//]]>\n</script>",
            ))
            .unwrap();
        assert_eq!(pages[0].url, "https://dynasty-scans.com/system/1.webp");
    }
}
