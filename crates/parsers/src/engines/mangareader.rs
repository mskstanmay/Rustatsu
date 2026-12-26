//! MangaReader (WordPress "MangaReader"/"MangaStream" theme) engine.
//! Port of `site/mangareader/MangaReaderParser.kt`.
//!
//! Not ported yet: the NetShield interceptor (`is_net_shield_protected`, 3 sources),
//! which needs JavaScript evaluation (Phase 6). Such sources load but may fail.

use std::sync::Arc;

use async_trait::async_trait;
use futures::lock::Mutex;
use indexmap::IndexMap;
use rustatsu_model::{
    ContentRating, ContentType, FilterCapabilities, FilterOptions, Manga, MangaChapter, MangaListFilter,
    MangaPage, MangaState, MangaTag, OrderedSet, RATING_UNKNOWN, SortOrder, SourceInfo,
};
use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::base::ParserBase;
use crate::config::ConfigKey;
use crate::context::ParserContext;
use crate::paginator::PagedState;
use crate::parser::MangaParser;
use crate::util::chapters::ChaptersBuilder;
use crate::util::crypto::base64_decode;
use crate::util::date::DateFormat;
use crate::util::html::{Document, try_selector};
use crate::util::url::{to_relative_url, url_encoded};
use crate::util::{
    substring_after, substring_after_last, substring_before, substring_before_last, to_title_case_locale,
};
use crate::{Error, Result};

/// Hand-ported subclasses that override functions: `es/LectorHentai.kt`,
/// `fr/LelManga.kt`, `id/KomikTapParser.kt` (whose `getPages` override is the base
/// implementation again).
pub const HAND_PACK: &str = r#"
[[source]]
name = "LECTORHENTAI"
title = "LectorHentai"
locale = "es"
content_type = "HENTAI"
domains = ["lectorhentai.com"]
variant = "lector_hentai"
page_size = 25
search_page_size = 25
list_url = "/tipo/all"
select_chapter = ".releases"
tags_exclusion_supported = false
origin = "mangareader/es/LectorHentai.kt"

[[source]]
name = "LELMANGA"
title = "LelManga"
locale = "fr"
domains = ["www.lelmanga.com"]
variant = "lel_manga"
page_size = 21
search_page_size = 20
source_locale = "en"
origin = "mangareader/fr/LelManga.kt"

[[source]]
name = "KOMIKTAP"
title = "KomikTap"
locale = "id"
content_type = "HENTAI"
domains = ["komiktap.info"]
page_size = 25
search_page_size = 10
tags_exclusion_supported = false
origin = "mangareader/id/KomikTapParser.kt"
"#;

/// Function overrides of the hand-ported subclasses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Variant {
    #[default]
    Base,
    /// Own list URLs, `.releases` chapters and an `"images": [...]` page script.
    LectorHentai,
    /// Pages are the images of `#readerarea`, ignoring the `ts_reader` script.
    LelManga,
}

/// Every `protected open val` of `MangaReaderParser`, with upstream defaults.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MangaReaderConfig {
    pub sort_orders: Option<Vec<SortOrder>>,
    pub page_size: usize,
    pub search_page_size: Option<usize>,
    pub list_url: String,
    pub date_pattern: String,
    pub is_net_shield_protected: bool,
    pub source_locale: Option<String>,
    pub select_manga_list: String,
    pub select_manga_list_img: String,
    pub select_manga_list_title: String,
    pub select_chapter: String,
    pub details_description_selector: String,
    pub encoded_src: bool,
    pub select_script: String,
    pub select_page: String,
    pub select_test_script: String,
    // `filterCapabilities` (subclasses override it via `super.filterCapabilities.copy(...)`)
    pub multiple_tags_supported: bool,
    pub tags_exclusion_supported: bool,
    pub search_supported: bool,
    pub search_with_filters_supported: bool,
    pub variant: Variant,
    pub origin: Option<String>,
}

