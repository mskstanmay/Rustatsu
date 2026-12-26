//! FoolSlide engine. Port of `site/foolslide/FoolSlideParser.kt`.
//!
//! Value-only subclasses come from the generated `sources/foolslide.toml`. Three
//! upstream subclasses (`Seinagi`, `Pzykosis666hFansub`, `SeinagiAdulto`) override
//! `getDetails` only to slice the info block by different labels; they are hand
//! ported as [`HAND_PACK`] with a `details_style` key instead of separate parsers.

use std::sync::Arc;

use async_trait::async_trait;
use rustatsu_model::{
    FilterCapabilities, FilterOptions, Manga, MangaChapter, MangaListFilter, MangaPage, OrderedSet,
    RATING_UNKNOWN, SortOrder, SourceInfo,
};
use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::base::ParserBase;
use crate::config::ConfigKey;
use crate::context::ParserContext;
use crate::paginator::PagedState;
use crate::parser::MangaParser;
use crate::util::chapters::ChaptersBuilder;
use crate::util::date::DateFormat;
use crate::util::html::{Document, Element, try_selector};
use crate::util::url::url_encoded;
use crate::util::{non_empty, substring_after, substring_after_last, substring_before};
use crate::{Error, Result};

/// The upstream subclasses whose `getDetails` override cannot be expressed as data
/// for kt2toml. Annotation, domain and value overrides copied from the Kotlin files.
pub const HAND_PACK: &str = r#"
[[source]]
name = "SEINAGI"
title = "Seinagi"
locale = "en"
domains = ["reader.seinagi.org.es"]
pagination = false
details_style = "seinagi"
origin = "foolslide/en/Seinagi.kt"

[[source]]
name = "PZYKOSIS666HFANSUB"
title = "Pzykosis666h Fansub"
locale = "es"
content_type = "HENTAI"
domains = ["lector.pzykosis666hfansub.com"]
details_style = "pzykosis"
origin = "foolslide/es/Pzykosis666hFansub.kt"

[[source]]
name = "SEINAGIADULTO"
title = "Seinagi Adulto"
locale = "es"
content_type = "HENTAI"
domains = ["adulto.seinagi.org.es"]
details_style = "seinagi_adulto"
origin = "foolslide/es/SeinagiAdulto.kt"
"#;

/// Which `getDetails` implementation a source uses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetailsStyle {
    /// `FoolSlideParser.getDetails`.
    #[default]
    Base,
    /// `Seinagi.getDetails`: "Description: … Readings", info block required.
    Seinagi,
    /// `Pzykosis666hFansub.getDetails`: "Descripción: … Lecturas".
    Pzykosis,
    /// `SeinagiAdulto.getDetails`: like Pzykosis, but the description check requires
    /// the info block and the cover does not fall back to the list cover.
    SeinagiAdulto,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FoolSlideConfig {
    pub page_size: usize,
    pub list_url: String,
    pub search_url: String,
    pub pagination: bool,
    pub date_pattern: String,
    pub select_info: String,
    pub select_date: String,
    pub select_chapter: String,
    pub details_style: DetailsStyle,
    /// Provenance written by kt2toml; ignored.
    pub origin: Option<String>,
}

impl Default for FoolSlideConfig {
    fn default() -> Self {
        Self {
            page_size: 25,
            list_url: "directory/".into(),
            search_url: "search/".into(),
            pagination: true,
            date_pattern: "yyyy.MM.dd".into(),
            select_info: "div.info".into(),
            select_date: ".meta_r".into(),
            select_chapter: "div.list div.element".into(),
            details_style: DetailsStyle::Base,
            origin: None,
        }
    }
}

const SORT_ORDERS: &[SortOrder] = &[SortOrder::Alphabetical];

pub struct FoolSlide {
    base: ParserBase,
    def: Arc<SourceDef<FoolSlideConfig>>,
    paged: PagedState,
    date_format: DateFormat,
}

impl Engine for FoolSlide {
    type Config = FoolSlideConfig;

