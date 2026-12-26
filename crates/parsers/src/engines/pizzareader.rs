//! PizzaReader engine. Port of `site/pizzareader/PizzaReaderParser.kt`.
//!
//! PizzaReader sites expose a JSON API (`/api/comics`, `/api/search/<q>`,
//! `/api/comics/<slug>`, `/api/read/...`). Upstream is a `SinglePageMangaParser`:
//! the whole catalogue comes in one response and filters are applied client-side.

use std::sync::Arc;

use async_trait::async_trait;
use rustatsu_model::{
    ContentRating, FilterCapabilities, FilterOptions, Manga, MangaChapter, MangaListFilter, MangaPage,
    MangaState, MangaTag, OrderedSet, RATING_UNKNOWN, SortOrder, SourceInfo,
};
use serde::Deserialize;
use serde_json::Value;

use super::{Engine, SourceDef};
use crate::base::ParserBase;
use crate::config::ConfigKey;
use crate::context::ParserContext;
use crate::parser::MangaParser;
use crate::util::date::DateFormat;
use crate::util::json::JsonExt;
use crate::util::url::{to_relative_url, url_encoded};
use crate::{Error, Result};

/// Per-source overrides (upstream `override val`s).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PizzaReaderConfig {
    pub ongoing_filter: Option<String>,
    pub completed_filter: Option<String>,
    pub hiatus_filter: Option<String>,
    pub abandoned_filter: Option<String>,
}

const SORT_ORDERS: &[SortOrder] = &[SortOrder::Alphabetical];

const ONGOING: &[&str] = &[
    "en cours",
    "in corso",
    "in corso (cadenza irregolare)",
    "in corso (irregolare)",
    "in corso (mensile)",
    "in corso (quindicinale)",
    "in corso (settimanale)",
    // Upstream quirk kept: this entry is capitalised, so it never matches the
    // lowercased status it is compared with.
    "In corso (bisettimanale)",
];
const FINISHED: &[&str] = &["terminé", "concluso", "completato"];
const PAUSED: &[&str] = &["in pausa", "in corso (in pausa)"];
const ABANDONED: &[&str] = &["droppato"];

pub struct PizzaReader {
    base: ParserBase,
    ongoing_filter: String,
    completed_filter: String,
    hiatus_filter: String,
    abandoned_filter: String,
}

impl Engine for PizzaReader {
    type Config = PizzaReaderConfig;