impl Default for MangaReaderConfig {
    fn default() -> Self {
        Self {
            sort_orders: None,
            page_size: 20,
            search_page_size: None,
            list_url: "/manga".into(),
            date_pattern: "MMMM d, yyyy".into(),
            is_net_shield_protected: false,
            source_locale: None,
            select_manga_list: ".postbody .listupd .bs .bsx".into(),
            select_manga_list_img: "img.ts-post-image".into(),
            select_manga_list_title: "div.tt".into(),
            select_chapter: "#chapterlist > ul > li".into(),
            details_description_selector: "div.entry-content".into(),
            encoded_src: false,
            select_script: "div.wrapper script".into(),
            select_page: "div#readerarea img".into(),
            select_test_script: "script:containsData(ts_reader)".into(),
            multiple_tags_supported: true,
            tags_exclusion_supported: true,
            search_supported: true,
            search_with_filters_supported: false,
            variant: Variant::Base,
            origin: None,
        }
    }
}

const SORT_ORDERS: &[SortOrder] = &[
    SortOrder::Updated,
    SortOrder::Popularity,
    SortOrder::Newest,
    SortOrder::Alphabetical,
    SortOrder::AlphabeticalDesc,
];

const ONGOING: &[&str] = &[
    "مستمرة",
    "En curso",
    "En Curso",
    "Ongoing",
    "OnGoing",
    "On going",
    "Ativo",
    "En Cours",
    "En cours",
    "En cours 🟢",
    "En cours de publication",
    "Đang tiến hành",
    "Em lançamento",
    "em lançamento",
    "Em Lançamento",
    "Онгоінг",
    "Publishing",
    "Devam Ediyor",
    "Em Andamento",
    "In Corso",
    "Güncel",
    "Berjalan",
    "Продолжается",
    "Updating",
    "Lançando",
    "In Arrivo",
    "Emision",
    "En emision",
    "مستمر",
    "Curso",
    "En marcha",
    "Publicandose",
    "Publicando",
    "连载中",
    "Devam ediyor",
    "Devam Etmekte",
];
const FINISHED: &[&str] = &[
    "Completed",
    "Completo",
    "Complété",
    "Fini",
    "Achevé",
    "Terminé",
    "Terminé ⚫",
    "Tamamlandı",
    "Đã hoàn thành",
    "Hoàn Thành",
    "مكتملة",
    "Завершено",
    "Finished",
    "Finalizado",
    "Completata",
    "One-Shot",
    "Bitti",
    "Tamat",
    "Completado",
    "Concluído",
    "Concluido",
    "已完结",
    "Bitmiş",
];
const ABANDONED: &[&str] = &[
    "Canceled",
    "Cancelled",
    "Cancelado",
    "cancellato",
    "Cancelados",
    "Dropped",
    "Discontinued",
    "abandonné",
    "Abandonné",
];
const PAUSED: &[&str] = &[
    "Hiatus",
    "On Hold",
    "Pausado",
    "En espera",
    "En pause",
    "En Pause",
    "En attente",
];

const TABLE_STATUS: &[&str] = &[
    ".infotable td:contains(Status)",
    ".infotable td:contains(Statut)",
    ".infotable td:contains(حالة العمل)",
    ".infotable td:contains(الحالة)",
    ".infotable td:contains(Estado)",
    ".infotable td:contains(สถานะ)",
    ".infotable td:contains(Stato )",
    ".infotable td:contains(Durum)",
    ".infotable td:contains(Statüsü)",
];
const INFO_STATUS: &[&str] = &[
    ".tsinfo div:contains(Status)",
    ".tsinfo div:contains(Statut)",
    ".tsinfo div:contains(حالة العمل)",
    ".tsinfo div:contains(Estado)",
    ".tsinfo div:contains(สถานะ)",
    ".tsinfo div:contains(Stato )",
    ".tsinfo div:contains(Durum)",
    ".tsinfo div:contains(Statüsü)",
    ".tsinfo div:contains(Statü)",
    ".tsinfo div:contains(الحالة)",
];

pub struct MangaReader {
    base: ParserBase,
    def: Arc<SourceDef<MangaReaderConfig>>,
    paged: PagedState,
    date_format: DateFormat,
    /// Tag display text → tag (port of `tagCache`), loaded once per instance.
    tag_cache: Mutex<Option<IndexMap<String, MangaTag>>>,
    sort_orders: &'static [SortOrder],
}

impl Engine for MangaReader {
    type Config = MangaReaderConfig;

