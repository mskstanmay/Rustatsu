//! ZeistManga Blogger engine. Port of `site/zeistmanga/ZeistMangaParser.kt`.

use std::sync::Arc;

use async_trait::async_trait;
use regex::Regex;
use rustatsu_model::{
    FilterCapabilities, FilterOptions, Manga, MangaChapter, MangaListFilter, MangaPage, MangaState, MangaTag,
    OrderedSet, RATING_UNKNOWN, SortOrder, SourceInfo,
};
use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::base::ParserBase;
use crate::config::ConfigKey;
use crate::context::ParserContext;
use crate::paginator::PagedState;
use crate::parser::MangaParser;
use crate::util::date::DateFormat;
use crate::util::html::{Document, try_selector};
use crate::util::url::{to_relative_url, url_encoded};
use crate::{Error, Result};

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ZeistMangaConfig {
    pub sort_orders: Option<Vec<SortOrder>>,
    pub page_size: usize,
    pub state_ongoing: String,
    pub state_finished: String,
    pub state_abandoned: String,
    pub max_manga_results: usize,
    pub manga_category: String,
    pub date_pattern: String,
    pub select_tags: String,
    pub select_page: String,
    pub tag_source: TagSource,
    /// Provenance of hand-written entries; ignored.
    pub origin: Option<String>,
}

/// `fetchAvailableTags` overrides of the hand-ported subclasses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TagSource {
    /// `div.filter` checkboxes on the home page.
    #[default]
    Filter,
    /// SnscoeurTurkey: the same checkboxes on the advanced search page.
    SearchPage,
    /// ShiyuraSub: the label widget.
    LabelWidget,
    /// Mikrokosmosfb: a `label: ["..."]` array in a script.
    LabelScript,
    /// MangaAiLand: links of `#LinkList1`.
    LinkList,
}

/// Hand-ported subclasses whose only function override is `fetchAvailableTags`:
/// `id/ShiyuraSub.kt`, `tr/SnscoeurTurkey.kt`, `tr/Mikrokosmosfb.kt`, `ar/MangaAiLand.kt`.
pub const HAND_PACK: &str = r#"
[[source]]
name = "SHIYURASUB"
title = "ShiyuraSub"
locale = "id"
domains = ["shiyurasub.blogspot.com"]
select_tags = ".leading-8 div.my-5.gap-2 a"
tag_source = "label_widget"
origin = "zeistmanga/id/ShiyuraSub.kt"

[[source]]
name = "SNSCOEURTURKEY"
title = "SnscoeurTurkey"
locale = "tr"
content_type = "HENTAI"
domains = ["snscoeurturkey.blogspot.com"]
state_ongoing = "Güncel"
state_finished = "Final"
state_abandoned = "Düzenleniyor"
manga_category = "Seriler"
tag_source = "search_page"
origin = "zeistmanga/tr/SnscoeurTurkey.kt"

[[source]]
name = "MIKROKOSMOSFB"
title = "Mikrokosmosfb"
locale = "tr"
content_type = "HENTAI"
domains = ["mikrokosmosfb.blogspot.com"]
state_ongoing = "Devam Ediyor"
state_finished = "Tamamlandı"
state_abandoned = "Güncel"
tag_source = "label_script"
origin = "zeistmanga/tr/Mikrokosmosfb.kt"

[[source]]
name = "MANGAAILAND"
title = "MangaAiLand"
locale = "ar"
domains = ["manga-ai-land.blogspot.com"]
state_ongoing = "مستمر"
state_finished = "مكتملة"
state_abandoned = "متوقفة"
tag_source = "link_list"
origin = "zeistmanga/ar/MangaAiLand.kt"
"#;

impl Default for ZeistMangaConfig {
    fn default() -> Self {
        Self {
            sort_orders: None,
            page_size: 12,
            state_ongoing: "Ongoing".into(),
            state_finished: "Completed".into(),
            state_abandoned: "Cancelled".into(),
            max_manga_results: 20,
            manga_category: "Series".into(),
            date_pattern: "yyyy-MM-dd".into(),
            select_tags: "article div.mt-15 a, .info-genre a, dl:contains(Genre) dd a".into(),
            select_page: "div.check-box img, article#reader .separator img, article.container .separator img, #readarea img, #reader img, #readerarea img".into(),
            tag_source: TagSource::Filter,
            origin: None,
        }
    }
}

