//! Things the app does with any source: related titles, opening a web link and moving to a
//! mirror. Ports of `RelatedMangaFinder`, `LinkResolver` and `MirrorSwitcher`.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

use futures::StreamExt;
use futures::future::BoxFuture;
use rustatsu_model::{Manga, MangaListFilter, SortOrder};
use url::Url;

use crate::config::ConfigKey;
use crate::parser::MangaParser;
use crate::registry::{self, SourceEntry};
use crate::{Error, ParserContext, Result};

/// Upstream sends one search per word, all at once. That is a lot for one website.
const MAX_WORDS: usize = 5;
const PARALLEL_SEARCHES: usize = 2;

fn contains_ignore_case(text: &str, word: &str) -> bool {
    text.to_lowercase().contains(&word.to_lowercase())
}

/// Titles that share a rare word with `seed`: the smallest non-empty search result wins.
pub(crate) async fn find_related<P: MangaParser + ?Sized>(parser: &P, seed: &Manga) -> Result<Vec<Manga>> {
    if !parser.filter_capabilities().is_search_supported {
        return Ok(Vec::new());
    }
    let mut words: Vec<&str> = Vec::new();
    for word in std::iter::once(&seed.title)
        .chain(&seed.alt_titles)
        .flat_map(|t| t.split_whitespace())
    {
        // Deviation: upstream also searches for "a", "of" and "-".
        if word.chars().filter(|c| c.is_alphanumeric()).count() > 2 && !words.contains(&word) {
            words.push(word);
        }
    }
    words.sort_by_key(|w| std::cmp::Reverse(w.chars().count()));
    words.truncate(MAX_WORDS);
    let order = search_order(parser);
    let searches: Vec<_> = words
        .into_iter()
        .map(|word| async move {
            let filter = MangaListFilter {
                query: Some(word.to_owned()),
                ..Default::default()
            };
            let mut list = parser.get_list(0, order, &filter).await?;
            list.retain(|m| {
                m.id != seed.id
                    && std::iter::once(&m.title)
                        .chain(&m.alt_titles)
                        .any(|t| contains_ignore_case(t, word))
            });
            Ok(list)
        })
        .collect();
    let results: Vec<Result<Vec<Manga>>> = futures::stream::iter(searches)
        .buffered(PARALLEL_SEARCHES)
        .collect()
        .await;
    let mut error = None;
    let mut best: Option<Vec<Manga>> = None;
    let mut answered = false;
    for result in results {
        match result {
            Ok(list) => {
                answered = true;
                if !list.is_empty() && best.as_ref().is_none_or(|b| list.len() < b.len()) {
                    best = Some(list);
                }
            }
            // Deviation: upstream gives up when a single search fails.
            Err(e) => error = Some(e),
        }
    }
    match (best, error) {
        (Some(list), _) => Ok(list),
        (None, Some(e)) if !answered => Err(e),
        _ => Ok(Vec::new()),
    }
}

/// Port of `bestSortOrder`.
fn search_order<P: MangaParser + ?Sized>(parser: &P) -> SortOrder {
    if parser.available_sort_orders().contains(&SortOrder::Relevance) {
        SortOrder::Relevance
    } else {
        parser.default_sort_order()
    }
}

fn mirrors(parser: &dyn MangaParser) -> &'static [&'static str] {
    match parser.base().domain_key {
        ConfigKey::Domain(presets) => presets,
        _ => &[],
    }
}

