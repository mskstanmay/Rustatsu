//! Madara (WordPress "WP Manga" theme) engine. Port of `site/madara/MadaraParser.kt`.
//!
//! Upstream behaviour is kept, including its quirks (noted inline). Known divergence:
//! descriptions are inner HTML as parsed by html5ever, while Jsoup pretty-prints
//! `html()`, so whitespace inside descriptions differs from upstream.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{Datelike, Duration, Local, Months, TimeZone};
use futures::lock::Mutex;
use indexmap::IndexMap;
use regex::Regex;
use rustatsu_model::{
    ContentRating, FilterCapabilities, FilterOptions, Manga, MangaChapter, MangaListFilter, MangaPage,
    MangaState, MangaTag, OrderedSet, RATING_UNKNOWN, SortOrder, SourceInfo,
};
use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::base::ParserBase;
use crate::config::ConfigKey;
use crate::context::ParserContext;
use crate::paginator::PagedState;
use crate::parser::{AuthProvider, MangaParser};
use crate::util::chapters::ChaptersBuilder;
use crate::util::crypto;
use crate::util::date::DateFormat;
use crate::util::html::{Document, Element, elements_html, try_selector};
use crate::util::url::{to_absolute_url, to_relative_url, url_encoded};
use crate::util::{substring_after, substring_before, to_title_case, to_title_case_locale};
use crate::{Error, Result};

mod variants;

pub use variants::HAND_PACK;
use variants::Variant;

/// Every `protected open val` of `MadaraParser`, with upstream defaults.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MadaraConfig {
    pub first_page: i32,
    pub sort_orders: Option<Vec<SortOrder>>,
    pub page_size: usize,
    pub without_ajax: bool,
    pub author_search_supported: bool,
    pub tag_prefix: String,
    pub date_pattern: String,
    pub style_page: String,
    pub post_req: bool,
    pub list_url: String,
    /// Overrides the locale used for dates and tag titles (`sourceLocale`).
    pub source_locale: Option<String>,
    pub select_desc: String,
    pub select_genre: String,
    pub select_test_async: String,
    pub select_state: String,
    pub select_alt: String,
    pub select_date: String,
    pub select_chapter: String,
    pub select_body_page: String,
    pub select_page: String,
    pub select_required_login: String,
    pub post_data_req: String,
    /// Which function overrides apply (hand-ported subclasses only).
    pub variant: Variant,
    /// Hand-ported `getPages` overrides: every image matching this inside
    /// `select_body_page` is a page.
    pub direct_images: Option<String>,
    /// Chapter names of subclasses that override `getChapters` to read another element.
    pub select_chapter_name: Option<String>,
    /// The site's "new chapter" label, which those overrides read as today.
    pub new_chapter_label: Option<String>,
    /// With `direct_images`: keep page URLs absolute instead of source-relative.
    pub absolute_pages: bool,
    /// Where the definition came from (e.g. `madara/en/BestManhuaCom.kt`).
    pub origin: Option<String>,
}

impl Default for MadaraConfig {
    fn default() -> Self {
        Self {
            first_page: 0,
            sort_orders: None,
            page_size: 12,
            without_ajax: false,
            author_search_supported: false,
            tag_prefix: "manga-genre/".into(),
            date_pattern: "MMMM d, yyyy".into(),
            style_page: "?style=list".into(),
            post_req: false,
            list_url: "manga/".into(),
            source_locale: None,
            select_desc: "div.description-summary div.summary__content, div.summary_content div.post-content_item > h5 + div, div.summary_content div.manga-excerpt, div.post-content div.manga-summary, div.post-content div.desc, div.c-page__content div.summary__content".into(),
            select_genre: "div.genres-content a".into(),
            select_test_async: "div.listing-chapters_wrap".into(),
            select_state: "div.post-content_item:contains(Status), div.post-content_item:contains(Statut), \
                div.post-content_item:contains(État), div.post-content_item:contains(حالة العمل), div.post-content_item:contains(Estado), div.post-content_item:contains(สถานะ),\
                div.post-content_item:contains(Stato), div.post-content_item:contains(Durum), div.post-content_item:contains(Statüsü), div.post-content_item:contains(Статус),\
                div.post-content_item:contains(状态), div.post-content_item:contains(الحالة), div.post-content_item:contains(Tình trạng)".into(),
            select_alt: ".post-content_item:contains(Alt) .summary-content, .post-content_item:contains(Nomes alternativos: ) .summary-content".into(),
            select_date: "span.chapter-release-date i".into(),
            select_chapter: "li.wp-manga-chapter".into(),
            select_body_page: "div.main-col-inner div.reading-content".into(),
            select_page: "div.page-break".into(),
            select_required_login: ".content-blocked, .login-required".into(),
            post_data_req: "action=manga_get_chapters&manga=".into(),
            variant: Variant::Base,
            direct_images: None,
            select_chapter_name: None,
            new_chapter_label: None,
            absolute_pages: false,
            origin: None,
        }
    }
}