const SORT_ORDERS: &[SortOrder] = &[SortOrder::Updated];
const STATES: &[(&[&str], MangaState)] = &[
    (
        &[
            "ongoing",
            "en curso",
            "ativo",
            "lançando",
            "مستمر",
            "devam ediyor",
            "güncel",
            "en emisión",
        ],
        MangaState::Ongoing,
    ),
    (
        &["completed", "completo", "tamamlandı", "finalizado"],
        MangaState::Finished,
    ),
    (
        &[
            "cancelled",
            "dropped",
            "dropado",
            "abandonado",
            "cancelado",
            "suspendido",
        ],
        MangaState::Abandoned,
    ),
    (&["hiatus"], MangaState::Paused),
];

pub struct ZeistManga {
    base: ParserBase,
    def: Arc<SourceDef<ZeistMangaConfig>>,
    paged: PagedState,
    date_format: DateFormat,
    sort_orders: &'static [SortOrder],
}

impl Engine for ZeistManga {
    type Config = ZeistMangaConfig;

    fn validate(def: &SourceDef<ZeistMangaConfig>) -> Result<(), String> {
        try_selector(&def.config.select_tags)?;
        try_selector(&def.config.select_page)?;
        if def.config.max_manga_results == 0 {
            return Err("max_manga_results must be positive".into());
        }
        Ok(())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<ZeistMangaConfig>>,
    ) -> Self {
        let c = &def.config;
        let sort_orders = c.sort_orders.as_ref().map_or(SORT_ORDERS, |orders| {
            Box::leak(orders.clone().into_boxed_slice()) as &'static [SortOrder]
        });
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::new(c.page_size),
            date_format: DateFormat::new(&c.date_pattern, source.locale),
            sort_orders,
            def,
        }
    }
}

impl ZeistManga {
    fn cfg(&self) -> &ZeistMangaConfig {
        &self.def.config
    }
    fn name(&self) -> String {
        self.base.source.name.to_owned()
    }

    fn feed_url(&self, label: &str, max_results: usize, start_index: usize) -> String {
        format!(
            "https://{}/feeds/posts/default/-/{}?alt=json&orderby=published&max-results={max_results}&start-index={start_index}",
            self.base.domain(),
            label
        )
    }

    fn parse_entries(&self, entries: &[serde_json::Value]) -> Result<Vec<Manga>> {
        let mut mangas = Vec::new();
        for entry in entries {
            let Some(title) = entry.pointer("/title/$t").and_then(|v| v.as_str()) else {
                continue;
            };
            let href = entry
                .get("link")
                .and_then(|v| v.as_array())
                .and_then(|links| {
                    links
                        .iter()
                        .find(|l| l.get("rel").and_then(|x| x.as_str()) == Some("alternate"))
                })
                .and_then(|l| l.get("href"))
                .and_then(|v| v.as_str());
            let Some(href) = href else { continue };
            let thumbnail = entry.pointer("/media$thumbnail/url").and_then(|v| v.as_str());
            let cover = thumbnail
                .map(|url| {
                    let first = Regex::new(r"/s.+?-c(-rw)?/").expect("regex");
                    let resized = first.replace(url, "/w600/").into_owned();
                    match resized.rfind("=s") {
                        Some(i)
                            if resized[i + 2..].ends_with("-c") || resized[i + 2..].ends_with("-c-rw") =>
                        {
                            format!("{}=w600", &resized[..i])
                        }
                        _ => resized,
                    }
                })
                .or_else(|| {
                    let html = entry.pointer("/content/$t")?.as_str()?;
                    let doc = Document::parse(html, url::Url::parse(href).ok()?);
                    doc.select_first("img")?.attr_as_absolute_url_or_null("src")
                });
            let relative = to_relative_url(href, &self.base.domain());
            mangas.push(Manga {
                id: self.base.uid(href),
                title: title.to_owned(),
                alt_titles: OrderedSet::new(),
                url: relative,
                public_url: href.to_owned(),
                rating: RATING_UNKNOWN,
                content_rating: self.base.source_content_rating(),
                cover_url: cover,
                tags: OrderedSet::new(),
                state: None,
                authors: OrderedSet::new(),
                large_cover_url: None,
                description: None,
                chapters: None,
                source: self.name(),
            });
        }
        Ok(mangas)
    }

    async fn tag_options(&self) -> Result<Vec<MangaTag>> {
        let path = match self.cfg().tag_source {
            TagSource::SearchPage => "/p/gelismis-arama.html",
            _ => "",
        };
        let url = format!("https://{}{path}", self.base.domain());
        self.parse_tag_options(&self.base.get_doc(&url).await?)
    }

