//! Manga18 theme engine. Port of `site/manga18/Manga18Parser.kt`.

use std::sync::Arc;

use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::sites::prelude::*;
use crate::util::crypto::base64_decode;
use crate::util::html::try_selector;

/// The upstream subclasses that still answered in December 2026.
pub const HAND_PACK: &str = r#"
[[source]]
name = "PORNCOMIC18"
title = "18PornComic"
locale = "en"
content_type = "HENTAI"
domains = ["18porncomic.com"]
select_tag = "div.item:not(.info_label) div.info_value a"
origin = "manga18/en/PornComic18.kt"

[[source]]
name = "MANGA18"
title = "Manga18"
locale = "en"
content_type = "HENTAI"
domains = ["manga18.club"]
origin = "manga18/en/Manga18.kt"

[[source]]
name = "HENTAI3ZCC"
title = "Hentai3z.cc"
locale = "en"
content_type = "HENTAI"
domains = ["hentai3z.cc"]
cover_replace = [["cover_thumb_2.webp", "cover_250x350.jpg"], ["admin.manga18.us", "bk.18porncomic.com"]]
origin = "manga18/en/Hentai3zCc.kt"

# Upstream also overrides the chapter list (the site shows views where the others show
# a date) and offers no tags; both follow from the page.
[[source]]
name = "HANMAN18"
title = "Hanman18"
locale = "zh"
content_type = "HENTAI"
domains = ["hanman18.com"]
origin = "manga18/zh/Hanman18.kt"
"#;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Manga18Config {
    pub page_size: usize,
    pub list_url: String,
    pub tag_url: String,
    pub date_pattern: String,
    pub select_tag: String,
    /// `Hentai3zCc.parseMangaList`: replacements applied to cover URLs.
    pub cover_replace: Vec<(String, String)>,
    pub origin: Option<String>,
}

impl Default for Manga18Config {
    fn default() -> Self {
        Self {
            page_size: 20,
            list_url: "list-manga/".into(),
            tag_url: "manga-list/".into(),
            date_pattern: "dd-MM-yyyy".into(),
            select_tag: "div.item:contains(Categories) div.info_value a".into(),
            cover_replace: Vec::new(),
            origin: None,
        }
    }
}

pub struct Manga18 {
    base: ParserBase,
    def: Arc<SourceDef<Manga18Config>>,
    paged: PagedState,
    date_format: DateFormat,
}

impl Engine for Manga18 {
    type Config = Manga18Config;

    fn validate(def: &SourceDef<Manga18Config>) -> Result<(), String> {
        try_selector(&def.config.select_tag).map(|_| ())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<Manga18Config>>,
    ) -> Self {
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::new(def.config.page_size),
            date_format: DateFormat::new(&def.config.date_pattern, source.locale),
            def,
        }
    }
}