const ONGOING: &[&str] = &[
    "مستمرة",
    "en curso",
    "ongoing",
    "on going",
    "OnGoing",
    "ativo",
    "en cours",
    "en cours 🟢",
    "en cours de publication",
    "activo",
    "đang tiến hành",
    "em lançamento",
    "онгоінг",
    "publishing",
    "devam ediyor",
    "em andamento",
    "in corso",
    "güncel",
    "berjalan",
    "продолжается",
    "updating",
    "lançando",
    "in arrivo",
    "emision",
    "en emision",
    "مستمر",
    "curso",
    "en marcha",
    "publicandose",
    "publicando",
    "连载中",
];
const FINISHED: &[&str] = &[
    "completed",
    "complete",
    "completo",
    "complété",
    "fini",
    "achevé",
    "terminé",
    "terminé ⚫",
    "tamamlandı",
    "đã hoàn thành",
    "hoàn thành",
    "مكتملة",
    "завершено",
    "завершен",
    "finished",
    "finalizado",
    "completata",
    "one-shot",
    "bitti",
    "tamat",
    "completado",
    "concluído",
    "concluido",
    "已完结",
    "bitmiş",
    "end",
    "منتهية",
];
const ABANDONED: &[&str] = &[
    "canceled",
    "cancelled",
    "cancelado",
    "cancellato",
    "cancelados",
    "dropped",
    "discontinued",
    "abandonné",
];
const PAUSED: &[&str] = &[
    "hiatus",
    "on hold",
    "pausado",
    "en espera",
    "en pause",
    "en attente",
];
const UPCOMING: &[&str] = &["upcoming", "لم تُنشَر بعد", "prochainement", "à venir"];

const SORT_AJAX: &[SortOrder] = &[
    SortOrder::Updated,
    SortOrder::UpdatedAsc,
    SortOrder::Popularity,
    SortOrder::PopularityAsc,
    SortOrder::Rating,
    SortOrder::RatingAsc,
    SortOrder::Newest,
    SortOrder::NewestAsc,
    SortOrder::Alphabetical,
    SortOrder::AlphabeticalDesc,
    SortOrder::Relevance,
];
const SORT_NO_AJAX: &[SortOrder] = &[
    SortOrder::Updated,
    SortOrder::Popularity,
    SortOrder::Rating,
    SortOrder::Newest,
    SortOrder::Alphabetical,
    SortOrder::Relevance,
];

const REQUEST_TEMPLATE: &str = "action=madara_load_more&page=0&template=madara-core%2Fcontent%2Fcontent-search&vars%5Bs%5D=&vars%5Bpaged%5D=1&vars%5Btemplate%5D=search&vars%5Bmeta_query%5D%5B0%5D%5Brelation%5D=AND&vars%5Bmeta_query%5D%5Brelation%5D=AND&vars%5Bpost_type%5D=wp-manga&vars%5Bpost_status%5D=publish&vars%5Bmanga_archives_item_layout%5D=default";

pub struct Madara {
    base: ParserBase,
    def: Arc<SourceDef<MadaraConfig>>,
    paged: PagedState,
    date_format: DateFormat,
    sort_orders: &'static [SortOrder],
    /// `HentaiCube.availableTags`.
    tags: Mutex<Option<OrderedSet<MangaTag>>>,
}

impl Engine for Madara {
    type Config = MadaraConfig;

    fn validate(def: &SourceDef<MadaraConfig>) -> Result<(), String> {
        let c = &def.config;
        for css in [
            &c.select_desc,
            &c.select_genre,
            &c.select_test_async,
            &c.select_state,
            &c.select_alt,
            &c.select_date,
            &c.select_chapter,
            &c.select_body_page,
            &c.select_page,
            &c.select_required_login,
        ] {
            try_selector(css)?;
        }
        for css in c.direct_images.iter().chain(&c.select_chapter_name) {
            try_selector(css)?;
        }
        Ok(())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<MadaraConfig>>,
    ) -> Self {
        let locale = def
            .config
            .source_locale
            .clone()
            .unwrap_or_else(|| source.locale.to_owned());
        let sort_orders = def.config.sort_orders.as_ref().map_or_else(
            || {
                if def.config.without_ajax {
                    SORT_NO_AJAX
                } else {
                    SORT_AJAX
                }
            },
            |orders| Box::leak(orders.clone().into_boxed_slice()) as &'static [SortOrder],
        );
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::with_first_page(def.config.page_size, def.config.first_page),
            date_format: DateFormat::new(&def.config.date_pattern, &locale),
            sort_orders,
            tags: Mutex::new(None),
            def,
        }
    }
}

impl Madara {
    fn cfg(&self) -> &MadaraConfig {
        &self.def.config
    }

    fn source_locale(&self) -> &str {
        self.cfg()
            .source_locale
            .as_deref()
            .unwrap_or(self.base.source.locale)
    }

    fn name(&self) -> String {
        self.base.source.name.to_owned()
    }

    // ---- list ----