    fn validate(def: &SourceDef<MangaReaderConfig>) -> Result<(), String> {
        let c = &def.config;
        for css in [
            &c.select_manga_list,
            &c.select_manga_list_img,
            &c.select_manga_list_title,
            &c.select_chapter,
            &c.details_description_selector,
            &c.select_script,
            &c.select_page,
            &c.select_test_script,
        ] {
            try_selector(css)?;
        }
        Ok(())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<MangaReaderConfig>>,
    ) -> Self {
        let c = &def.config;
        let locale = c
            .source_locale
            .clone()
            .unwrap_or_else(|| source.locale.to_owned());
        let sort_orders = c.sort_orders.as_ref().map_or(SORT_ORDERS, |orders| {
            Box::leak(orders.clone().into_boxed_slice()) as &'static [SortOrder]
        });
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::with_sizes(c.page_size, c.search_page_size.unwrap_or(c.page_size)),
            date_format: DateFormat::new(&c.date_pattern, &locale),
            tag_cache: Mutex::new(None),
            sort_orders,
            def,
        }
    }
}

impl MangaReader {
    fn cfg(&self) -> &MangaReaderConfig {
        &self.def.config
    }

    fn name(&self) -> String {
        self.base.source.name.to_owned()
    }

    fn source_locale(&self) -> &str {
        self.cfg()
            .source_locale
            .as_deref()
            .unwrap_or(self.base.source.locale)
    }