impl Manga18 {
    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let c = &self.def.config;
        let sort = match order {
            SortOrder::Popularity => "views",
            SortOrder::Updated => "lastest", // sic
            SortOrder::Alphabetical => "name",
            _ => "latest",
        };
        let root = format!("https://{}/", self.domain());
        if let Some(q) = filter.query() {
            if !filter.tags.is_empty() {
                return Err(Error::Unsupported("Search is not supported with tags".into()));
            }
            return Ok(format!(
                "{root}{}{page}?search={}&order_by=latest?order_by={sort}",
                c.list_url,
                url_encoded(q)
            ));
        }
        Ok(match one_or_err(&filter.tags)? {
            Some(tag) => format!("{root}{}{}/{page}?order_by={sort}", c.tag_url, tag.key),
            // Deviation: without a tag upstream always asks for the home page, so the
            // list repeats itself forever. The full list has the same markup.
            None if page > 1 => format!("{root}{}{page}?order_by={sort}", c.list_url),
            None => format!("{root}?order_by={sort}"),
        })
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.story_item")
            .into_iter()
            .map(|div| {
                let a = div.select_first_or_err("a")?;
                let title = div
                    .select_first("div.mg_info div.mg_name a")
                    .map_or_else(|| a.attr("title").to_owned(), |e| e.text());
                let cover = div.select_first("img").and_then(|i| i.src()).map(|src| {
                    self.def
                        .config
                        .cover_replace
                        .iter()
                        .fold(src, |s, (from, to)| s.replace(from, to))
                });
                Ok(self.base.manga(&a.attr_as_relative_url("href")?, title, cover))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let body = doc.select_first_or_err("div.detail_listInfo")?;
        let text = |css: &str| {
            body.select_first(css)
                .and_then(|e| e.text_or_null())
                .filter(|t| t != "Updating")
        };
        Ok(Manga {
            tags: doc
                .select(&self.def.config.select_tag)
                .iter()
                .map(|a| {
                    self.base
                        .tag(last_path_segment(a.attr("href")), to_title_case(&a.text()))
                })
                .collect(),
            description: non_empty(doc.select_first("div.detail_reviewContent").map(|e| e.html())),
            alt_titles: text("div.item:contains(Other name) div.info_value")
                .into_iter()
                .collect(),
            authors: text(
                "div.info_label:contains(author) + div.info_value, div.info_label:contains(autor) + div.info_value",
            )
            .into_iter()
            .collect(),
            state: match text("div.item:contains(Status) div.info_value").as_deref() {
                Some("On Going") => Some(MangaState::Ongoing),
                Some("Completed") => Some(MangaState::Finished),
                _ => None,
            },
            chapters: Some(map_chapters(
                &doc.select("div.chapter_box li"),
                true,
                |i, li| {
                    let a = li.select_first_or_err("a")?;
                    let date = li.select_first("div.item p").map(|e| e.text());
                    Ok(Some(MangaChapter {
                        upload_date: self.date_format.parse_safe(date.as_deref()),
                        ..self.base.chapter(
                            &a.attr_as_relative_url("href")?,
                            a.text_or_null(),
                            i as f32 + 1.0,
                        )
                    }))
                },
            )?),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        let script = doc
            .select_first_or_err("script:containsData(slides_p_path)")?
            .data();
        substring_before(substring_after(&script, "["), ",]")
            .replace('"', "")
            .split(',')
            .map(|encoded| {
                let url = String::from_utf8_lossy(&base64_decode(encoded.trim())?).into_owned();
                Ok(self.base.page(url))
            })
            .collect()
    }
}

#[async_trait]
impl MangaParser for Manga18 {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Updated, SortOrder::Popularity, SortOrder::Alphabetical]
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
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let list = self.parse_list(&self.base.get_doc(&self.list_url(page, order, filter)?).await?)?;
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
        let doc = self
            .base
            .get_doc(&format!("/{}/", self.def.config.list_url))
            .await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("div.grid_cate li")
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
    use crate::sites::testing::doc;

    #[test]
    fn list_details_and_pages() {
        let p: Manga18 = super::super::testing::from_pack(HAND_PACK, "HENTAI3ZCC");
        let list = p
            .parse_list(&doc(
                r#"<div class="story_item"><a href="/manhwa/a"><img src="https://admin.manga18.us/cover_thumb_2.webp"></a>
                <div class="mg_info"><div class="mg_name"><a>A</a></div></div></div>"#,
            ))
            .unwrap();
        assert_eq!(
            list[0].cover_url.as_deref(),
            Some("https://bk.18porncomic.com/cover_250x350.jpg")
        );
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<div class="detail_listInfo"><div class="item"><div class="info_label">Status</div><div class="info_value">On Going</div></div>
                <div class="item"><div class="info_label">author</div><div class="info_value">Updating</div></div></div>
                <div class="chapter_box"><ul><li><div class="item"><a href="/manhwa/a/2">2</a><p>05-01-2024</p></div></li>
                <li><div class="item"><a href="/manhwa/a/1">1</a></div></li></ul></div>"#),
            )
            .unwrap();
        assert_eq!(m.state, Some(MangaState::Ongoing));
        assert!(m.authors.is_empty());
        assert!(m.chapters.unwrap()[1].upload_date > 0);
        let pages = p
            .parse_pages(&doc(
                r#"<script>var slides_p_path = [  "aHR0cHM6Ly9jLzEuanBn",  "aHR0cHM6Ly9jLzIuanBn",];</script>"#,
            ))
            .unwrap();
        assert_eq!(pages[1].url, "https://c/2.jpg");
    }
}