    fn parse_tag_options(&self, doc: &Document) -> Result<Vec<MangaTag>> {
        let source = self.cfg().tag_source;
        Ok(match source {
            TagSource::Filter | TagSource::SearchPage => doc
                .select("div.filter ul li")
                .into_iter()
                .filter_map(|li| {
                    let key = li.select_first("input")?.attr("value");
                    let label = li.select_first("label")?.text();
                    let title = if source == TagSource::Filter {
                        crate::util::to_title_case_locale(&label, self.base.source.locale)
                    } else {
                        label
                    };
                    Some(self.base.tag(key, title))
                })
                .collect(),
            TagSource::LabelWidget => doc
                .select("div.list-label-widget-content ul li a")
                .into_iter()
                .map(|a| {
                    let html = a.html();
                    self.base.tag(
                        crate::util::last_path_segment(a.attr("href")),
                        crate::util::substring_before(&html, "<span"),
                    )
                })
                .collect(),
            TagSource::LabelScript => {
                let data = doc.select_first_or_err("script:containsData(label: )")?.data();
                crate::util::substring_before(crate::util::substring_after(&data, "label: ["), "]")
                    .replace('"', "")
                    .split(", ")
                    .map(|t| self.base.tag(t, t))
                    .collect()
            }
            TagSource::LinkList => doc
                .select_first_or_err("#LinkList1")?
                .select("ul li a")
                .into_iter()
                .map(|a| {
                    let path = crate::util::substring_before(a.attr("href"), "?");
                    self.base
                        .tag(crate::util::substring_after_last(path, "/"), a.text())
                })
                .collect(),
        })
    }

