//! FuzzyDoodle theme engine. Port of `site/fuzzydoodle/FuzzyDoodleParser.kt`.

use std::sync::Arc;

use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::sites::prelude::*;
use crate::util::html::elements_html;

/// The upstream subclasses that still answered in December 2026.
pub const HAND_PACK: &str = r#"
[[source]]
name = "HENTAISLAYER"
title = "HentaiSlayer"
locale = "ar"
content_type = "HENTAI"
domains = ["hentaislayer.net"]
ongoing_value = "مستمر"
finished_value = "مكتمل"
abandoned_value = "متوقف"
manga_value = "مانجا"
manhua_value = "مانهوا"
comics_value = "كوميكس"
states = ["ONGOING", "FINISHED", "ABANDONED"]
content_types = ["MANGA", "MANHUA", "COMICS"]
origin = "fuzzydoodle/ar/HentaiSlayer.kt"

[[source]]
name = "LELSCANVF"
title = "LelScanFr"
locale = "fr"
domains = ["lelscanfr.com"]
ongoing_value = "en-cours"
finished_value = "termin"
states = ["ONGOING", "FINISHED"]
origin = "fuzzydoodle/fr/LelScanVf.kt"
"#;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FuzzyDoodleConfig {
    pub page_size: usize,
    pub ongoing_value: String,
    pub finished_value: String,
    pub paused_value: String,
    pub abandoned_value: String,
    pub manga_value: String,
    pub manhwa_value: String,
    pub manhua_value: String,
    pub comics_value: String,
    pub date_pattern: String,
    /// `getFilterOptions().copy(...)` overrides.
    pub states: Vec<MangaState>,
    pub content_types: Vec<ContentType>,
    pub origin: Option<String>,
}

impl Default for FuzzyDoodleConfig {
    fn default() -> Self {
        Self {
            page_size: 24,
            ongoing_value: "ongoing".into(),
            finished_value: "completed".into(),
            paused_value: "haitus".into(),
            abandoned_value: "dropped".into(),
            manga_value: "manga".into(),
            manhwa_value: "manhwa".into(),
            manhua_value: "manhua".into(),
            comics_value: "bande-dessinee".into(),
            date_pattern: "MMMM d, yyyy".into(),
            states: vec![
                MangaState::Ongoing,
                MangaState::Finished,
                MangaState::Paused,
                MangaState::Abandoned,
            ],
            content_types: vec![
                ContentType::Manga,
                ContentType::Manhwa,
                ContentType::Manhua,
                ContentType::Comics,
            ],
            origin: None,
        }
    }
}

const STATES: &[(MangaState, &[&str])] = &[
    (MangaState::Ongoing, &["en cours", "ongoing", "مستمر"]),
    (
        MangaState::Finished,
        &["terminé", "dropped", "cancelled", "متوقف"],
    ),
    (
        MangaState::Abandoned,
        &["canceled", "cancelled", "dropped", "abandonné"],
    ),
    (
        MangaState::Paused,
        &["hiatus", "on Hold", "en pause", "en attente"],
    ),
];

const UNITS: &[(&[&str], Unit)] = &[
    (&["detik", "segundo", "second", "ثوان"], Unit::Second),
    (
        &["menit", "dakika", "min", "phút", "минут", "دقيقة"],
        Unit::Minute,
    ),
    (
        &["jam", "saat", "heure", "hora", "h", "ساعات", "ساعة"],
        Unit::Hour,
    ),
    (&["hari", "gün", "jour", "día", "dia", "d", "день"], Unit::Day),
    (&["month", "أشهر", "mois"], Unit::Month),
    (&["week", "semana"], Unit::Week),
    (&["year"], Unit::Year),
];

pub struct FuzzyDoodle {
    base: ParserBase,
    def: Arc<SourceDef<FuzzyDoodleConfig>>,
    paged: PagedState,
    date_format: DateFormat,
}

impl Engine for FuzzyDoodle {
    type Config = FuzzyDoodleConfig;