    fn search_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let mut url = format!("https://{}", self.domain());
        let pages = page + 1;
        if pages > 1 {
            url += &format!("/page/{pages}");
        }
        url += "/?s=";
        if let Some(q) = &filter.query {
            url += &url_encoded(q);
        }
        url += "&post_type=wp-manga";
        // Known upstream bug: with no matching manga for the tags, the site returns everything.
        for tag in &filter.tags {
            url += &format!("&genre[]={}", tag.key);
        }
        for state in &filter.states {
            url += &format!("&status[]={}", state_param(*state)?);
        }
        if let Some(rating) = one_or_err(&filter.content_rating)? {
            url += "&adult=";
            url += match rating {
                ContentRating::Safe => "0",
                ContentRating::Adult => "1",
                ContentRating::Suggestive => "",
            };
        }
        if filter.year != 0 {
            url += &format!("&release={}", filter.year);
        }
        if let Some(author) = filter.author.as_deref().filter(|a| !a.is_empty()) {
            // should be like "minamida-usuke"
            url += &format!("&author={}", author.to_lowercase().replace(' ', "-"));
        }
        url += "&m_orderby=";
        url += match order {
            SortOrder::Popularity => "views",
            SortOrder::Updated => "latest",
            SortOrder::Newest => "new-manga",
            SortOrder::Alphabetical => "alphabet",
            SortOrder::Rating => "rating",
            _ => "",
        };
        Ok(url)
    }

    fn ajax_payload(
        page: i32,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<IndexMap<String, String>> {
        let mut p: IndexMap<String, String> = REQUEST_TEMPLATE
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        let mut set = |k: &str, v: String| {
            p.insert(k.to_owned(), v);
        };
        set("page", page.to_string());
        if let Some(q) = &filter.query {
            set("vars[s]", url_encoded(q));
        }
        if !filter.tags.is_empty() {
            set("vars[tax_query][0][taxonomy]", "wp-manga-genre".into());
            set("vars[tax_query][0][field]", "slug".into());
            for (i, tag) in filter.tags.iter().enumerate() {
                set(&format!("vars[tax_query][0][terms][{i}]"), tag.key.clone());
            }
            set("vars[tax_query][0][operator]", "IN".into());
        }
        if !filter.tags_exclude.is_empty() {
            set("vars[tax_query][1][taxonomy]", "wp-manga-genre".into());
            set("vars[tax_query][1][field]", "slug".into());
            for (i, tag) in filter.tags_exclude.iter().enumerate() {
                set(&format!("vars[tax_query][1][terms][{i}]"), tag.key.clone());
            }
            set("vars[tax_query][1][operator]", "NOT IN".into());
        }
        if filter.year != 0 {
            set("vars[tax_query][2][taxonomy]", "wp-manga-release".into());
            set("vars[tax_query][2][field]", "slug".into());
            set("vars[tax_query][2][terms][]", filter.year.to_string());
        }
        if !filter.tags.is_empty() || !filter.tags_exclude.is_empty() || filter.year != 0 {
            set("vars[tax_query][relation]", "AND".into());
        }
        let meta = |set: &mut dyn FnMut(&str, String), key: &str, order: &str| {
            set("vars[meta_key]", key.into());
            set("vars[orderby]", "meta_value_num".into());
            set("vars[order]", order.into());
        };
        match order {
            SortOrder::Popularity => meta(&mut set, "_wp_manga_views", "desc"),
            SortOrder::PopularityAsc => meta(&mut set, "_wp_manga_views", "asc"),
            SortOrder::Updated => meta(&mut set, "_latest_update", "desc"),
            SortOrder::UpdatedAsc => meta(&mut set, "_latest_update", "asc"),
            SortOrder::Newest | SortOrder::NewestAsc => {
                set("vars[orderby]", "date".into());
                set(
                    "vars[order]",
                    if order == SortOrder::Newest { "desc" } else { "asc" }.into(),
                );
            }
            SortOrder::Alphabetical | SortOrder::AlphabeticalDesc => {
                set("vars[orderby]", "post_title".into());
                set(
                    "vars[order]",
                    if order == SortOrder::Alphabetical {
                        "asc"
                    } else {
                        "desc"
                    }
                    .into(),
                );
            }
            SortOrder::Rating | SortOrder::RatingAsc => {
                let dir = if order == SortOrder::Rating { "DESC" } else { "ASC" };
                set(
                    "vars[meta_query][0][query_avarage_reviews][key]",
                    "_manga_avarage_reviews".into(),
                );
                set(
                    "vars[meta_query][0][query_total_reviews][key]",
                    "_manga_total_votes".into(),
                );
                set("vars[orderby][query_avarage_reviews]", dir.into());
                set("vars[orderby][query_total_reviews]", dir.into());
            }
            _ => set("vars[orderby]", String::new()),
        }
        // Upstream quirk: every state writes the same key, so only the last one is sent.
        for state in &filter.states {
            set("vars[meta_query][0][0][key]", "_wp_manga_status".into());
            set("vars[meta_query][0][0][compare]", "IN".into());
            set("vars[meta_query][0][0][value][]", state_param(*state)?.into());
        }
        if let Some(rating) = one_or_err(&filter.content_rating)? {
            set("vars[meta_query][0][1][key]", "manga_adult_content".into());
            set(
                "vars[meta_query][0][1][value]",
                match rating {
                    ContentRating::Adult => "a%3A1%3A%7Bi%3A0%3Bs%3A3%3A%22yes%22%3B%7D".into(),
                    _ => String::new(),
                },
            );
        }
        Ok(p)
    }

    /// The "you may also like" section of a title page.
    fn parse_related(&self, doc: &Document) -> Vec<Manga> {
        doc.select(".related-manga div.related-reading-wrap")
            .into_iter()
            .filter_map(|div| {
                let a = div.select_first("a")?;
                let href = a.attr_as_relative_url_or_null("href")?;
                let title = div.select_first(".widget-title")?.text();
                let cover = div.select_first("img").and_then(|i| i.src());
                Some(self.base.manga(&href, title, cover))
            })
            .collect()
    }

    fn parse_manga_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        let mut elements = doc.select("div.row.c-tabs-item__content");
        if elements.is_empty() {
            elements = doc.select("div.page-item-detail");
        }
        // Avoid "Content not found or removed" errors.
        elements
            .into_iter()
            .map(|div| {
                let href = div.select_first_or_err("a")?.attr_as_relative_url("href")?;
                let summary = div
                    .select_first(".tab-summary")
                    .or_else(|| div.select_first(".item-summary"));
                let author = summary
                    .and_then(|s| s.select_first(".mg_author, .mg_artists"))
                    .and_then(|e| e.select_first("a"))
                    .map(|a| a.own_text());
                let title = summary
                    .and_then(|s| s.select_first("h3, h4"))
                    .or_else(|| div.select_first(".manga-name, .post-title"))
                    .map(|e| e.text())
                    .unwrap_or_default();
                let rating = div
                    .select_first("span.total_votes")
                    .and_then(|e| e.own_text().trim().parse::<f32>().ok())
                    .map_or(RATING_UNKNOWN, |r| r / 5.0);
                let tags = summary
                    .and_then(|s| s.select_first(".mg_genres"))
                    .map(|g| {
                        g.select("a")
                            .into_iter()
                            .filter_map(|a| {
                                let title = a.text();
                                (!title.is_empty()).then(|| MangaTag {
                                    key: last_path_segment(a.attr("href")),
                                    title: to_title_case(&title),
                                    source: self.name(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let state_text = summary
                    .and_then(|s| s.select_first(".mg_status"))
                    .and_then(|e| e.select_first(".summary-content"))
                    .map(|e| e.own_text().to_lowercase())
                    .unwrap_or_default();
                Ok(Manga {
                    id: self.base.uid(&href),
                    public_url: to_absolute_url(&href, div.host().unwrap_or(&self.domain())),
                    url: href,
                    cover_url: div.select_first("img").and_then(|i| i.src()),
                    title,
                    alt_titles: OrderedSet::new(),
                    rating,
                    tags,
                    authors: author.into_iter().collect(),
                    state: list_state(&state_text),
                    source: self.name(),
                    content_rating: self.base.source_content_rating(),
                    large_cover_url: None,
                    description: None,
                    chapters: None,
                })
            })
            .collect()
    }

    // ---- details ----

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<DetailsPage> {
        let domain = self.domain();
        let href = doc
            .select_first("head meta[property='og:url']")
            .map(|m| to_relative_url(m.attr("content"), &domain))
            .unwrap_or_else(|| manga.url.clone());
        let chapters_in_page = !doc.select(&self.cfg().select_test_async).is_empty();
        let description = elements_html(&doc.select(&self.cfg().select_desc));
        let state = doc
            .select_first(&self.cfg().select_state)
            .and_then(|e| e.select_last("div.summary-content"))
            .and_then(|e| {
                let t = e.text().to_lowercase();
                // Upstream's details mapping has no "upcoming" branch.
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
        let alt = match doc.body().select(&self.cfg().select_alt).first() {
            Some(e) => table_value(e)?.text_or_null(),
            None => None,
        };
        let tags: OrderedSet<MangaTag> = doc
            .body()
            .select(&self.cfg().select_genre)
            .into_iter()
            .map(|a| MangaTag {
                key: last_path_segment(a.attr("href")),
                title: to_title_case(&a.text()),
                source: self.name(),
            })
            .collect();
        let adult = doc.select_first(".adult-confirm").is_some() || self.base.source.is_nsfw();
        let chapters = if chapters_in_page {
            Some(self.parse_chapters(&doc.body())?)
        } else {
            None
        };
        let manga_id = doc
            .select("div#manga-chapters-holder")
            .first()
            .map(|e| e.attr("data-id").to_owned());
        Ok(DetailsPage {
            manga: Manga {
                title: doc
                    .select_first("h1")
                    .and_then(|h| h.text_or_null())
                    .unwrap_or_else(|| manga.title.clone()),
                public_url: to_absolute_url(&href, &domain),
                url: href,
                tags,
                description: Some(description),
                alt_titles: alt.into_iter().collect(),
                state,
                content_rating: Some(if adult {
                    ContentRating::Adult
                } else {
                    ContentRating::Safe
                }),
                ..manga.clone()
            },
            chapters,
            manga_id: manga_id.unwrap_or_default(),
        })
    }

    /// Port of `getChapters` / the chapter part of `loadChapters` (same mapping).
    fn parse_chapters(&self, root: &Element<'_>) -> Result<Vec<MangaChapter>> {
        let items = root.select(&self.cfg().select_chapter);
        let mut builder = ChaptersBuilder::with_capacity(items.len());
        let mut index = 0;
        for li in items.iter().rev() {
            let a = li.select_first_or_err("a")?;
            let href = a.attr_as_relative_url("href")?;
            let date_text = li
                .select_first("a.c-new-tag")
                .map(|e| e.attr("title").to_owned())
                .or_else(|| li.select_first(&self.cfg().select_date).map(|e| e.text()));
            let date_text = if date_text.is_some() && date_text == self.cfg().new_chapter_label {
                // ManhwaLatino reads its label as a minute ago, the other subclasses as today.
                let when = match self.cfg().variant {
                    Variant::ManhwaLatino => "1 mins ago",
                    _ => "today",
                };
                Some(when.to_owned())
            } else {
                date_text
            };
            let name = match &self.cfg().select_chapter_name {
                Some(css) => li.select_first(css),
                None => a.select_first("p"),
            }
            .map_or_else(|| a.own_text(), |e| e.text());
            let chapter = MangaChapter {
                id: self.base.uid(&href),
                url: format!("{href}{}", self.cfg().style_page),
                title: Some(name),
                number: index as f32 + 1.0,
                volume: 0,
                branch: None,
                upload_date: parse_chapter_date(&self.date_format, date_text.as_deref()),
                scanlator: None,
                source: self.name(),
            };
            if builder.add(Some(chapter)) {
                index += 1;
            }
        }
        Ok(builder.into_vec())
    }

    async fn load_chapters(&self, manga_url: &str, manga_id: &str) -> Result<Vec<MangaChapter>> {
        let web = self.base.web();
        let response = if self.cfg().post_req {
            let url = format!("https://{}/wp-admin/admin-ajax.php", self.domain());
            web.post_payload(&url, &format!("{}{manga_id}", self.cfg().post_data_req), None)
                .await?
        } else {
            let url = format!(
                "{}/ajax/chapters/",
                to_absolute_url(manga_url, &self.domain()).trim_end_matches('/')
            );
            web.post_form_encoded(&url, &[], None).await?
        };
        self.parse_chapters(&Document::from_response(&response).root())
    }

    // ---- pages ----

    fn parse_pages(&self, doc: &Document, url: &str) -> Result<Vec<MangaPage>> {
        let domain = self.domain();
        let Some(protector) = doc.element_by_id("chapter-protector-data") else {
            if doc.select_first(&self.cfg().select_required_login).is_some() {
                return Err(Error::AuthRequired {
                    source_name: self.name(),
                });
            }
            let root = doc
                .body()
                .select_first(&self.cfg().select_body_page)
                .ok_or_else(|| Error::parse("No image found, try to log in", url))?;
            let mut pages = Vec::new();
            for div in root.select(&self.cfg().select_page) {
                for img in div.select_or_err("img")? {
                    let url = to_relative_url(&img.require_src()?, &domain);
                    pages.push(MangaPage {
                        id: self.base.uid(&url),
                        url,
                        preview: None,
                        source: self.name(),
                    });
                }
            }
            return Ok(pages);
        };
        let src = protector.attr("src");
        let html = match src.strip_prefix("data:text/javascript;base64,") {
            Some(b64) => String::from_utf8_lossy(&crypto::base64_decode(b64)?).into_owned(),
            None => protector.html(),
        };
        let password = substring_before(substring_after(&html, "wpmangaprotectornonce='"), "';");
        let data_json = substring_before(substring_after(&html, "chapter_data='"), "';").replace("\\/", "/");
        let data: serde_json::Value = serde_json::from_str(&data_json)?;
        let field = |k: &str| {
            data.get(k)
                .and_then(|v| v.as_str())
                .ok_or_else(|| Error::parse(format!("chapter_data.{k} missing"), url))
        };
        let mut salted = b"Salted__".to_vec();
        salted.extend_from_slice(&crypto::decode_hex(field("s")?)?);
        salted.extend_from_slice(&crypto::base64_decode(field("ct")?)?);
        let raw = crypto::decrypt_salted(&crypto::base64_encode(&salted), password)?;
        let list: String = raw
            .chars()
            .filter(|c| !matches!(c, '[' | ']' | '\\' | '"'))
            .collect();
        Ok(list
            .split(',')
            .map(|u| MangaPage {
                id: self.base.uid(u),
                url: u.to_owned(),
                preview: None,
                source: self.name(),
            })
            .collect())
    }

    // ---- filter options ----

    fn parse_tags(&self, doc: &Document) -> Result<OrderedSet<MangaTag>> {
        let body = doc.body();
        let root1 = body
            .select_first("header")
            .and_then(|h| h.select_first("ul.second-menu"));
        let root2 = body
            .select_first("div.genres_wrap")
            .and_then(|d| d.select_first("ul.list-unstyled"));
        if root1.is_none() && root2.is_none() {
            return Err(Error::parse("Root not found", doc.url().as_str()));
        }
        let items: Vec<Element<'_>> = root1
            .into_iter()
            .chain(root2)
            .flat_map(|r| r.select("li"))
            .collect();
        let mut tags = OrderedSet::new();
        let mut keys = std::collections::HashSet::new();
        for li in items {
            let Some(a) = li.select_first("a") else { continue };
            let trimmed = a.attr("href").trim_end_matches('/');
            // Kotlin substringAfterLast(prefix, "") → "" when the prefix is absent.
            let key = trimmed
                .rfind(&self.cfg().tag_prefix)
                .map_or("", |i| &trimmed[i + self.cfg().tag_prefix.len()..]);
            if key.is_empty() || !keys.insert(key.to_owned()) {
                continue;
            }
            let own = a.own_text();
            let title = if own.is_empty() {
                a.select_first(".menu-image-title").and_then(|e| e.text_or_null())
            } else {
                Some(own)
            };
            let Some(title) = title else { continue };
            tags.insert(MangaTag {
                key: key.to_owned(),
                title: to_title_case_locale(&title, self.source_locale()),
                source: self.name(),
            });
        }
        Ok(tags)
    }
}

struct DetailsPage {
    manga: Manga,
    chapters: Option<Vec<MangaChapter>>,
    manga_id: String,
}

fn state_param(state: MangaState) -> Result<&'static str> {
    Ok(match state {
        MangaState::Ongoing => "on-going",
        MangaState::Finished => "end",
        MangaState::Abandoned => "canceled",
        MangaState::Paused => "on-hold",
        MangaState::Upcoming => "upcoming",
        other => return Err(Error::Unsupported(format!("{other} not supported"))),
    })
}

/// Port of `oneOrThrowIfMany()`.
fn one_or_err<T: Copy>(set: &OrderedSet<T>) -> Result<Option<T>> {
    match set.len() {
        0 => Ok(None),
        1 => Ok(set.first().copied()),
        _ => Err(Error::Unsupported(
            "multiple values are not supported by this source".into(),
        )),
    }
}

fn list_state(text: &str) -> Option<MangaState> {
    [
        (ONGOING, MangaState::Ongoing),
        (FINISHED, MangaState::Finished),
        (ABANDONED, MangaState::Abandoned),
        (PAUSED, MangaState::Paused),
        (UPCOMING, MangaState::Upcoming),
    ]
    .into_iter()
    .find(|(set, _)| set.contains(&text))
    .map(|(_, s)| s)
}

/// `href.removeSuffix("/").substringAfterLast('/')`.
fn last_path_segment(href: &str) -> String {
    let trimmed = href.strip_suffix('/').unwrap_or(href);
    trimmed.rsplit('/').next().unwrap_or(trimmed).to_owned()
}

/// Port of `Element.tableValue()`: the second child of the first ancestor with
/// exactly two children.
fn table_value<'a>(el: &Element<'a>) -> Result<Element<'a>> {
    el.parents()
        .into_iter()
        .find_map(|p| {
            let children = p.children();
            (children.len() == 2).then(|| children[1])
        })
        .ok_or_else(|| {
            Error::parse(
                format!("Cannot find tableValue for node {}", el.text()),
                el.base_url().as_str(),
            )
        })
}

// ---- dates: port of parseChapterDate / parseRelativeDate ----

fn ends_with_any(s: &str, words: &[&str]) -> bool {
    let s = s.to_lowercase();
    words.iter().any(|w| s.ends_with(&w.to_lowercase()))
}

fn starts_with_any(s: &str, words: &[&str]) -> bool {
    let s = s.to_lowercase();
    words.iter().any(|w| s.starts_with(&w.to_lowercase()))
}

/// `WordSet.anyWordIn`: case-insensitive *substring* test (so `"h"` matches a lot).
fn any_word_in(s: &str, words: &[&str]) -> bool {
    let s = s.to_lowercase();
    words.iter().any(|w| s.contains(&w.to_lowercase()))
}

fn start_of_day(days_ago: i64) -> i64 {
    let day = Local::now().date_naive() - Duration::days(days_ago);
    Local
        .from_local_datetime(&day.and_hms_opt(0, 0, 0).expect("midnight"))
        .earliest()
        .map_or(0, |d| d.timestamp_millis())
}

pub(crate) fn parse_chapter_date(format: &DateFormat, date: Option<&str>) -> i64 {
    let Some(date) = date else { return 0 };
    let d = date.to_lowercase();
    static ORDINAL: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"\d(st|nd|rd|th)").expect("regex"));
    static ORDINAL_TOKEN: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"\d\D\D").expect("regex"));
    static NON_DIGIT: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"\D").expect("regex"));
    if ends_with_any(
        &d,
        &[
            " ago",
            "atrás",
            " hace",
            " publicado",
            " назад",
            " önce",
            " trước",
            "مضت",
            " h",
            " d",
            " días",
            " jour",
            " horas",
            " heure",
            " mins",
            " minutos",
            " minute",
            " mois",
        ],
    ) || starts_with_any(&d, &["há ", "منذ", "il y a"])
    {
        parse_relative_date(&d)
    } else if starts_with_any(&d, &["yesterday", "يوم واحد"]) {
        start_of_day(1)
    } else if starts_with_any(&d, &["today"]) {
        start_of_day(0)
    } else if starts_with_any(&d, &["يومين"]) {
        start_of_day(2)
    } else if ORDINAL.is_match(date) {
        let cleaned: Vec<String> = date
            .split(' ')
            .map(|t| {
                if ORDINAL_TOKEN.is_match(t) {
                    NON_DIGIT.replace_all(t, "").into_owned()
                } else {
                    t.to_owned()
                }
            })
            .collect();
        format.parse_safe(Some(&cleaned.join(" ")))
    } else {
        format.parse_safe(Some(date))
    }
}

