//! KewnScans. Port of `site/keyoapp/KeyoappParser.kt` and `keyoapp/en/KewnScans.kt`; it is the
//! only Keyoapp source that still answered in December 2026.

use crate::sites::prelude::*;
use crate::util::date::english_chapter_date;

pub static SOURCE: SourceInfo = SourceInfo::new("KEWNSCANS", "KewnScans", "en");

const DOMAINS: &[&str] = &["kewnscans.org"];

pub struct KewnScans {
    base: ParserBase,
    date_format: DateFormat,
}

impl KewnScans {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            date_format: DateFormat::new("MMM d, yyyy", "en"),
        }
    }

    fn parse_tags(&self, links: &[Element<'_>]) -> OrderedSet<MangaTag> {
        links
            .iter()
            .map(|a| {
                self.base.tag(
                    substring_after_last(a.attr("href"), "="),
                    to_title_case(&a.text()),
                )
            })
            .collect()
    }

    fn parse_list(&self, doc: &Document, tag: &str, query: &str) -> Result<Vec<Manga>> {
        let mut items = doc.select("#searched_series_page button");
        if items.is_empty() {
            items = doc.select("div.grid > div.group");
        }
        let contains = |text: &str, part: &str| text.to_lowercase().contains(&part.to_lowercase());
        items
            .into_iter()
            .filter(|div| {
                let title = div.select_first("h3").map(|e| e.text()).unwrap_or_default();
                match (query, tag) {
                    ("", "") => true,
                    // Upstream adds a title twice when it matches both; the filters are combined here.
                    _ => {
                        (query.is_empty() || contains(&title, query))
                            && (tag.is_empty() || contains(div.attr("tags"), tag))
                    }
                }
            })
            .map(|div| {
                let a = div.select_first_or_err("a")?;
                let cover = div
                    .select_first("a div.bg-cover")
                    .and_then(|e| e.style_value_or_null("background-image"));
                Ok(Manga {
                    tags: self.parse_tags(&div.select("div.gap-1 a")),
                    ..self.base.manga(
                        &a.attr_as_relative_url("href")?,
                        div.select_first("h3")
                            .map_or_else(|| a.attr("title").to_owned(), |e| e.text()),
                        cover.as_deref().and_then(css_url).map(str::to_owned),
                    )
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let state = doc
            .select_first("div[alt=Status]")
            .map(|e| e.text().to_lowercase())
            .unwrap_or_default();
        let chapters = doc.select("#chapters > a:not(:has(.text-sm span:matches(Upcoming)))");
        Ok(Manga {
            tags: self.parse_tags(&doc.select("div.grid:has(>h1) > div > a")),
            description: Some(
                doc.select_first("div.grid > div.overflow-hidden > p")
                    .map(|e| e.html())
                    .unwrap_or_default(),
            ),
            state: match state.as_str() {
                "ongoing" => Some(MangaState::Ongoing),
                "completed" => Some(MangaState::Finished),
                "paused" => Some(MangaState::Paused),
                "dropped" => Some(MangaState::Upcoming), // sic
                _ => None,
            },
            chapters: Some(map_chapters(&chapters, true, |i, a| {
                let date = a.select_last("div.text-xs.w-fit").map(|e| e.text());
                Ok(Some(MangaChapter {
                    upload_date: english_chapter_date(date.as_deref(), &self.date_format),
                    ..self.base.chapter(
                        &a.attr_as_relative_url("href")?,
                        Some(a.select_first_or_err("span.truncate")?.text()),
                        i as f32 + 1.0,
                    )
                }))
            })?),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        static CDN: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"realUrl\s*=\s*`[^`]+//([^/]+)").expect("regex"));
        let images = doc.select("#pages > img");
        let ids: Vec<String> = images.iter().filter_map(|i| i.attr_or_null("uid")).collect();
        if ids.is_empty() {
            return images
                .iter()
                .map(|img| {
                    let url = img.require_src()?;
                    Ok(self.base.page(to_relative_url(&url, &self.domain())))
                })
                .collect();
        }
        let host = doc
            .select("script")
            .iter()
            .find_map(|s| find_group(&CDN, &s.data()))
            .ok_or_else(|| Error::parse("Image url not found", doc.url().as_str()))?;
        Ok(ids
            .iter()
            .map(|id| self.base.page(format!("https://{host}/uploads/{id}")))
            .collect())
    }
}

#[async_trait]
impl MangaParser for KewnScans {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Updated, SortOrder::Newest]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_search_with_filters_supported: true,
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
        if offset > 0 {
            return Ok(Vec::new());
        }
        let tag = one_or_err(&filter.tags)?.map_or("", |t| t.title.as_str());
        let path = match order {
            SortOrder::Updated => "/latest",
            _ => "/series",
        };
        let doc = self.base.get_doc(path).await?;
        self.parse_list(&doc, tag, filter.query().unwrap_or(""))
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(&self.base.get_doc(&chapter.url).await?)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/series/").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select_first_or_err("#series_tags_page")?
                .select("button")
                .iter()
                .map(|b| self.base.tag(b.attr("tag"), to_title_case(&b.text())))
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
    fn list_details_and_pages() {
        let p = KewnScans::new(ctx());
        let html = r#"<div class="grid"><div class="group" tags="Action"><a href="/series/a/"><div class="bg-cover" style="background-image:url(https://c/1.jpg)"></div></a><h3>Alpha</h3></div></div>"#;
        let list = p.parse_list(&doc(html), "action", "").unwrap();
        assert_eq!(list[0].cover_url.as_deref(), Some("https://c/1.jpg"));
        assert!(p.parse_list(&doc(html), "", "beta").unwrap().is_empty());
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<div alt="Status">Ongoing</div><div id="chapters">
                <a href="/chapter/3"><span class="truncate">3</span><div class="text-sm"><span>Upcoming</span></div></a>
                <a href="/chapter/2"><span class="truncate">2</span><div class="text-xs w-fit">Jan 5, 2024</div></a>
                <a href="/chapter/1"><span class="truncate">1</span></a></div>"#),
            )
            .unwrap();
        let c = m.chapters.unwrap();
        assert_eq!((c.len(), c[1].upload_date), (2, 1_704_412_800_000));
        let pages = p
            .parse_pages(&doc(
                r#"<div id="pages"><img uid="x1"></div><script>const realUrl = `https://cdn.test/uploads/${uid}`</script>"#,
            ))
            .unwrap();
        assert_eq!(pages[0].url, "https://cdn.test/uploads/x1");
    }
}