/// The source a web address belongs to. Working sources win over hidden ones that share a
/// domain.
pub fn source_of_link(ctx: &ParserContext, link: &Url) -> Option<&'static SourceEntry> {
    let bare = |s: &str| s.trim_start_matches("www.").to_ascii_lowercase();
    let host = bare(link.host_str()?);
    let (working, hidden): (Vec<_>, Vec<_>) = registry::all_sources()
        .iter()
        .partition(|s| !registry::is_disabled(s.info.name));
    let candidates: Vec<_> = working
        .into_iter()
        .chain(hidden)
        .map(|entry| {
            let parser = (entry.factory)(ctx.clone());
            let domains: Vec<_> = mirrors(parser.as_ref())
                .iter()
                .map(|d| bare(d))
                .chain([bare(&parser.domain())])
                .filter(|d| !d.is_empty())
                .collect();
            (entry, parser, domains)
        })
        .collect();
    // Upstream compares with the registrable domain, which covers subdomains.
    let same = |d: &str| host == d || host.strip_suffix(d).is_some_and(|rest| rest.ends_with('.'));
    // Deviation: sites often keep their name and only change the ending.
    let name = |d: &str| d.rsplit_once('.').map(|(name, _)| name.to_owned());
    let own_name = name(&host).filter(|n| n.len() > 5 && !n.contains('.'));
    let moved = |d: &str| own_name.is_some() && name(d) == own_name;
    let find = |matches: &dyn Fn(&str) -> bool| {
        candidates
            .iter()
            .find(|(_, parser, domains)| {
                domains.iter().any(|d| matches(d)) && parser.link_url(link).is_some()
            })
            .map(|(entry, ..)| *entry)
    };
    find(&same).or_else(|| find(&moved))
}

/// Opens a title by the address of its page.
pub async fn resolve_link(parser: &dyn MangaParser, link: &Url) -> Result<Manga> {
    let url = parser
        .link_url(link)
        .ok_or_else(|| Error::parse("This address does not lead to a title", link.as_str()))?;
    let stub = Manga {
        public_url: link.to_string(),
        ..parser.base().manga_stub(&url)
    };
    let same = |m: &Manga| Url::parse(&m.public_url).is_ok_and(|u| same_page(&u, link));
    let mut seed = match parser.get_details(&stub).await {
        Ok(seed) => seed,
        // Deviation: some sites show a name in the address but need a number to load the
        // title. The search knows both.
        Err(e) => {
            let words = slug_words(link);
            // Spelling differs ("first class" and "First-Class"), so one word may do better.
            let longest = words.split(' ').max_by_key(|w| w.chars().count());
            for query in [words.as_str(), longest.unwrap_or_default()] {
                if let Some(listed) = search(parser, query).await.into_iter().find(same) {
                    return parser.get_details(&listed).await;
                }
            }
            return Err(e);
        }
    };
    if seed.title.is_empty() {
        // Most parsers leave the title as it was in the list. Deviation: upstream can only
        // search by other names then, so take the title from the page.
        seed.title = page_title(parser, link)
            .await
            .unwrap_or_else(|| crate::util::to_title_case(&slug_words(link)));
    }
    let has_chapters = seed.chapters.as_ref().is_some_and(|c| !c.is_empty());
    let query = std::iter::once(&seed.title)
        .chain(&seed.alt_titles)
        .find(|t| !t.is_empty())
        .cloned();
    let listed = match &query {
        Some(q) => search(parser, q).await.into_iter().find(same),
        None => None,
    };
    match listed {
        // The list knows the id the app uses everywhere else.
        Some(m) => Ok(Manga {
            description: seed.description,
            chapters: seed.chapters,
            tags: if seed.tags.is_empty() { m.tags } else { seed.tags },
            state: seed.state.or(m.state),
            large_cover_url: seed.large_cover_url.or(m.large_cover_url),
            cover_url: m.cover_url.or(seed.cover_url),
            authors: if seed.authors.is_empty() {
                m.authors
            } else {
                seed.authors
            },
            alt_titles: if seed.alt_titles.is_empty() {
                m.alt_titles
            } else {
                seed.alt_titles
            },
            ..m
        }),
        None if has_chapters && !seed.title.is_empty() => Ok(seed),
        None => Err(Error::parse("No title was found at this address", link.as_str())),
    }
}

async fn search(parser: &dyn MangaParser, query: &str) -> Vec<Manga> {
    if query.is_empty() || !parser.filter_capabilities().is_search_supported {
        return Vec::new();
    }
    let filter = MangaListFilter {
        query: Some(query.to_owned()),
        ..Default::default()
    };
    let list = parser.get_list(0, search_order(parser), &filter).await;
    list.unwrap_or_default()
}

/// `/series/some-title/` → `some title`.
fn slug_words(link: &Url) -> String {
    link.path_segments()
        .and_then(|mut s| s.rfind(|s| !s.is_empty()))
        .map(|slug| slug.replace(['-', '_'], " "))
        .unwrap_or_default()
}