    /// `LectorHentai.getListPage`.
    fn lector_list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let mut url = format!("https://{}{}", self.domain(), self.cfg().list_url);
        if let Some(q) = filter.query() {
            return Ok(format!("{url}?s={}&page={page}", url_encoded(q)));
        }
        url += "?order=";
        url += match order {
            SortOrder::Alphabetical => "title",
            SortOrder::AlphabeticalDesc => "titlereverse",
            SortOrder::Newest => "latest",
            SortOrder::Popularity => "popular",
            SortOrder::Updated => "update",
            _ => "",
        };
        for tag in &filter.tags {
            url += &format!("&genre%5B%5D={}", tag.key);
        }
        if let Some(state) = one_or_err(&filter.states)? {
            url += "&status=";
            url += match state {
                MangaState::Ongoing => "ongoing",
                MangaState::Finished => "completed",
                MangaState::Paused => "hiatus",
                _ => "",
            };
        }
        Ok(format!("{url}&page={page}"))
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        if self.cfg().variant == Variant::LectorHentai {
            return self.lector_list_url(page, order, filter);
        }
        let mut url = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            url += &format!("/page/{page}/?s={}", url_encoded(q));
            return Ok(url);
        }
        url += &self.cfg().list_url;
        url += "/?order=";
        url += match order {
            SortOrder::Alphabetical => "title",
            SortOrder::AlphabeticalDesc => "titlereverse",
            SortOrder::Newest => "latest",
            SortOrder::Popularity => "popular",
            SortOrder::Updated => "update",
            _ => "",
        };
        let genre = url_encoded("genre[]");
        for tag in &filter.tags {
            url += &format!("&{genre}={}", tag.key);
        }
        for tag in &filter.tags_exclude {
            url += &format!("&{genre}=-{}", tag.key);
        }
        if let Some(state) = one_or_err(&filter.states)? {
            url += "&status=";
            url += match state {
                MangaState::Ongoing => "ongoing",
                MangaState::Finished => "completed",
                MangaState::Paused => "hiatus",
                _ => "",
            };
        }
        if let Some(kind) = one_or_err(&filter.types)? {
            url += "&type=";
            url += match kind {
                ContentType::Manga => "manga",
                ContentType::Manhwa => "manhwa",
                ContentType::Manhua => "manhua",
                ContentType::Comics => "comic",
                ContentType::Novel => "novel",
                _ => "",
            };
        }
        url += &format!("&page={page}");
        Ok(url)
    }

    fn parse_manga_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        let mut out = Vec::new();
        for item in doc.select(&self.cfg().select_manga_list) {
            let Some(a) = item.select_first("a") else { continue };
            let relative = a.attr_as_relative_url("href")?;
            let rating = item
                .select_first(".numscore")
                .and_then(|e| e.text().trim().parse::<f32>().ok())
                .map_or(RATING_UNKNOWN, |r| r / 10.0);
            out.push(Manga {
                id: self.base.uid(&relative),
                title: item
                    .select_first(&self.cfg().select_manga_list_title)
                    .map(|t| t.text())
                    .unwrap_or_else(|| a.attr("title").to_owned()),
                alt_titles: OrderedSet::new(),
                public_url: a.attr_as_absolute_url("href")?,
                url: relative,
                rating,
                content_rating: self.base.source_content_rating(),
                cover_url: item
                    .select_first(&self.cfg().select_manga_list_img)
                    .and_then(|i| i.src()),
                tags: OrderedSet::new(),
                state: None,
                authors: OrderedSet::new(),
                large_cover_url: None,
                description: None,
                chapters: None,
                source: self.name(),
            });
        }
        Ok(out)
    }

    fn parse_chapters(&self, doc: &Document) -> Vec<MangaChapter> {
        let items = doc.select(&self.cfg().select_chapter);
        let mut builder = ChaptersBuilder::with_capacity(items.len());
        let mut index = 0;
        for li in items.iter().rev() {
            let Some(url) = li
                .select_first("a")
                .and_then(|a| a.attr_as_relative_url("href").ok())
            else {
                continue;
            };
            // LectorHentai takes the title from `h2` and the date from the page's first `time`.
            let (title, date) = if self.cfg().variant == Variant::LectorHentai {
                (li.select_first("h2"), doc.select_first("time"))
            } else {
                (li.select_first(".chapternum"), li.select_first(".chapterdate"))
            };
            let chapter = MangaChapter {
                id: self.base.uid(&url),
                title: title.and_then(|e| e.text_or_null()),
                url,
                number: index as f32 + 1.0,
                volume: 0,
                scanlator: None,
                upload_date: self.date_format.parse_safe(date.map(|e| e.text()).as_deref()),
                branch: None,
                source: self.name(),
            };
            if builder.add(Some(chapter)) {
                index += 1;
            }
        }
        builder.into_vec()
    }

    /// Port of `parseInfo`.
    fn parse_info(
        &self,
        doc: &Document,
        manga: &Manga,
        chapters: Vec<MangaChapter>,
        tag_map: &IndexMap<String, MangaTag>,
    ) -> Manga {
        let table = doc
            .select_first("div.seriestucontent > div.seriestucontentr")
            .or_else(|| doc.select_first("div.seriestucontentr"))
            .or_else(|| doc.select_first("div.seriestucon"));
        let tag_links = if table.is_some() {
            doc.select(".seriestugenre > a")
        } else {
            doc.select(".wd-full .mgen > a")
        };
        let tags: OrderedSet<MangaTag> = tag_links
            .iter()
            .filter_map(|a| tag_map.get(&a.text()).cloned())
            .collect();

        let state_el = match table {
            Some(t) => TABLE_STATUS
                .iter()
                .find_map(|css| t.select_first(css))
                .and_then(|e| e.last_element_sibling()),
            None => INFO_STATUS
                .iter()
                .find_map(|css| doc.select_first(css))
                .and_then(|e| e.last_element_child()),
        };
        let state = state_el.and_then(|e| {
            let t = e.text();
            [
                (ONGOING, MangaState::Ongoing),
                (FINISHED, MangaState::Finished),
                (ABANDONED, MangaState::Abandoned),
                (PAUSED, MangaState::Paused),
            ]
            .into_iter()
            .find(|(set, _)| set.contains(&t.as_str()))
            .map(|(_, s)| s)
        });

        let author = table
            .and_then(|t| t.select_first(".infotable td:contains(Author)"))
            .and_then(|e| e.last_element_sibling())
            .and_then(|e| e.text_or_null())
            .or_else(|| {
                [
                    ".tsinfo div:contains(Author)",
                    ".tsinfo div:contains(Auteur)",
                    ".tsinfo div:contains(Artist)",
                    ".tsinfo div:contains(Durum)",
                ]
                .iter()
                .find_map(|css| {
                    doc.select_first(css)
                        .and_then(|e| e.last_element_child())
                        .and_then(|e| e.text_or_null())
                })
            });

        let nsfw = doc.select_first(".restrictcontainer").is_some()
            || doc.select_first(".info-right .alr").is_some()
            || doc.select_first(".postbody .alr").is_some();

        let title = [
            "h1.entry-title",
            "h1",
            ".entry-title",
            ".seriestucontent h1",
            ".postbody h1",
        ]
        .iter()
        .find_map(|css| doc.select_first(css).map(|e| e.text()))
        .or_else(|| {
            doc.select_first("title")
                .map(|e| substring_before(&e.text(), " - ").trim().to_owned())
        })
        .unwrap_or_else(|| manga.title.clone());

        Manga {
            title,
            description: doc
                .select_first(&self.cfg().details_description_selector)
                .map(|e| e.text()),
            state,
            authors: author.into_iter().collect(),
            content_rating: Some(if manga.content_rating == Some(ContentRating::Adult) || nsfw {
                ContentRating::Adult
            } else {
                ContentRating::Safe
            }),
            tags,
            chapters: Some(chapters),
            ..manga.clone()
        }
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        let domain = self.domain();
        match self.cfg().variant {
            Variant::Base => {}
            Variant::LelManga => {
                return doc
                    .select_first_or_err("div.maincontent")?
                    .select_first_or_err("#readerarea")?
                    .select("img")
                    .iter()
                    .map(|img| Ok(self.base.page(to_relative_url(&img.require_src()?, &domain))))
                    .collect();
            }
            Variant::LectorHentai => {
                let script = doc.select_first_or_err(&self.cfg().select_test_script)?.data();
                let list = substring_before(substring_after_last(&script, "\"images\": ["), "]")
                    .replace([' ', '"', '\n'], "");
                let mut urls: Vec<&str> = list.split(',').collect();
                // The list ends with a trailing comma.
                urls.pop();
                return Ok(urls
                    .into_iter()
                    .map(|u| self.base.page(format!("https://{}", substring_after(u, "//"))))
                    .collect());
            }
        }
        let has_test = !doc.select(&self.cfg().select_test_script).is_empty();
        if !has_test && !self.cfg().encoded_src {
            return doc
                .select(&self.cfg().select_page)
                .iter()
                .map(|img| {
                    let url = to_relative_url(&img.require_src()?, &domain);
                    Ok(MangaPage {
                        id: self.base.uid(&url),
                        url,
                        preview: None,
                        source: self.name(),
                    })
                })
                .collect();
        }
        let script = if self.cfg().encoded_src {
            let mut decoded = String::new();
            for s in doc.select(&self.cfg().select_script) {
                if let Some(b64) = s.attr("src").strip_prefix("data:text/javascript;base64,") {
                    decoded = String::from_utf8_lossy(&base64_decode(b64)?).into_owned();
                    if decoded.starts_with("ts_reader.run") {
                        break;
                    }
                }
            }
            decoded
        } else {
            doc.select_first_or_err(&self.cfg().select_test_script)?.data()
        };
        let json: serde_json::Value =
            crate::util::json::parse_lenient(substring_before_last(substring_after(&script, "("), ")"))?;
        let images = json
            .pointer("/sources/0/images")
            .and_then(|v| v.as_array())
            .ok_or_else(|| Error::parse("ts_reader data without sources[0].images", doc.url().as_str()))?;
        Ok(images
            .iter()
            .filter_map(|v| v.as_str())
            .map(|u| MangaPage {
                id: self.base.uid(u),
                url: u.to_owned(),
                preview: None,
                source: self.name(),
            })
            .collect())
    }

    /// Port of `getOrCreateTagMap`.
    async fn tag_map(&self) -> Result<IndexMap<String, MangaTag>> {
        let mut cache = self.tag_cache.lock().await;
        if let Some(map) = cache.as_ref() {
            return Ok(map.clone());
        }
        let response = self
            .base
            .web()
            .get(&self.base.absolute_url(&self.cfg().list_url))
            .await?;
        let map = self.parse_tag_map(&Document::from_response(&response));
        *cache = Some(map.clone());
        Ok(map)
    }

    fn parse_tag_map(&self, doc: &Document) -> IndexMap<String, MangaTag> {
        let mut map = IndexMap::new();
        for li in doc.select("ul.genrez > li") {
            let (Some(title), Some(key)) = (
                li.text_or_null(),
                li.select_first("input").and_then(|i| i.attr_or_null("value")),
            ) else {
                continue;
            };
            map.insert(
                li.text(),
                MangaTag {
                    title: to_title_case_locale(&title, self.source_locale()),
                    key,
                    source: self.name(),
                },
            );
        }
        map
    }
}