    fn validate(def: &SourceDef<FoolSlideConfig>) -> Result<(), String> {
        let c = &def.config;
        try_selector(&c.select_info)?;
        try_selector(&c.select_date)?;
        try_selector(&c.select_chapter)?;
        Ok(())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<FoolSlideConfig>>,
    ) -> Self {
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::with_first_page(def.config.page_size, 1),
            date_format: DateFormat::new(&def.config.date_pattern, &def.locale),
            def,
        }
    }
}

impl FoolSlide {
    fn cfg(&self) -> &FoolSlideConfig {
        &self.def.config
    }

    fn name(&self) -> String {
        self.base.source.name.to_owned()
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        let domain = self.base.domain();
        doc.select("div.list div.group")
            .into_iter()
            .map(|div| {
                let href = div.select_first_or_err("a")?.attr_as_relative_url("href")?;
                let public_url = crate::util::url::to_absolute_url(&href, div.host().unwrap_or(&domain));
                Ok(Manga {
                    id: self.base.uid(&href),
                    public_url,
                    // In search results there is no image.
                    cover_url: div.select_first("img").and_then(|e| e.src()),
                    title: div.select_first(".title a").map(|e| e.text()).unwrap_or_default(),
                    url: href,
                    alt_titles: OrderedSet::new(),
                    rating: RATING_UNKNOWN,
                    tags: OrderedSet::new(),
                    authors: OrderedSet::new(),
                    description: None,
                    state: None,
                    content_rating: self.base.source_content_rating(),
                    chapters: None,
                    large_cover_url: None,
                    source: self.name(),
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let chapters = self.parse_chapters(doc)?;
        let info_sel = &self.cfg().select_info;
        let info = doc.select_first(info_sel);
        let required_info = || doc.select_first_or_err(info_sel);
        let cover = doc.select_first(".thumbnail img").and_then(|e| e.src());
        let (description, authors, cover_url) = match self.cfg().details_style {
            DetailsStyle::Base => {
                let labelled = info.as_ref().is_some_and(|i| i.html().contains("</b>"));
                let text = info.as_ref().map(Element::text);
                let desc = if labelled {
                    text.as_deref().map(|t| substring_after_last(t, ": ").to_owned())
                } else {
                    text.clone()
                };
                // Upstream keeps the space before "Artist" in the author name.
                let author = labelled
                    .then(|| {
                        text.as_deref()
                            .map(|t| substring_before(substring_after(t, ": "), "Art").to_owned())
                    })
                    .flatten();
                let cover = cover.or_else(|| manga.cover_url.clone());
                (desc, author.into_iter().collect::<OrderedSet<_>>(), cover)
            }
            DetailsStyle::Seinagi => {
                let info = required_info()?;
                let (html, text) = (info.html(), info.text());
                let desc = if html.contains("Description") {
                    substring_before(substring_after(&text, "Description: "), "Readings").to_owned()
                } else {
                    text.clone()
                };
                let author = html
                    .contains("Author")
                    .then(|| substring_before(substring_after(&text, "Author: "), "Art").to_owned());
                let cover = cover.or_else(|| manga.cover_url.clone());
                (Some(desc), non_empty(author).into_iter().collect(), cover)
            }
            DetailsStyle::Pzykosis | DetailsStyle::SeinagiAdulto => {
                let adulto = self.cfg().details_style == DetailsStyle::SeinagiAdulto;
                let has_desc = if adulto {
                    required_info()?.html().contains("Descripción")
                } else {
                    info.as_ref().is_some_and(|i| i.html().contains("Descripción"))
                };
                let text = info.as_ref().map(Element::text);
                let desc = if has_desc {
                    text.as_deref()
                        .map(|t| substring_before(substring_after(t, "Descripción: "), "Lecturas").to_owned())
                } else {
                    text.clone()
                };
                let author = info
                    .as_ref()
                    .is_some_and(|i| i.html().contains("Author"))
                    .then(|| {
                        text.as_deref()
                            .map(|t| substring_before(substring_after(t, "Author: "), "Art").to_owned())
                    })
                    .flatten();
                // SeinagiAdulto: "for manga result on search" — no fallback to the list cover.
                let cover = if adulto {
                    cover
                } else {
                    cover.or_else(|| manga.cover_url.clone())
                };
                (desc, non_empty(author).into_iter().collect(), cover)
            }
        };
        Ok(Manga {
            cover_url,
            description: non_empty(description),
            authors,
            chapters: Some(chapters),
            ..manga.clone()
        })
    }

    fn parse_chapters(&self, doc: &Document) -> Result<Vec<MangaChapter>> {
        let elements = doc.body().select(&self.cfg().select_chapter);
        let mut builder = ChaptersBuilder::with_capacity(elements.len());
        let mut index = 0usize;
        for div in elements.iter().rev() {
            let a = div.select_first_or_err(".title a")?;
            let href = a.attr_as_relative_url("href")?;
            let date_text = div.select_first(&self.cfg().select_date).map(|e| e.text());
            let upload_date = match date_text.as_deref() {
                Some(text) if text.contains(", ") => {
                    self.date_format.parse_safe(Some(substring_after(text, ", ")))
                }
                _ => 0,
            };
            let chapter = MangaChapter {
                id: self.base.uid(&href),
                title: Some(a.text()),
                number: index as f32 + 1.0,
                volume: 0,
                url: href,
                scanlator: None,
                upload_date,
                branch: None,
                source: self.name(),
            };
            if builder.add(Some(chapter)) {
                index += 1;
            }
        }
        Ok(builder.into_vec())
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        let script = doc
            .select_first_or_err("script:containsData(var pages = )")?
            .data();
        let raw = substring_before(substring_after_last(&script, "var pages = "), ";");
        let images: Vec<serde_json::Value> = serde_json::from_str(raw)
            .map_err(|e| Error::parse(format!("pages JSON: {e}"), doc.url().as_str()))?;
        images
            .iter()
            .map(|image| {
                let url = image
                    .get("url")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| Error::parse("page without url", doc.url().as_str()))?
                    .to_owned();
                Ok(MangaPage {
                    id: self.base.uid(&url),
                    url,
                    preview: None,
                    source: self.name(),
                })
            })
            .collect()
    }
}

#[async_trait]
impl MangaParser for FoolSlide {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        SORT_ORDERS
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
        let query = filter.query();
        let paginator = self.paged.for_query(query.is_some());
        let page = paginator.page_for(offset);
        let domain = self.base.domain();
        let response = if let Some(query) = query {
            if page > 1 {
                return Ok(Vec::new());
            }
            let url = format!("https://{domain}/{}", self.cfg().search_url);
            self.base
                .web()
                .post_payload(&url, &format!("search={}", url_encoded(query)), None)
                .await?
        } else {
            let mut url = format!("https://{domain}/{}", self.cfg().list_url);
            // For some sites that don't have enough manga and page 2 links to page 1.
            if !self.cfg().pagination {
                if page > 1 {
                    return Ok(Vec::new());
                }
            } else {
                url.push_str(&page.to_string());
            }
            self.base.web().get(&url).await?
        };
        let list = self.parse_list(&Document::from_response(&response))?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let full_url = self.base.absolute_url(&manga.url);
        let response = self.base.web().get(&full_url).await?;
        let needs_adult_post = Document::from_response(&response)
            .select_first("div.info form")
            .is_some();
        let response = if needs_adult_post {
            self.base
                .web()
                .post_payload(&full_url, "adult=true", None)
                .await?
        } else {
            response
        };
        self.parse_details(manga, &Document::from_response(&response))
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let response = self.base.web().get(&self.base.absolute_url(&chapter.url)).await?;
        self.parse_pages(&Document::from_response(&response))
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    fn parser(extra: &str) -> FoolSlide {
        let pack: super::super::Pack<FoolSlideConfig> = toml::from_str(&format!(
            "[[source]]\nname = 'TESTFOOLSLIDE'\ntitle = 'Test'\nlocale = 'en'\ndomains = ['example.org']\n{extra}"
        ))
        .unwrap();
        let def = Arc::new(pack.sources.into_iter().next().unwrap());
        let source: &'static SourceInfo = Box::leak(Box::new(SourceInfo::new("TESTFOOLSLIDE", "Test", "en")));
        FoolSlide::create(
            ParserContext::new(rustatsu_net::HttpClient::new().unwrap()),
            source,
            &["example.org"],
            def,
        )
    }

    #[test]
    fn hand_pack_is_valid() {
        assert!(
            super::super::validate_pack::<FoolSlide>(HAND_PACK)
                .unwrap()
                .is_empty()
        );
        assert_eq!(super::super::load_pack::<FoolSlide>(HAND_PACK).unwrap().len(), 3);
    }

    #[test]
    fn parses_directory() {
        let parser = parser("");
        let doc = Document::parse(
            r#"<div class="list"><div class="group"><a href="https://example.org/series/a/"><img class="preview" src="https://example.org/thumb.png" /></a><div class="title"><a href="https://example.org/series/a/" title="A">A Title</a></div>
            <div class="element"><div class="title">Latest release: <a href="https://example.org/read/a/en/0/3/">Ch 3</a></div></div></div></div>"#,
            Url::parse("https://example.org/directory/1").unwrap(),
        );
        let list = parser.parse_list(&doc).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].url, "/series/a/");
        assert_eq!(list[0].public_url, "https://example.org/series/a/");
        assert_eq!(list[0].title, "A Title");
        assert_eq!(
            list[0].cover_url.as_deref(),
            Some("https://example.org/thumb.png")
        );
    }

    #[test]
    fn parses_details_chapters_and_pages() {
        let parser = parser("");
        let doc = Document::parse(
            r#"<div class="thumbnail"><img src="/cover.png"></div>
            <div class="info"><b>Author</b>: TAKEDA Sun<br> <b>Artist</b>: TAKEDA Sun<br> <b>Synopsis</b>: A story.</div>
            <div class="list"><div class="group"><div class="title">Volume 03</div>
            <div class="element"><div class="title"><a href="https://example.org/read/a/en/3/23/">Chapter 23</a></div><div class="meta_r">by <a>Team</a>, 2019.03.02 </div></div>
            <div class="element"><div class="title"><a href="https://example.org/read/a/en/3/22/">Chapter 22</a></div><div class="meta_r">by <a>Team</a></div></div>
            </div></div>"#,
            Url::parse("https://example.org/series/a/").unwrap(),
        );
        let manga = parser.base.manga_stub("/series/a/");
        let details = parser.parse_details(&manga, &doc).unwrap();
        assert_eq!(details.description.as_deref(), Some("A story."));
        assert_eq!(details.authors.first().map(String::as_str), Some("TAKEDA Sun "));
        assert_eq!(
            details.cover_url.as_deref(),
            Some("https://example.org/cover.png")
        );
        let chapters = details.chapters.unwrap();
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].title.as_deref(), Some("Chapter 22"));
        assert_eq!(chapters[0].upload_date, 0);
        assert_eq!(chapters[1].url, "/read/a/en/3/23/");
        assert_eq!(chapters[1].number, 2.0);
        assert!(chapters[1].upload_date > 0);

        let pages = parser
            .parse_pages(&Document::parse(
                r#"<script>var x = 1; var pages = [{"id":1,"url":"https://example.org/p1.png"},{"id":2,"url":"https://example.org/p2.png"}];</script>"#,
                Url::parse("https://example.org/read/a/en/3/23/").unwrap(),
            ))
            .unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[1].url, "https://example.org/p2.png");
    }

    #[test]
    fn spanish_details_style() {
        let parser = parser("details_style = 'pzykosis'");
        let doc = Document::parse(
            r#"<div class="info"><b>Author</b>: Someone<br><b>Artist</b>: X<br><b>Descripción</b>: Una historia. <b>Lecturas</b>: 5</div>"#,
            Url::parse("https://example.org/series/a/").unwrap(),
        );
        let details = parser
            .parse_details(&parser.base.manga_stub("/series/a/"), &doc)
            .unwrap();
        assert_eq!(details.description.as_deref(), Some("Una historia. "));
        assert_eq!(details.authors.first().map(String::as_str), Some("Someone "));
    }
}