    fn chapter_feed(&self, doc: &Document) -> Result<String> {
        let feed = if let Some(list) = doc.element_by_id("myUL") {
            let raw = list
                .select_first_or_err("script")?
                .attr("src")
                .rsplit("/-/")
                .next()
                .unwrap_or("")
                .split('?')
                .next()
                .unwrap_or("");
            url::form_urlencoded::parse(format!("feed={raw}").as_bytes())
                .next()
                .map(|(_, value)| value.into_owned())
                .unwrap_or_default()
        } else if let Some(script) = doc.select_first("#latest > script") {
            Regex::new(r"label\s*=\s*'([^']+)'")
                .expect("regex")
                .captures(&script.html())
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_owned())
                .ok_or_else(|| Error::parse("Failed to find chapter feed", doc.url().as_str()))?
        } else if let Some(script) = doc.select_first("#clwd > script") {
            Regex::new(r"clwd\.run\('([^']+)'")
                .expect("regex")
                .captures(&script.html())
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_owned())
                .ok_or_else(|| Error::parse("Failed to find chapter feed", doc.url().as_str()))?
        } else if let Some(chapter_list) = doc.select_first("#chapterlist") {
            chapter_list.attr("data-post-title").to_owned()
        } else {
            let data = doc
                .select_first_or_err("script:containsData(var label_chapter)")?
                .data();
            data.split("label_chapter = \"")
                .nth(1)
                .and_then(|s| s.split('\"').next())
                .unwrap_or("")
                .to_owned()
        };
        Ok(feed)
    }

    async fn load_chapters(&self, manga_url: &str, feed: &str) -> Result<Vec<MangaChapter>> {
        let url = self.feed_url(feed, 9999, 1);
        let json: serde_json::Value = self.base.web().get(&url).await?.json()?;
        let entries = json
            .pointer("/feed/entry")
            .and_then(|v| v.as_array())
            .ok_or_else(|| Error::parse("chapter feed without entries", &url))?;
        let manga_slug = manga_url.rsplit('/').next().unwrap_or("");
        let mut chapters = Vec::new();
        for (index, entry) in entries.iter().rev().enumerate() {
            let Some(title) = entry.pointer("/title/$t").and_then(|v| v.as_str()) else {
                continue;
            };
            let Some(href) = entry
                .get("link")
                .and_then(|v| v.as_array())
                .and_then(|links| {
                    links
                        .iter()
                        .find(|l| l.get("rel").and_then(|x| x.as_str()) == Some("alternate"))
                })
                .and_then(|l| l.get("href"))
                .and_then(|v| v.as_str())
            else {
                continue;
            };
            if href.rsplit('/').next().unwrap_or("") == manga_slug {
                continue;
            }
            let date = entry
                .pointer("/published/$t")
                .and_then(|v| v.as_str())
                .map(|v| v.split('T').next().unwrap_or(v));
            chapters.push(MangaChapter {
                id: self.base.uid(href),
                title: Some(title.to_owned()),
                number: index as f32 + 1.0,
                volume: 0,
                url: href.to_owned(),
                scanlator: None,
                upload_date: self.date_format.parse_safe(date),
                branch: None,
                source: self.name(),
            });
        }
        Ok(chapters)
    }

    fn parse_details(&self, manga: &Manga, doc: &Document, chapters: Vec<MangaChapter>) -> Manga {
        let selectors = [
            "div.y6x11p:contains(Status) .dt",
            "div.y6x11p:contains(Estado) .dt",
            "ul.infonime li:contains(Status) span",
            "ul.infonime li:contains(Estado) span",
            "span.status-novel",
            "span[data-status]",
        ];
        let state = selectors
            .iter()
            .find_map(|s| doc.select_first(s).map(|e| e.text().to_lowercase()))
            .and_then(|s| {
                STATES
                    .iter()
                    .find(|(values, _)| values.contains(&s.as_str()))
                    .map(|(_, state)| *state)
            });
        let author_selectors = [
            "div.y6x11p:contains(الكاتب) .dt",
            "div.y6x11p:contains(Author) .dt",
            "dl:contains(Author) dd",
            "div.y6x11p:contains(Autor) .dt",
            "div.y6x11p:contains(Yazar) .dt",
            "ul.infonime li:contains(Author) span",
        ];
        let authors = author_selectors
            .iter()
            .find_map(|s| doc.select_first(s).and_then(|e| e.text_or_null()))
            .into_iter()
            .collect();
        let description = ["#synopsis", "#Sinopse", "#sinopas", ".sinopsis", ".sinopas"]
            .iter()
            .find_map(|s| {
                if let Some(id) = s.strip_prefix('#') {
                    doc.element_by_id(id)
                } else {
                    doc.select_first(s)
                }
            })
            .map(|e| e.text())
            .unwrap_or_default();
        let tags = doc
            .select(&self.cfg().select_tags)
            .into_iter()
            .filter_map(|a| {
                let href = a.attr("href");
                let key = href.rsplit("label/").next()?.split('?').next()?.to_owned();
                Some(MangaTag {
                    title: crate::util::to_title_case(&a.text()),
                    key,
                    source: self.name(),
                })
            })
            .collect();
        Manga {
            authors,
            tags,
            description: Some(description),
            state,
            chapters: Some(chapters),
            ..manga.clone()
        }
    }

    fn parse_details_response(
        &self,
        manga: &Manga,
        response: &rustatsu_net::Response,
    ) -> Result<(Manga, String)> {
        let doc = Document::from_response(response);
        let feed = self.chapter_feed(&doc)?;
        Ok((self.parse_details(manga, &doc, Vec::new()), feed))
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        let urls = if let Some(script) = doc.select_first("script:containsData(chapterImage =)") {
            let data = script.data();
            data.split('[')
                .nth(1)
                .and_then(|s| s.split(']').next())
                .unwrap_or("")
                .replace([' ', '\"'], "")
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        } else if let Some(script) = doc.select_first("script:containsData(const content = )") {
            script
                .data()
                .split('`')
                .nth(1)
                .unwrap_or("")
                .split("src=\"")
                .skip(1)
                .filter_map(|s| s.split('\"').next())
                .map(str::to_owned)
                .collect()
        } else {
            doc.select(&self.cfg().select_page)
                .into_iter()
                .filter_map(|img| img.require_src().ok())
                .collect()
        };
        Ok(urls
            .into_iter()
            .map(|url| MangaPage {
                id: self.base.uid(&url),
                url,
                preview: None,
                source: self.name(),
            })
            .collect())
    }
}