fn parse_relative_date(date: &str) -> i64 {
    static NUMBER: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"(\d+)").expect("regex"));
    let Some(n) = NUMBER.find(date).and_then(|m| m.as_str().parse::<i64>().ok()) else {
        return 0;
    };
    let now = Local::now();
    let shifted = if any_word_in(date, &["detik", "segundo", "second", "ثوان"]) {
        Some(now - Duration::seconds(n))
    } else if any_word_in(
        date,
        &[
            "menit",
            "dakika",
            "min",
            "minute",
            "minutes",
            "minuto",
            "mins",
            "phút",
            "минут",
            "دقيقة",
        ],
    ) {
        Some(now - Duration::minutes(n))
    } else if any_word_in(
        date,
        &[
            "jam",
            "saat",
            "heure",
            "hora",
            "horas",
            "hour",
            "hours",
            "h",
            "ساعات",
            "ساعة",
        ],
    ) {
        Some(now - Duration::hours(n))
    } else if any_word_in(
        date,
        &[
            "hari", "gün", "jour", "día", "dia", "day", "días", "days", "d", "день",
        ],
    ) {
        Some(now - Duration::days(n))
    } else if any_word_in(date, &["month", "months", "أشهر", "mois", "meses", "mes"]) {
        u32::try_from(n)
            .ok()
            .and_then(|m| now.checked_sub_months(Months::new(m)))
    } else if any_word_in(date, &["year"]) {
        u32::try_from(n)
            .ok()
            .and_then(|y| now.checked_sub_months(Months::new(y.saturating_mul(12))))
    } else {
        None
    };
    // Keep `Datelike` in use for the calendar arithmetic above.
    shifted
        .filter(|d| d.year() > 0)
        .map_or(0, |d| d.timestamp_millis())
}