fn one_or_err<T: Copy>(set: &OrderedSet<T>) -> Result<Option<T>> {
    match set.len() {
        0 => Ok(None),
        1 => Ok(set.first().copied()),
        _ => Err(Error::Unsupported(
            "multiple values are not supported by this source".into(),
        )),
    }
}

#[async_trait]
impl MangaParser for MangaReader {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        self.sort_orders
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        let c = self.cfg();
        FilterCapabilities {
            is_multiple_tags_supported: c.multiple_tags_supported,
            is_tags_exclusion_supported: c.tags_exclusion_supported,
            is_search_supported: c.search_supported,
            is_search_with_filters_supported: c.search_with_filters_supported,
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
        let response = self.base.web().get(&self.list_url(page, order, filter)?).await?;
        let list = self.parse_manga_list(&Document::from_response(&response))?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_related(&self, seed: &Manga) -> Result<Vec<Manga>> {
        let doc = self.base.get_doc(&seed.url).await?;
        let mut list = self.parse_manga_list(&doc)?;
        list.retain(|m| m.id != seed.id);
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let response = self.base.web().get(&self.base.absolute_url(&manga.url)).await?;
        let chapters = self.parse_chapters(&Document::from_response(&response));
        let tag_map = self.tag_map().await?;
        Ok(self.parse_info(&Document::from_response(&response), manga, chapters, &tag_map))
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let response = self.base.web().get(&self.base.absolute_url(&chapter.url)).await?;
        self.parse_pages(&Document::from_response(&response))
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_tags: self.tag_map().await?.into_values().collect(),
            available_states: [MangaState::Ongoing, MangaState::Finished, MangaState::Paused]
                .into_iter()
                .collect(),
            available_content_types: [
                ContentType::Manga,
                ContentType::Manhwa,
                ContentType::Manhua,
                ContentType::Comics,
                ContentType::Novel,
            ]
            .into_iter()
            .collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    fn parser(extra: &str) -> MangaReader {
        let pack = format!(
            "[[source]]\nname = \"TESTMR\"\ntitle = \"Test\"\nlocale = \"en\"\ndomains = [\"example.org\"]\n{extra}"
        );
        let pack: super::super::Pack<MangaReaderConfig> = toml::from_str(&pack).unwrap();
        let def = pack.sources.into_iter().next().unwrap();
        let info: &'static SourceInfo = Box::leak(Box::new(SourceInfo::new("TESTMR", "Test", "en")));
        MangaReader::create(
            ParserContext::new(rustatsu_net::HttpClient::new().unwrap()),
            info,
            &["example.org"],
            Arc::new(def),
        )
    }

    fn doc(html: &str, url: &str) -> Document {
        Document::parse(html, Url::parse(url).unwrap())
    }

    #[test]
    fn list_urls() {
        let p = parser("");
        let mut f = MangaListFilter::default();
        f.tags.insert(MangaTag {
            title: "Action".into(),
            key: "action".into(),
            source: "TESTMR".into(),
        });
        f.states.insert(MangaState::Ongoing);
        assert_eq!(
            p.list_url(2, SortOrder::Popularity, &f).unwrap(),
            "https://example.org/manga/?order=popular&genre%5B%5D=action&status=ongoing&page=2"
        );
        assert_eq!(
            p.list_url(1, SortOrder::Updated, &MangaListFilter::search("a b"))
                .unwrap(),
            "https://example.org/page/1/?s=a+b"
        );
    }

    #[test]
    fn parses_list_details_and_pages() {
        let p = parser("");
        let list = p
            .parse_manga_list(&doc(
                r#"<div class="postbody"><div class="listupd"><div class="bs"><div class="bsx">
                <a href="https://example.org/manga/solo/" title="Solo"><img class="ts-post-image" src="/c.jpg"><div class="tt"> Solo Leveling </div></a>
                <div class="numscore">8.5</div></div></div></div></div>"#,
                "https://example.org/manga/",
            ))
            .unwrap();
        assert_eq!(list[0].url, "/manga/solo/");
        assert_eq!(list[0].title, "Solo Leveling");
        assert_eq!(list[0].rating, 0.85);
        assert_eq!(list[0].public_url, "https://example.org/manga/solo/");

        let details = doc(
            r#"<h1 class="entry-title">Solo Leveling</h1>
            <div class="tsinfo"><div class="imptdt">Status <i>Ongoing</i></div><div class="imptdt">Author <i>Chugong</i></div></div>
            <div class="wd-full"><span class="mgen"><a href="/genres/action/">Action</a></span></div>
            <div class="entry-content"><p>Hunters.</p></div>
            <div id="chapterlist"><ul>
              <li><a href="https://example.org/solo-chapter-2/"><span class="chapternum">Chapter 2</span><span class="chapterdate">March 5, 2024</span></a></li>
              <li><a href="https://example.org/solo-chapter-1/"><span class="chapternum">Chapter 1</span></a></li>
            </ul></div>"#,
            "https://example.org/manga/solo/",
        );
        let tags = p.parse_tag_map(&doc(
            r#"<ul class="genrez"><li><input value="action">Action</li><li><input value="drama">Drama</li></ul>"#,
            "https://example.org/manga",
        ));
        let m = p.parse_info(&details, &list[0], p.parse_chapters(&details), &tags);
        assert_eq!(m.state, Some(MangaState::Ongoing));
        assert_eq!(m.authors.first().map(String::as_str), Some("Chugong"));
        assert_eq!(m.tags.first().unwrap().key, "action");
        assert_eq!(m.description.as_deref(), Some("Hunters."));
        let ch = m.chapters.unwrap();
        assert_eq!(ch[0].title.as_deref(), Some("Chapter 1"));
        assert_eq!(ch[1].upload_date, 1_709_596_800_000);

        let pages = p
            .parse_pages(&doc(
                r#"<script>ts_reader.run({"sources":[{"source":"S1","images":["https://cdn/1.jpg","https://cdn/2.jpg"]}]});</script>"#,
                "https://example.org/solo-chapter-1/",
            ))
            .unwrap();
        assert_eq!(
            pages.iter().map(|p| p.url.as_str()).collect::<Vec<_>>(),
            ["https://cdn/1.jpg", "https://cdn/2.jpg"]
        );
    }

    fn hand(name: &str) -> MangaReader {
        let pack: super::super::Pack<MangaReaderConfig> = toml::from_str(HAND_PACK).unwrap();
        let def = pack.sources.into_iter().find(|d| d.name == name).unwrap();
        MangaReader::create(
            ParserContext::new(rustatsu_net::HttpClient::new().unwrap()),
            Box::leak(Box::new(SourceInfo::new("HAND", "Hand", "es"))),
            &["site.test"],
            Arc::new(def),
        )
    }

    #[test]
    fn hand_ported_variants() {
        assert_eq!(super::super::validate_pack::<MangaReader>(HAND_PACK).unwrap(), []);
        let p = hand("LECTORHENTAI");
        assert_eq!(
            p.list_url(2, SortOrder::Popularity, &MangaListFilter::default())
                .unwrap(),
            "https://site.test/tipo/all?order=popular&page=2"
        );
        let d = doc(
            r#"<div class="releases"><a href="/read/1"><h2>One</h2></a></div><time>marzo 5, 2024</time>
            <script>ts_reader.run({"images": ["https://c.test/1.jpg", "//c.test/2.jpg", ]})</script>"#,
            "https://site.test/x",
        );
        let chapters = p.parse_chapters(&d);
        assert_eq!(chapters[0].title.as_deref(), Some("One"));
        assert!(chapters[0].upload_date > 0);
        let urls: Vec<_> = p.parse_pages(&d).unwrap().into_iter().map(|p| p.url).collect();
        assert_eq!(urls, ["https://c.test/1.jpg", "https://c.test/2.jpg"]);

        let d = doc(
            r#"<div class="maincontent"><div id="readerarea"><img src="https://site.test/1.jpg"></div></div>
            <script>ts_reader.run({})</script>"#,
            "https://site.test/x",
        );
        assert_eq!(hand("LELMANGA").parse_pages(&d).unwrap()[0].url, "/1.jpg");
    }
}