    fn validate(_def: &SourceDef<PizzaReaderConfig>) -> Result<(), String> {
        Ok(())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<PizzaReaderConfig>>,
    ) -> Self {
        let c = &def.config;
        let or = |v: &Option<String>, d: &str| v.clone().unwrap_or_else(|| d.to_owned());
        Self {
            base: ParserBase::new(ctx, source, domains),
            ongoing_filter: or(&c.ongoing_filter, "in corso"),
            completed_filter: or(&c.completed_filter, "concluso"),
            hiatus_filter: or(&c.hiatus_filter, "in pausa"),
            abandoned_filter: or(&c.abandoned_filter, "droppato"),
        }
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

/// Kotlin `JSONObject.getString` on a value that may be a number or a string.
fn string_of(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

fn parse_state(status: &str) -> Option<MangaState> {
    let s = status.to_lowercase();
    let s = s.as_str();
    if ONGOING.contains(&s) {
        Some(MangaState::Ongoing)
    } else if FINISHED.contains(&s) {
        Some(MangaState::Finished)
    } else if PAUSED.contains(&s) {
        Some(MangaState::Paused)
    } else if ABANDONED.contains(&s) {
        Some(MangaState::Abandoned)
    } else {
        None
    }
}

impl PizzaReader {
    fn name(&self) -> String {
        self.base.source.name.to_owned()
    }

    fn add_manga(&self, href: String, j: &Value) -> Manga {
        // Upstream: `getString("adult").toInt()`; 0 is safe, anything else adult.
        let adult = j.int_or("adult", 1) != 0;
        // Deviation: upstream rebuilds `alt_titles` by string surgery on the
        // serialised JSON array, which turns an empty array into the title "[]" and
        // leaves escape sequences in place. The array is read as JSON instead.
        let alt_titles = j
            .get("alt_titles")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| string_of(Some(v))).collect())
            .unwrap_or_default();
        let rating = string_of(j.get("rating"))
            .and_then(|r| r.parse::<f32>().ok())
            .map_or(RATING_UNKNOWN, |r| r / 10.0);
        Manga {
            id: self.base.uid(&href),
            public_url: self.base.absolute_url(&href),
            url: href,
            cover_url: string_of(j.get("thumbnail")),
            title: string_of(j.get("title")).unwrap_or_default(),
            description: string_of(j.get("description")),
            alt_titles,
            rating,
            tags: OrderedSet::new(),
            authors: string_of(j.get("author")).into_iter().collect(),
            state: string_of(j.get("status")).as_deref().and_then(parse_state),
            content_rating: adult.then_some(ContentRating::Adult),
            chapters: None,
            large_cover_url: None,
            source: self.name(),
        }
    }

    /// Client-side filtering of `/api/comics`, mirroring upstream's flags exactly.
    fn matches(&self, j: &Value, filter: &MangaListFilter) -> Result<bool> {
        let genres = j
            .get("genres")
            .map(Value::to_string)
            .unwrap_or_default()
            .to_lowercase();
        let mut found_tag = true;
        let mut found_tag_exclude = true;
        let mut found_state = true;
        let mut found_rating = true;
        if !filter.tags.is_empty() {
            found_tag = filter.tags.iter().any(|t| genres.contains(&t.key.to_lowercase()));
        }
        if !filter.tags_exclude.is_empty() {
            // Upstream quirk kept: passes when *any* excluded tag is absent.
            found_tag_exclude = filter
                .tags_exclude
                .iter()
                .any(|t| !genres.contains(&t.key.to_lowercase()));
        }
        if !filter.states.is_empty() {
            let status = string_of(j.get("status")).unwrap_or_default().to_lowercase();
            found_state = match one_or_err(&filter.states)? {
                Some(state) => {
                    let needle = match state {
                        MangaState::Paused => self.hiatus_filter.as_str(),
                        MangaState::Ongoing => self.ongoing_filter.as_str(),
                        MangaState::Finished => self.completed_filter.as_str(),
                        MangaState::Abandoned => self.abandoned_filter.as_str(),
                        _ => "",
                    };
                    status.contains(&needle.to_lowercase())
                }
                None => false,
            };
        }
        if !filter.content_rating.is_empty() {
            let adult = j.int_or("adult", 0);
            found_rating = match one_or_err(&filter.content_rating)? {
                Some(ContentRating::Adult) => adult == 1,
                Some(_) => adult == 0,
                None => false,
            };
        }
        Ok(found_state && found_tag && found_tag_exclude && found_rating)
    }

    fn parse_list(&self, json: &Value, filter: Option<&MangaListFilter>) -> Result<Vec<Manga>> {
        let comics = json
            .get("comics")
            .and_then(Value::as_array)
            .ok_or_else(|| Error::parse("no comics array", self.base.domain()))?;
        let mut out = Vec::with_capacity(comics.len());
        for j in comics {
            if let Some(filter) = filter
                && !self.matches(j, filter)?
            {
                continue;
            }
            let href = format!("/api{}", string_of(j.get("url")).unwrap_or_default());
            out.push(self.add_manga(href, j));
        }
        Ok(out)
    }

    fn parse_details(&self, manga: &Manga, json: &Value) -> Result<Manga> {
        let comic = json
            .get("comic")
            .ok_or_else(|| Error::parse("no comic object", &manga.url))?;
        let domain = self.base.domain();
        let date_format = DateFormat::new("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", "en-US");
        let tags = comic
            .get("genres")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|g| MangaTag {
                        key: string_of(g.get("slug")).unwrap_or_default(),
                        title: string_of(g.get("name")).unwrap_or_default(),
                        source: self.name(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let chapters = comic
            .get("chapters")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .rev()
                    .enumerate()
                    .map(|(i, j)| {
                        let url = format!(
                            "/api{}",
                            to_relative_url(&string_of(j.get("url")).unwrap_or_default(), &domain)
                        );
                        MangaChapter {
                            id: self.base.uid(&url),
                            title: string_of(j.get("full_title")),
                            number: i as f32 + 1.0,
                            volume: 0,
                            url,
                            scanlator: None,
                            upload_date: date_format.parse_safe(j.str_or_null("updated_at").as_deref()),
                            branch: None,
                            source: self.name(),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Manga {
            tags,
            chapters: Some(chapters),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, json: &Value, url: &str) -> Result<Vec<MangaPage>> {
        let pages = json
            .get("chapter")
            .and_then(|c| c.get("pages"))
            .and_then(Value::as_array)
            .ok_or_else(|| Error::parse("no chapter pages", url))?;
        // Deviation: upstream splits the serialised array on `","` and then calls
        // `drop(1)`, which loses the first page and leaves a stray quote on the last
        // URL. The array is read as JSON instead, keeping every page.
        Ok(pages
            .iter()
            .filter_map(|v| string_of(Some(v)))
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
impl MangaParser for PizzaReader {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        SORT_ORDERS
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
            is_tags_exclusion_supported: true,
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
        // `SinglePageMangaParser`: everything comes in the first request.
        if offset > 0 {
            return Ok(Vec::new());
        }
        let domain = self.base.domain();
        if let Some(query) = filter.query() {
            let url = format!("https://{domain}/api/search/{}", url_encoded(query));
            let json: Value = self.base.web().get(&url).await?.json()?;
            self.parse_list(&json, None)
        } else {
            let url = format!("https://{domain}/api/comics");
            let json: Value = self.base.web().get(&url).await?.json()?;
            self.parse_list(&json, Some(filter))
        }
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        let mut path = link.path_segments()?.filter(|s| !s.is_empty() && *s != "api");
        let slug = path.next().filter(|s| *s == "comics").and(path.next())?;
        Some(format!("/api/comics/{slug}"))
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let json: Value = self
            .base
            .web()
            .get(&self.base.absolute_url(&manga.url))
            .await?
            .json()?;
        self.parse_details(manga, &json)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let url = self.base.absolute_url(&chapter.url);
        let json: Value = self.base.web().get(&url).await?.json()?;
        self.parse_pages(&json, &url)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_states: [
                MangaState::Ongoing,
                MangaState::Finished,
                MangaState::Paused,
                MangaState::Abandoned,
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

    fn parser() -> PizzaReader {
        let pack: super::super::Pack<PizzaReaderConfig> = toml::from_str(
            "[[source]]\nname = 'TESTPIZZA'\ntitle = 'Test'\nlocale = 'fr'\ndomains = ['example.org']\n\
             ongoing_filter = 'en cours'\ncompleted_filter = 'terminé'",
        )
        .unwrap();
        let def = Arc::new(pack.sources.into_iter().next().unwrap());
        let info: &'static SourceInfo = Box::leak(Box::new(SourceInfo::new("TESTPIZZA", "Test", "fr")));
        PizzaReader::create(
            ParserContext::new(rustatsu_net::HttpClient::new().unwrap()),
            info,
            &["example.org"],
            def,
        )
    }

    const COMICS: &str = r#"{"comics":[
        {"title":"Batuque","thumbnail":"https://example.org/b.jpg","description":"D",
         "alt_titles":["バトゥーキ"],"author":"Sako Toshio","genres":[{"name":"Action","slug":"action"}],
         "status":"Terminé","adult":0,"rating":4.6,"url":"/comics/batuque"},
        {"title":"Other","thumbnail":"https://example.org/o.jpg","description":"E",
         "alt_titles":[],"author":"X","genres":[{"name":"Drame","slug":"drame"}],
         "status":"En cours","adult":1,"rating":"8","url":"/comics/other"}]}"#;

    #[test]
    fn parses_and_filters_list() {
        let p = parser();
        let json: Value = serde_json::from_str(COMICS).unwrap();
        let all = p.parse_list(&json, Some(&MangaListFilter::default())).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].url, "/api/comics/batuque");
        assert_eq!(all[0].public_url, "https://example.org/api/comics/batuque");
        assert_eq!(all[0].state, Some(MangaState::Finished));
        assert!((all[0].rating - 0.46).abs() < 1e-6);
        assert_eq!(all[0].alt_titles.iter().next().unwrap(), "バトゥーキ");
        assert!(all[1].alt_titles.is_empty());
        assert_eq!(all[1].content_rating, Some(ContentRating::Adult));
        assert_eq!(all[1].state, Some(MangaState::Ongoing));

        let mut f = MangaListFilter::default();
        f.states.insert(MangaState::Finished);
        let finished = p.parse_list(&json, Some(&f)).unwrap();
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].title, "Batuque");

        let mut f = MangaListFilter::default();
        f.tags.insert(MangaTag {
            key: "drame".into(),
            title: "Drame".into(),
            source: "TESTPIZZA".into(),
        });
        assert_eq!(p.parse_list(&json, Some(&f)).unwrap()[0].title, "Other");
    }

    #[test]
    fn parses_details_and_pages() {
        let p = parser();
        let manga = p.base.manga_stub("/api/comics/batuque");
        let json: Value = serde_json::from_str(
            r#"{"comic":{"genres":[{"name":"Action","slug":"action"}],"chapters":[
                {"full_title":"Ch 2","url":"/read/batuque/fr/ch/2","updated_at":"2026-07-06T21:31:50.000000Z"},
                {"full_title":"Ch 1","url":"https://example.org/read/batuque/fr/ch/1","updated_at":null}]}}"#,
        )
        .unwrap();
        let d = p.parse_details(&manga, &json).unwrap();
        let chapters = d.chapters.unwrap();
        assert_eq!(chapters[0].title.as_deref(), Some("Ch 1"));
        assert_eq!(chapters[0].url, "/api/read/batuque/fr/ch/1");
        assert_eq!(chapters[0].upload_date, 0);
        assert_eq!(chapters[1].number, 2.0);
        assert_eq!(chapters[1].upload_date, 1_783_373_510_000);
        assert_eq!(d.tags.iter().next().unwrap().key, "action");

        let pages: Value =
            serde_json::from_str(r#"{"chapter":{"pages":["https://e.org/1.jpg","https://e.org/2.png"]}}"#)
                .unwrap();
        let pages = p.parse_pages(&pages, "u").unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].url, "https://e.org/1.jpg");
    }
}