    fn validate(_def: &SourceDef<FuzzyDoodleConfig>) -> Result<(), String> {
        Ok(())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<FuzzyDoodleConfig>>,
    ) -> Self {
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::new(def.config.page_size),
            date_format: DateFormat::new(&def.config.date_pattern, source.locale),
            def,
        }
    }
}

impl FuzzyDoodle {
    fn list_url(&self, page: i32, filter: &MangaListFilter) -> Result<String> {
        let c = &self.def.config;
        let kind = match one_or_err(&filter.types)? {
            Some(ContentType::Manga) => &c.manga_value,
            Some(ContentType::Manhwa) => &c.manhwa_value,
            Some(ContentType::Manhua) => &c.manhua_value,
            Some(ContentType::Comics) => &c.comics_value,
            _ => "",
        };
        let status = match one_or_err(&filter.states)? {
            Some(MangaState::Ongoing) => &c.ongoing_value,
            Some(MangaState::Finished) => &c.finished_value,
            Some(MangaState::Paused) => &c.paused_value,
            Some(MangaState::Abandoned) => &c.abandoned_value,
            _ => "",
        };
        let mut url = format!("https://{}/manga?page={page}&type={kind}", self.domain());
        if let Some(q) = &filter.query {
            url += &format!("&title={}", url_encoded(q));
        }
        url += &format!("&status={status}");
        for tag in &filter.tags {
            url += &format!("&genre%5B%5D={}", tag.key);
        }
        Ok(url)
    }

    fn parse_list(&self, doc: &Document) -> Vec<Manga> {
        doc.select("div#card-real")
            .into_iter()
            .filter_map(|div| {
                let href = div.select_first("a")?.attr("href");
                Some(self.base.manga(
                    href,
                    div.select_first("h2").map(|e| e.text()).unwrap_or_default(),
                    div.select_first("img").and_then(|i| i.src()),
                ))
            })
            .collect()
    }

    /// Everything but the chapters, and the number of chapter pages.
    fn parse_details(&self, manga: &Manga, doc: &Document) -> (Manga, i32) {
        let last_page = doc
            .select("ul.pagination li[onclick]")
            .iter()
            .filter_map(|li| {
                substring_before(substring_after_last(li.attr("onclick"), "="), "'")
                    .parse()
                    .ok()
            })
            .fold(1, i32::max);
        let state = doc
            .select_first("a[href*=status] span")
            .map(|e| e.text().to_lowercase())
            .unwrap_or_default();
        let author = doc
            .select_first(
                "div#buttons + div.hidden p:contains(Auteur) span, div#buttons + div.hidden p:contains(Author) span, div#buttons + div.hidden p:contains(المؤلف) span",
            )
            .and_then(|e| e.text_or_null());
        let details = Manga {
            // Upstream's selector for alternative titles (`div.flex gap-1:contains(..)`) is
            // missing a dot and never matches.
            alt_titles: OrderedSet::new(),
            state: STATES
                .iter()
                .find(|(_, words)| words.contains(&state.as_str()))
                .map(|(s, _)| *s),
            authors: author.into_iter().collect(),
            description: Some(elements_html(&doc.select("div:has(> p#description) p"))),
            tags: doc
                .select("div.flex > a.inline-block")
                .iter()
                .map(|a| self.base.tag(substring_after_last(a.attr("href"), "="), a.text()))
                .collect(),
            ..manga.clone()
        };
        (details, last_page)
    }

    fn parse_chapters(&self, doc: &Document) -> Result<Vec<MangaChapter>> {
        map_chapters(&doc.select("div#chapters-list > a[href]"), false, |_, a| {
            let href = a.attr_as_relative_url("href")?;
            let number: String = substring_after_last(&href, "/")
                .replace('-', ".")
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            let date = a
                .select_first("div.gap-3 span, div:has( #item-title) span.mt-1")
                .map(|e| e.text())
                .unwrap_or_default();
            Ok(Some(MangaChapter {
                upload_date: self.parse_date(&date),
                ..self.base.chapter(
                    &href,
                    Some(
                        a.select_first("div.gap-2, #item-title")
                            .map(|e| e.text())
                            .unwrap_or_default(),
                    ),
                    number.parse().unwrap_or(0.0),
                )
            }))
        })
    }