#[async_trait]
impl MangaParser for ZeistManga {
    fn base(&self) -> &ParserBase {
        &self.base
    }
    fn available_sort_orders(&self) -> &'static [SortOrder] {
        self.sort_orders
    }
    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            ..Default::default()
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
        if !filter.tags.is_empty() && !filter.states.is_empty() {
            return Err(Error::Unsupported(
                "filtering by tags and states together is not supported".into(),
            ));
        }
        if filter.query().is_none() && (filter.tags.len() > 1 || filter.states.len() > 1) {
            return Err(Error::Unsupported("only one tag or state can be selected".into()));
        }
        let page = self.paged.for_query(filter.query().is_some()).page_for(offset) as usize;
        let start = self.cfg().max_manga_results * (page.saturating_sub(1)) + 1;
        let label = if let Some(query) = filter.query() {
            format!(
                "{}?alt=json&orderby=published&max-results={}&start-index={}&q=label:{}+{}",
                self.cfg().manga_category,
                self.cfg().max_manga_results + 1,
                start,
                self.cfg().manga_category,
                url_encoded(query)
            )
        } else {
            let label = if let Some(tag) = filter.tags.first() {
                tag.key.clone()
            } else if let Some(state) = filter.states.first() {
                match state {
                    MangaState::Ongoing => self.cfg().state_ongoing.clone(),
                    MangaState::Finished => self.cfg().state_finished.clone(),
                    MangaState::Abandoned => self.cfg().state_abandoned.clone(),
                    _ => self.cfg().manga_category.clone(),
                }
            } else {
                self.cfg().manga_category.clone()
            };
            format!(
                "{label}?alt=json&orderby=published&max-results={}&start-index={start}",
                self.cfg().max_manga_results + 1
            )
        };
        let url = format!("https://{}/feeds/posts/default/-/{label}", self.base.domain());
        let json: serde_json::Value = self.base.web().get(&url).await?.json()?;
        let entries = json
            .pointer("/feed/entry")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mangas = self.parse_entries(&entries)?;
        self.paged
            .for_query(filter.query().is_some())
            .on_list_received(offset, page as i32, mangas.len());
        Ok(mangas)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let response = self.base.web().get(&self.base.absolute_url(&manga.url)).await?;
        let (mut details, feed) = self.parse_details_response(manga, &response)?;
        details.chapters = Some(self.load_chapters(&manga.url, &feed).await?);
        Ok(details)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let response = self.base.web().get(&self.base.absolute_url(&chapter.url)).await?;
        self.parse_pages(&Document::from_response(&response))
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_tags: self.tag_options().await?.into_iter().collect(),
            available_states: [MangaState::Ongoing, MangaState::Finished, MangaState::Abandoned]
                .into_iter()
                .collect(),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser() -> ZeistManga {
        let pack: super::super::Pack<ZeistMangaConfig> = toml::from_str(
            "[[source]]\nname = 'TESTZEIST'\ntitle = 'Test'\nlocale = 'en'\ndomains = ['example.org']",
        )
        .unwrap();
        let def = Arc::new(pack.sources.into_iter().next().unwrap());
        let source: &'static SourceInfo = Box::leak(Box::new(SourceInfo::new("TESTZEIST", "Test", "en")));
        ZeistManga::create(
            ParserContext::new(rustatsu_net::HttpClient::new().unwrap()),
            source,
            &["example.org"],
            def,
        )
    }

    #[test]
    fn parses_blogger_feed_entries() {
        let parser = parser();
        let entries = serde_json::json!([{
            "title": {"$t": "Example Manga"},
            "link": [{"rel": "alternate", "href": "https://example.org/2025/01/example.html"}],
            "media$thumbnail": {"url": "https://blogger.googleusercontent.com/s72-c/example.jpg"}
        }]);
        let mangas = parser.parse_entries(entries.as_array().unwrap()).unwrap();
        assert_eq!(mangas.len(), 1);
        assert_eq!(mangas[0].title, "Example Manga");
        assert_eq!(mangas[0].url, "/2025/01/example.html");
        assert_eq!(
            mangas[0].cover_url.as_deref(),
            Some("https://blogger.googleusercontent.com/w600/example.jpg")
        );
    }

    #[test]
    fn parses_reader_images_from_html() {
        let parser = parser();
        let doc = Document::parse(
            "<div id='readerarea'><img src='/images/1.jpg'><img src='https://cdn.example.org/2.png'></div>",
            url::Url::parse("https://example.org/chapter").unwrap(),
        );
        let pages = parser.parse_pages(&doc).unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].url, "https://example.org/images/1.jpg");
        assert_eq!(pages[1].url, "https://cdn.example.org/2.png");
    }

    #[test]
    fn loads_all_generated_zeistmanga_sources() {
        let pack = include_str!("../../sources/zeistmanga.toml");
        let invalid = super::super::validate_pack::<ZeistManga>(pack).unwrap();
        assert!(invalid.is_empty(), "invalid ZeistManga entries: {invalid:?}");
        let total = pack.matches("[[source]]").count();
        assert_eq!(total, 23);
        assert_eq!(super::super::load_pack::<ZeistManga>(pack).unwrap().len(), total);
    }
}