fn same_page(a: &Url, b: &Url) -> bool {
    a.host_str() == b.host_str()
        && a.path().trim_end_matches('/') == b.path().trim_end_matches('/')
        && (a.query() == b.query() || a.query().is_none() || b.query().is_none())
}

async fn page_title(parser: &dyn MangaParser, link: &Url) -> Option<String> {
    let doc = parser.base().get_doc(link.as_str()).await.ok()?;
    let heading = doc.select("h1").iter().filter_map(|e| e.text_or_null()).next();
    heading
        .or_else(|| {
            doc.select_first("meta[property=\"og:title\"]")?
                .attr_or_null("content")
        })
        .or_else(|| doc.select_first("title")?.text_or_null())
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
}

/// Moves a source to another of its addresses when the current one stopped working.
#[derive(Default)]
pub struct MirrorSwitcher {
    /// Sources without any working mirror, so each failure does not try them all again.
    given_up: Mutex<HashSet<&'static str>>,
    switching: OnceLock<Arc<tokio::sync::Mutex<()>>>,
}

impl MirrorSwitcher {
    /// Runs `load` with the other addresses of `parser`. The one that works is kept.
    pub async fn retry<'a, T: Send>(
        &self,
        parser: &dyn MangaParser,
        valid: impl Fn(&T) -> bool + Send,
        load: impl Fn() -> BoxFuture<'a, Result<T>> + Send,
    ) -> Option<T> {
        let base = parser.base();
        let name = base.source.name;
        let available = mirrors(parser);
        let current = parser.domain();
        if available.len() < 2 || !available.contains(&current.as_str()) || self.is_given_up(name) {
            return None;
        }
        let guard = self.switching.get_or_init(Arc::default);
        let _guard = guard.lock().await;
        if self.is_given_up(name) {
            return None;
        }
        let set = |domain: &str| {
            let value = (available.first() != Some(&domain)).then(|| domain.to_owned());
            base.ctx.config.set(name, base.domain_key.key(), value);
        };
        let redirect = redirected_host(parser, &current).await;
        let others = available
            .iter()
            .map(|d| (*d).to_owned())
            .filter(|d| *d != current && Some(d) != redirect.as_ref());
        for domain in redirect.clone().into_iter().chain(others) {
            set(&domain);
            if let Ok(found) = load().await
                && valid(&found)
            {
                tracing::info!(source = name, from = %current, to = %domain, "mirror switched");
                return Some(found);
            }
        }
        set(&current);
        if let Ok(mut given_up) = self.given_up.lock() {
            given_up.insert(name);
        }
        None
    }

    fn is_given_up(&self, name: &str) -> bool {
        self.given_up.lock().is_ok_and(|g| g.contains(name))
    }
}