    fn parse_date(&self, date: &str) -> i64 {
        let d = date.to_lowercase();
        if d.ends_with(" ago") || d.ends_with("مضت") || d.starts_with("il y a") || d.starts_with("منذ")
        {
            relative_date(&d, UNITS)
        } else {
            self.date_format.parse_safe(Some(date))
        }
    }
}

#[async_trait]
impl MangaParser for FuzzyDoodle {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Newest]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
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
        _order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let list = self.parse_list(&self.base.get_doc(&self.list_url(page, filter)?).await?);
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        Some(link.to_string())
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let url = self.base.absolute_url(&manga.url);
        let (details, last_page, mut chapters) = {
            let doc = self.base.get_doc(&url).await?;
            let (details, last_page) = self.parse_details(manga, &doc);
            (details, last_page, self.parse_chapters(&doc)?)
        };
        let rest = futures::future::try_join_all((2..=last_page).map(|page| {
            let url = format!("{url}?page={page}");
            async move { self.parse_chapters(&self.base.get_doc(&url).await?) }
        }))
        .await?;
        chapters.extend(rest.into_iter().flatten());
        chapters.reverse();
        Ok(Manga {
            chapters: Some(chapters),
            ..details
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.base
            .get_doc(&chapter.url)
            .await?
            .select("div#chapter-container > img")
            .into_iter()
            .map(|img| Ok(self.base.page(img.require_src()?)))
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/manga").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("div.mt-1 div.items-center:has(label)")
                .into_iter()
                .filter_map(|e| {
                    let key = e.select_first("input")?.attr("value");
                    let title = e
                        .select_first("label")
                        .map_or_else(|| key.to_owned(), |l| l.text());
                    Some(self.base.tag(key, title))
                })
                .collect(),
            available_states: self.def.config.states.iter().copied().collect(),
            available_content_types: self.def.config.content_types.iter().copied().collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::doc;

    #[test]
    fn list_details_and_chapters() {
        let p: FuzzyDoodle = super::super::testing::from_pack(HAND_PACK, "LELSCANVF");
        let list = p.parse_list(&doc(
            r#"<div id="card-real"><a href="https://lelscanfr.com/manga/a"><img src="/a.jpg"><h2>A</h2></a></div>"#,
        ));
        assert_eq!(list[0].url, "https://lelscanfr.com/manga/a");
        let page = doc(
            r#"<a href="/manga?status=en-cours"><span>En cours</span></a><div><p id="description">Text</p></div>
            <div id="chapters-list"><a href="/manga/a/10-5"><div class="gap-2">Dix</div><div class="gap-3"><span>il y a 2 jours</span></div></a></div>
            <ul class="pagination"><li onclick="window.location.href='?page=3'"></li></ul>"#,
        );
        let (m, last) = p.parse_details(&list[0], &page);
        assert_eq!((m.state, last), (Some(MangaState::Ongoing), 3));
        assert_eq!(m.description.as_deref(), Some("Text"));
        let c = p.parse_chapters(&page).unwrap();
        assert_eq!(c[0].number, 10.5);
        assert!(c[0].upload_date > 0);
    }

    #[test]
    fn hentaislayer_chapter_dates() {
        let p: FuzzyDoodle = super::super::testing::from_pack(HAND_PACK, "HENTAISLAYER");
        let c = p
            .parse_chapters(&doc(r#"<div id="chapters-list"><a href="https://site.test/manga/a/1"><div><div class="flex flex-col"><span id="item-title">Chapter 1</span><span dir="ltr" class=" text-xs mt-1">10 hours ago</span></div><div><p class="flex items-center gap-1"><span>7281</span></p></div></div></a></div>"#))
            .unwrap();
        assert_eq!(c[0].title.as_deref(), Some("Chapter 1"));
        assert!(
            (c[0].upload_date - time_ago(10, Unit::Hour)).abs() < 5_000,
            "{}",
            c[0].upload_date
        );
    }
}