#[async_trait]
impl AuthProvider for Madara {
    fn auth_url(&self) -> String {
        format!("https://{}", self.domain())
    }

    fn is_authorized(&self) -> bool {
        let cookies = self.base.ctx.http.cookies().for_domain(&self.domain());
        cookies
            .iter()
            .any(|(name, _)| name.contains("wordpress_logged_in"))
    }

    async fn username(&self) -> Result<String> {
        let doc = self.base.get_doc("/").await?;
        match doc.select_first(".c-user_name") {
            Some(name) => Ok(name.text()),
            None if doc.select_first("#loginform").is_some() => Err(Error::AuthRequired {
                source_name: self.name(),
            }),
            None => Err(Error::parse("Cannot find username", doc.url().as_str())),
        }
    }
}

#[async_trait]
impl MangaParser for Madara {
    fn auth(&self) -> Option<&dyn AuthProvider> {
        Some(self)
    }

    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        self.sort_orders
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
            is_tags_exclusion_supported: !self.cfg().without_ajax,
            is_search_supported: true,
            is_search_with_filters_supported: true,
            is_year_supported: true,
            is_author_search_supported: self.cfg().author_search_supported,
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
        let web = self.base.web();
        if let Some(url) = self.variant_list_url(page, order, filter)? {
            let list = self.parse_variant_list(&Document::from_response(&web.get(&url).await?))?;
            paginator.on_list_received(offset, page, list.len());
            return Ok(list);
        }
        let response = if self.cfg().without_ajax {
            web.get(&self.search_url(page, order, filter)?).await?
        } else {
            let payload = Self::ajax_payload(page, order, filter)?;
            let pairs: Vec<(&str, &str)> = payload.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            web.post_form_encoded(
                &format!("https://{}/wp-admin/admin-ajax.php", self.domain()),
                &pairs,
                None,
            )
            .await?
        };
        let list = self.parse_manga_list(&Document::from_response(&response))?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_related(&self, seed: &Manga) -> Result<Vec<Manga>> {
        let related = self.parse_related(&self.base.get_doc(&seed.url).await?);
        if related.is_empty() {
            // Deviation: upstream fails on pages without this section; search by words instead.
            return crate::explore::find_related(self, seed).await;
        }
        Ok(related)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let response = self.base.web().get(&self.base.absolute_url(&manga.url)).await?;
        if matches!(self.cfg().variant, Variant::MangaDna | Variant::MangaDass) {
            return self.parse_dna_details(manga, &Document::from_response(&response));
        }
        let mut page = self.parse_details(manga, &Document::from_response(&response))?;
        if self.cfg().variant == Variant::HentaiCube {
            page.manga.tags = self.known_tags(&page.manga.tags).await;
        }
        let chapters = match page.chapters {
            Some(_) if self.cfg().variant == Variant::ManhwaLatino => {
                self.load_latino_chapters(&manga.url, response).await?
            }
            Some(c) => c,
            None if self.cfg().variant == Variant::ToonFr => {
                self.load_toon_fr_chapters(&page.manga.url).await?
            }
            None if self.cfg().variant == Variant::MangaGg => {
                self.load_paged_chapters(&page.manga.url).await?
            }
            None => self.load_chapters(&page.manga.url, &page.manga_id).await?,
        };
        Ok(Manga {
            chapters: Some(chapters),
            ..page.manga
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let url = self.base.absolute_url(&chapter.url);
        let response = self.base.web().get(&url).await?;
        if let Some(images) = &self.cfg().direct_images {
            return self.parse_direct_pages(&Document::from_response(&response), images);
        }
        self.parse_pages(&Document::from_response(&response), &url)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        if self.cfg().variant == Variant::HentaiCube {
            return Ok(FilterOptions {
                available_tags: self.cube_tags().await?,
                ..FilterOptions::default()
            });
        }
        let url = format!("https://{}/{}", self.domain(), self.cfg().list_url);
        let response = self.base.web().get(&url).await?;
        if self.cfg().variant.has_plain_list() {
            // These subclasses clear the states and content ratings.
            return Ok(FilterOptions {
                available_tags: self.parse_variant_tags(&Document::from_response(&response))?,
                ..FilterOptions::default()
            });
        }
        Ok(FilterOptions {
            available_tags: self.parse_tags(&Document::from_response(&response))?,
            available_states: [
                MangaState::Ongoing,
                MangaState::Finished,
                MangaState::Abandoned,
                MangaState::Paused,
                MangaState::Upcoming,
            ]
            .into_iter()
            .collect(),
            available_content_rating: [ContentRating::Safe, ContentRating::Adult].into_iter().collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    fn parser(toml_extra: &str) -> Arc<dyn MangaParser> {
        let pack = format!(
            "[[source]]\nname = \"TESTMADARA\"\ntitle = \"Test\"\nlocale = \"en\"\ndomains = [\"example.org\"]\n{toml_extra}"
        );
        let entries = super::super::load_pack::<Madara>(&pack).unwrap();
        (entries[0].factory)(ParserContext::new(rustatsu_net::HttpClient::new().unwrap()))
    }

    fn madara(toml_extra: &str) -> Madara {
        let pack = format!(
            "[[source]]\nname = \"TESTMADARA\"\ntitle = \"Test\"\nlocale = \"en\"\ndomains = [\"example.org\"]\n{toml_extra}"
        );
        let pack: super::super::Pack<MadaraConfig> = toml::from_str(&pack).unwrap();
        let def = pack.sources.into_iter().next().unwrap();
        let info: &'static SourceInfo = Box::leak(Box::new(SourceInfo::new("TESTMADARA", "Test", "en")));
        Madara::create(
            ParserContext::new(rustatsu_net::HttpClient::new().unwrap()),
            info,
            &["example.org"],
            Arc::new(def),
        )
    }

    const LIST: &str = r#"<div class="page-item-detail"><div class="item-thumb"><a href="https://example.org/manga/solo/"><img data-src="https://example.org/c.jpg"></a></div>
      <div class="item-summary"><h3><a href="https://example.org/manga/solo/">Solo Leveling</a></h3>
      <div class="mg_genres"><a href="https://example.org/manga-genre/action/">action</a></div>
      <div class="mg_status"><div class="summary-content">OnGoing</div></div></div>
      <span class="total_votes">4.5</span></div>"#;

    const DETAILS: &str = r#"<html><head><meta property="og:url" content="https://example.org/manga/solo/"></head><body>
      <h1> Solo Leveling </h1>
      <div class="summary_content">
        <div class="post-content_item"><div class="summary-heading"><h5>Alternative</h5></div><div class="summary-content">나 혼자만 레벨업</div></div>
        <div class="post-content_item"><div class="summary-heading"><h5>Status</h5></div><div class="summary-content">Completed</div></div>
      </div>
      <div class="genres-content"><a href="https://example.org/manga-genre/fantasy/">fantasy</a></div>
      <div class="description-summary"><div class="summary__content"><p>Hunters.</p></div></div>
      <div class="listing-chapters_wrap"><ul>
        <li class="wp-manga-chapter"><a href="https://example.org/manga/solo/chapter-2/">Chapter 2</a><span class="chapter-release-date"><i>March 5, 2024</i></span></li>
        <li class="wp-manga-chapter"><a href="https://example.org/manga/solo/chapter-1/">Chapter 1</a><span class="chapter-release-date"><i>March 1, 2024</i></span></li>
      </ul></div></body></html>"#;

    #[test]
    fn parses_list() {
        let p = madara("");
        let doc = Document::parse(
            LIST,
            Url::parse("https://example.org/wp-admin/admin-ajax.php").unwrap(),
        );
        let list = p.parse_manga_list(&doc).unwrap();
        assert_eq!(list.len(), 1);
        let m = &list[0];
        assert_eq!(m.url, "/manga/solo/");
        assert_eq!(m.title, "Solo Leveling");
        assert_eq!(m.rating, 0.9);
        assert_eq!(m.tags.first().unwrap().key, "action");
        assert_eq!(m.tags.first().unwrap().title, "Action");
        // "ongoing" is in the set; the mixed-case "OnGoing" entry never matches after lowercasing.
        assert_eq!(m.state, Some(MangaState::Ongoing));
        assert_eq!(m.cover_url.as_deref(), Some("https://example.org/c.jpg"));
    }

    #[test]
    fn parses_details_with_inline_chapters() {
        let p = madara("");
        let doc = Document::parse(DETAILS, Url::parse("https://example.org/manga/solo/").unwrap());
        let page = p.parse_details(&p.base.manga_stub("/manga/solo/"), &doc).unwrap();
        assert_eq!(page.manga.title, "Solo Leveling");
        assert_eq!(page.manga.state, Some(MangaState::Finished));
        assert_eq!(
            page.manga.alt_titles.first().map(String::as_str),
            Some("나 혼자만 레벨업")
        );
        assert_eq!(page.manga.description.as_deref(), Some("<p>Hunters.</p>"));
        assert_eq!(page.manga.content_rating, Some(ContentRating::Safe));
        let chapters = page.chapters.unwrap();
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].title.as_deref(), Some("Chapter 1"));
        assert_eq!(chapters[0].number, 1.0);
        assert_eq!(chapters[0].url, "/manga/solo/chapter-1/?style=list");
        assert_eq!(
            chapters[0].id,
            rustatsu_model::generate_uid("TESTMADARA", "/manga/solo/chapter-1/")
        );
        assert_eq!(chapters[1].upload_date, 1_709_596_800_000);
    }

    #[test]
    fn ajax_payload_matches_upstream() {
        let mut filter = MangaListFilter::search("solo lev");
        filter.states.insert(MangaState::Ongoing);
        filter.states.insert(MangaState::Finished);
        let p = Madara::ajax_payload(2, SortOrder::Popularity, &filter).unwrap();
        assert_eq!(p["page"], "2");
        assert_eq!(p["vars[s]"], "solo+lev");
        assert_eq!(p["vars[meta_key]"], "_wp_manga_views");
        assert_eq!(p["template"], "madara-core%2Fcontent%2Fcontent-search");
        assert_eq!(
            p["vars[meta_query][0][0][value][]"], "end",
            "only the last state survives"
        );
        let body = rustatsu_net::encode_form_already_encoded(
            &p.iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect::<Vec<_>>(),
        );
        assert!(
            body.starts_with(
                "action=madara_load_more&page=2&template=madara-core%2Fcontent%2Fcontent-search"
            )
        );
    }

    #[test]
    fn search_url_without_ajax() {
        let p = madara("without_ajax = true");
        let url = p
            .search_url(1, SortOrder::Alphabetical, &MangaListFilter::search("x y"))
            .unwrap();
        assert_eq!(
            url,
            "https://example.org/page/2/?s=x+y&post_type=wp-manga&m_orderby=alphabet"
        );
        assert_eq!(parser("without_ajax = true").available_sort_orders().len(), 6);
    }

    #[test]
    fn chapter_dates() {
        let f = DateFormat::new("dd/MM/yyyy", "en");
        assert_eq!(parse_chapter_date(&f, Some("05/03/2024")), 1_709_596_800_000);
        // Ordinals are stripped per space-separated token, as upstream does: "5th," loses
        // its comma too, so "MMMM d, yyyy" no longer matches (0 upstream as well).
        assert_eq!(
            parse_chapter_date(&DateFormat::new("MMMM d, yyyy", "en"), Some("March 5th, 2024")),
            0
        );
        assert_eq!(
            parse_chapter_date(&DateFormat::new("d MMMM yyyy", "en"), Some("5th March 2024")),
            1_709_596_800_000
        );
        assert_eq!(parse_chapter_date(&f, None), 0);
        let two_hours = parse_chapter_date(&f, Some("2 hours ago"));
        let expected = (Local::now() - Duration::hours(2)).timestamp_millis();
        assert!((two_hours - expected).abs() < 5_000);
    }

    #[test]
    fn invalid_selectors_are_rejected_at_load() {
        let pack = "[[source]]\nname = \"BAD\"\ntitle = \"Bad\"\ndomains = [\"x.org\"]\nselect_page = \"div:contains(\"\n";
        assert!(super::super::load_pack::<Madara>(pack).unwrap().is_empty());
    }
}