/// Port of `findRedirect`.
async fn redirected_host(parser: &dyn MangaParser, current: &str) -> Option<String> {
    let response = parser
        .web_client()
        .head(&format!("https://{current}"))
        .await
        .ok()?;
    let host = response.url.host_str()?.to_owned();
    (host != current).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::FutureExt;
    use rustatsu_model::{FilterCapabilities, FilterOptions, MangaChapter, MangaPage, SourceInfo};

    use crate::ParserBase;

    struct Fake(ParserBase);

    impl Fake {
        fn new() -> Self {
            let info: &'static SourceInfo = Box::leak(Box::new(SourceInfo::new("FAKE", "Fake", "en")));
            let ctx = ParserContext::new(rustatsu_net::HttpClient::new().unwrap());
            Self(ParserBase::new(
                ctx,
                info,
                &["a.invalid", "b.invalid", "c.invalid"],
            ))
        }

        fn titles(&self) -> Vec<Manga> {
            ["Blue Lantern Diary", "Blue Sky", "Blue Lantern", "Red Sky"]
                .iter()
                .enumerate()
                .map(|(i, t)| self.0.manga(&format!("/manga/{i}/"), *t, None))
                .collect()
        }
    }

    #[async_trait::async_trait]
    impl MangaParser for Fake {
        fn base(&self) -> &ParserBase {
            &self.0
        }
        fn available_sort_orders(&self) -> &'static [SortOrder] {
            &[SortOrder::Updated]
        }
        fn filter_capabilities(&self) -> FilterCapabilities {
            FilterCapabilities {
                is_search_supported: true,
                ..Default::default()
            }
        }
        async fn get_list(&self, _: usize, _: SortOrder, filter: &MangaListFilter) -> Result<Vec<Manga>> {
            let query = filter.query().unwrap_or_default().to_owned();
            if query == "Diary" {
                return Err(Error::parse("offline", ""));
            }
            let mut titles = self.titles();
            titles.retain(|m| contains_ignore_case(&m.title, &query));
            Ok(titles)
        }
        async fn get_details(&self, manga: &Manga) -> Result<Manga> {
            Ok(Manga {
                alt_titles: ["Blue Sky".to_owned()].into_iter().collect(),
                title: "Blue Sky".into(),
                description: Some("found".into()),
                ..manga.clone()
            })
        }
        async fn get_pages(&self, _: &MangaChapter) -> Result<Vec<MangaPage>> {
            Ok(Vec::new())
        }
        async fn get_filter_options(&self) -> Result<FilterOptions> {
            Ok(FilterOptions::default())
        }
    }

    #[tokio::test]
    async fn related_titles_share_the_rarest_word() {
        let parser = Fake::new();
        let seed = &parser.titles()[0];
        // "Diary" fails, "Blue" finds two others, "Lantern" one.
        let found = parser.get_related(seed).await.unwrap();
        let names: Vec<_> = found.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(names, ["Blue Lantern"]);
    }

    #[tokio::test]
    async fn links_become_listed_titles() {
        let parser = Fake::new();
        let link = |s: &str| Url::parse(s).unwrap();
        let found = resolve_link(&parser, &link("https://a.invalid/manga/1"))
            .await
            .unwrap();
        // The address lacks the final slash; the id is still the one from the list.
        assert_eq!(found.id, parser.titles()[1].id);
        assert_eq!(found.description.as_deref(), Some("found"));
        assert!(
            resolve_link(&parser, &link("https://a.invalid/about"))
                .await
                .is_err()
        );
    }

    #[test]
    fn sources_are_found_by_domain() {
        let ctx = ParserContext::new(rustatsu_net::HttpClient::new().unwrap());
        let find = |s: &str| source_of_link(&ctx, &Url::parse(s).unwrap()).map(|s| s.info.name);
        assert_eq!(find("https://www.mangapill.com/manga/1/x"), Some("MANGAPILL"));
        assert_eq!(
            find("https://mangadex.org/title/0123456789-abcdef/name"),
            Some("MANGADEX")
        );
        assert_eq!(find("https://mangapill.net/manga/1/x"), Some("MANGAPILL"));
        assert_eq!(find("https://notmangapill.com/"), None);
        let webtoon = |lang| format!("https://www.webtoons.com/{lang}/drama/x/list?title_no=1");
        assert_eq!(find(&webtoon("en")), Some("WEBTOONS_EN"));
        assert_eq!(find(&webtoon("zh-hant")), Some("WEBTOONS_ZH"));
        assert_eq!(find("https://example.org/"), None);
    }

    #[tokio::test]
    async fn a_working_mirror_is_kept() {
        let parser = Fake::new();
        let switcher = MirrorSwitcher::default();
        let works_on = |wanted: &'static str| {
            let parser = &parser;
            move || {
                let right = parser.domain() == wanted;
                async move { Ok(if right { vec![1] } else { Vec::new() }) }.boxed()
            }
        };
        let valid = |v: &Vec<i32>| !v.is_empty();
        assert_eq!(
            switcher.retry(&parser, valid, works_on("c.invalid")).await,
            Some(vec![1])
        );
        assert_eq!(parser.domain(), "c.invalid");
        // Nothing works: back to the last address, and no second round.
        assert_eq!(switcher.retry(&parser, valid, works_on("none")).await, None);
        assert_eq!(parser.domain(), "c.invalid");
        assert_eq!(switcher.retry(&parser, valid, works_on("a.invalid")).await, None);
    }
}
