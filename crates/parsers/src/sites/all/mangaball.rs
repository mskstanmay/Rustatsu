//! MangaBall, one source per language. Port of `site/all/MangaBall.kt` of kotatsu-parsers-redo.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::sites::prelude::*;

/// A source and the language codes the site files its chapters under.
#[rustfmt::skip]
pub static SOURCES: &[(SourceInfo, &[&str])] = &[
    (SourceInfo::new("MANGABALL_AR", "Manga Ball (Arabic)", "ar"), &["ar"]),
    (SourceInfo::new("MANGABALL_BG", "Manga Ball (Bulgarian)", "bg"), &["bg"]),
    (SourceInfo::new("MANGABALL_BN", "Manga Ball (Bengali)", "bn"), &["bn"]),
    (SourceInfo::new("MANGABALL_CA", "Manga Ball (Catalan)", "ca"), &["ca", "ca-ad", "ca-es", "ca-fr", "ca-it", "ca-pt"]),
    (SourceInfo::new("MANGABALL_CS", "Manga Ball (Czech)", "cs"), &["cs"]),
    (SourceInfo::new("MANGABALL_DA", "Manga Ball (Danish)", "da"), &["da"]),
    (SourceInfo::new("MANGABALL_DE", "Manga Ball (German)", "de"), &["de"]),
    (SourceInfo::new("MANGABALL_EL", "Manga Ball (Greek)", "el"), &["el"]),
    (SourceInfo::new("MANGABALL_EN", "Manga Ball (English)", "en"), &["en"]),
    (SourceInfo::new("MANGABALL_ES", "Manga Ball (Spanish)", "es"), &["es", "es-ar", "es-mx", "es-es", "es-la", "es-419"]),
    (SourceInfo::new("MANGABALL_FA", "Manga Ball (Persian)", "fa"), &["fa"]),
    (SourceInfo::new("MANGABALL_FI", "Manga Ball (Finnish)", "fi"), &["fi"]),
    (SourceInfo::new("MANGABALL_FR", "Manga Ball (French)", "fr"), &["fr"]),
    (SourceInfo::new("MANGABALL_HE", "Manga Ball (Hebrew)", "he"), &["he"]),
    (SourceInfo::new("MANGABALL_HI", "Manga Ball (Hindi)", "hi"), &["hi"]),
    (SourceInfo::new("MANGABALL_HU", "Manga Ball (Hungarian)", "hu"), &["hu"]),
    (SourceInfo::new("MANGABALL_ID", "Manga Ball (Indonesian)", "id"), &["id"]),
    (SourceInfo::new("MANGABALL_IS", "Manga Ball (Icelandic)", "is"), &["ib", "ib-is", "is"]),
    (SourceInfo::new("MANGABALL_IT", "Manga Ball (Italian)", "it"), &["it", "it-it"]),
    (SourceInfo::new("MANGABALL_JA", "Manga Ball (Japanese)", "ja"), &["ja", "jp"]),
    (SourceInfo::new("MANGABALL_KN", "Manga Ball (Kannada)", "kn"), &["kn", "kn-in", "kn-my", "kn-sg", "kn-tw"]),
    (SourceInfo::new("MANGABALL_KO", "Manga Ball (Korean)", "ko"), &["ko", "kr"]),
    (SourceInfo::new("MANGABALL_ML", "Manga Ball (Malayalam)", "ml"), &["ml", "ml-in", "ml-my", "ml-sg", "ml-tw"]),
    (SourceInfo::new("MANGABALL_MS", "Manga Ball (Malay)", "ms"), &["ms"]),
    (SourceInfo::new("MANGABALL_NE", "Manga Ball (Nepali)", "ne"), &["ne"]),
    (SourceInfo::new("MANGABALL_NL", "Manga Ball (Dutch)", "nl"), &["nl", "nl-be"]),
    (SourceInfo::new("MANGABALL_NO", "Manga Ball (Norwegian)", "no"), &["no"]),
    (SourceInfo::new("MANGABALL_PL", "Manga Ball (Polish)", "pl"), &["pl"]),
    (SourceInfo::new("MANGABALL_PTBR", "Manga Ball (Portuguese)", "pt"), &["pt-br", "pt-pt"]),
    (SourceInfo::new("MANGABALL_RO", "Manga Ball (Romanian)", "ro"), &["ro"]),
    (SourceInfo::new("MANGABALL_RU", "Manga Ball (Russian)", "ru"), &["ru"]),
    (SourceInfo::new("MANGABALL_SK", "Manga Ball (Slovak)", "sk"), &["sk"]),
    (SourceInfo::new("MANGABALL_SL", "Manga Ball (Slovenian)", "sl"), &["sl"]),
    (SourceInfo::new("MANGABALL_SQ", "Manga Ball (Albanian)", "sq"), &["sq"]),
    (SourceInfo::new("MANGABALL_SR", "Manga Ball (Serbian)", "sr"), &["sr", "sr-cyrl"]),
    (SourceInfo::new("MANGABALL_SV", "Manga Ball (Swedish)", "sv"), &["sv"]),
    (SourceInfo::new("MANGABALL_TA", "Manga Ball (Tamil)", "ta"), &["ta"]),
    (SourceInfo::new("MANGABALL_TH", "Manga Ball (Thai)", "th"), &["th", "th-hk", "th-kh", "th-la", "th-my", "th-sg"]),
    (SourceInfo::new("MANGABALL_TR", "Manga Ball (Turkish)", "tr"), &["tr"]),
    (SourceInfo::new("MANGABALL_UK", "Manga Ball (Ukrainian)", "uk"), &["uk"]),
    (SourceInfo::new("MANGABALL_VI", "Manga Ball (Vietnamese)", "vi"), &["vi"]),
    (SourceInfo::new("MANGABALL_ZH", "Manga Ball (Chinese)", "zh"), &["cn", "zh", "zh-cn", "zh-hk", "zh-mo", "zh-sg", "zh-tw"]),
];

const PAGE_SIZE: usize = 24;
const COVERS: &str = "https://bulbasaur.poke-black-and-white.net/covers";
const SHOW_ADULT: ConfigKey = ConfigKey::ShowSuspiciousContent(false);
const ADULT_TAGS: &[&str] = &[
    "Adult",
    "Ecchi",
    "Mature",
    "Smut",
    "Hentai",
    "Manhwa 18+",
    "Sexual Violence",
];
const STATES: &[(MangaState, &str)] = &[
    (MangaState::Ongoing, "ongoing"),
    (MangaState::Finished, "completed"),
    (MangaState::Paused, "hiatus"),
    (MangaState::Abandoned, "cancelled"),
];
const TYPES: &[(ContentType, &str)] = &[
    (ContentType::Manga, "manga"),
    (ContentType::Manhwa, "manhwa"),
    (ContentType::Manhua, "manhua"),
    (ContentType::Comics, "comics"),
];
const DEMOGRAPHICS: &[(Demographic, &str)] = &[
    (Demographic::Shounen, "shounen"),
    (Demographic::Shoujo, "shoujo"),
    (Demographic::Seinen, "seinen"),
    (Demographic::Josei, "josei"),
];

static OBJECT_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[a-fA-F0-9]{24}$").unwrap());
static CHAPTER_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(vol\.?\s*\d+\s+)?ch(?:apter)?\.?\s*").unwrap());
static VOLUME_PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^vol\.?").unwrap());

pub struct MangaBall {
    base: ParserBase,
    paged: PagedState,
    languages: &'static [&'static str],
    date_format: DateFormat,
}

impl MangaBall {
    pub fn new(ctx: ParserContext, source: &'static SourceInfo, languages: &'static [&'static str]) -> Self {
        Self {
            base: ParserBase::new(ctx, source, &["mangaball.net", "mangaball.com"]),
            paged: PagedState::new(PAGE_SIZE),
            languages,
            date_format: DateFormat::new("yyyy-MM-dd'T'HH:mm:ss", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let adult = if self.base.config().get_bool(&SHOW_ADULT) {
            "all"
        } else {
            "no_18"
        };
        let mut url = format!(
            "/api/v1/title/search-advanced?page={page}&limit={PAGE_SIZE}&adult_mode={adult}&chapterLanguage={}",
            self.languages.join(",")
        );
        let mut add = |key: &str, value: &str| url += &format!("&{key}={}", url_encoded(value));
        let keys = |tags: &OrderedSet<MangaTag>| {
            let keys: Vec<&str> = tags.iter().map(|t| t.key.as_str()).collect();
            keys.join(",")
        };
        let query = filter.query().map(str::trim).filter(|q| !q.is_empty());
        if let Some(query) = query {
            add("keyword", query);
        }
        if !filter.tags.is_empty() {
            add("included_tags", &keys(&filter.tags));
            add("tag_mode", "AND");
        }
        if !filter.tags_exclude.is_empty() {
            add("excluded_tags", &keys(&filter.tags_exclude));
        }
        if let Some(name) = one_or_err(&filter.states)?.and_then(|v| name_of(STATES, v)) {
            add("status", name);
        }
        if let Some(name) = one_or_err(&filter.types)?.and_then(|v| name_of(TYPES, v)) {
            add("type", name);
        }
        if let Some(name) = one_or_err(&filter.demographics)?.and_then(|v| name_of(DEMOGRAPHICS, v)) {
            add("publicationDemographic", name);
        }
        // The site ranks by relevance only without an order. A search in the default order does that
        // too, else the exact title is buried under recently updated ones.
        if query.is_none() || !matches!(order, SortOrder::Relevance | SortOrder::Updated) {
            let (by, direction) = match order {
                SortOrder::Popularity => ("views", "desc"),
                SortOrder::Rating => ("rating", "desc"),
                SortOrder::Newest => ("created_at", "desc"),
                SortOrder::Alphabetical => ("name", "asc"),
                SortOrder::AlphabeticalDesc => ("name", "desc"),
                _ => ("lastupdate", "desc"),
            };
            add("sort_by", by);
            add("sort_order", direction);
        }
        Ok(url)
    }

    fn tags(&self, items: Option<&Vec<Value>>) -> OrderedSet<MangaTag> {
        items
            .into_iter()
            .flatten()
            .filter_map(|t| Some(self.base.tag(object_id(t)?, t.str_or_null("name")?)))
            .collect()
    }

    fn parse_manga(&self, jo: &Value) -> Option<Manga> {
        let id = object_id(jo)?;
        let slug = match jo.str_or_null("slug") {
            Some(slug) if slug.ends_with(&id) => slug,
            Some(slug) => format!("{slug}-{id}"),
            None => id.clone(),
        };
        let tags = self.tags(jo.arr("tags"));
        let adult =
            jo.bool_or("is18plus", false) || tags.iter().any(|t| ADULT_TAGS.contains(&t.title.as_str()));
        let link = format!("/title-detail/{id}?lang={}", self.base.source.locale);
        let title = jo.str_or_null("name").unwrap_or_else(|| slug.clone());
        Some(Manga {
            alt_titles: texts(jo, "alternateName").collect(),
            public_url: self.base.absolute_url(&link),
            content_rating: adult.then_some(ContentRating::Adult),
            tags,
            state: match jo.str_or_null("status").as_deref() {
                Some("on_hold") => Some(MangaState::Paused),
                Some(status) => STATES.iter().find(|(_, n)| *n == status).map(|(s, _)| *s),
                None => None,
            },
            authors: jo
                .arr("author")
                .into_iter()
                .flatten()
                .filter_map(trimmed_name)
                .collect(),
            description: non_empty(Some(texts(jo, "description").collect::<Vec<_>>().join("\n\n"))),
            ..self.base.manga(&slug, title, cover(jo))
        })
    }

    fn parse_chapters(&self, json: &Value) -> Vec<MangaChapter> {
        let mut all: Vec<(String, MangaChapter)> = Vec::new();
        for jo in json.arr("data").into_iter().flatten() {
            let Some((lang, id)) = jo.str_or_null("lang").zip(object_id(jo)) else {
                continue;
            };
            if !self.languages.contains(&lang.as_str()) {
                continue;
            }
            let number = jo.float_or("number", 0.0);
            let volume = jo.float_or("volume", 0.0) as i32;
            let title = chapter_title(number, volume, &jo.str_or_null("name").unwrap_or_default());
            let date = jo
                .str_or_null("created_at")
                .or_else(|| jo.str_or_null("updated_at"));
            let chapter = MangaChapter {
                volume,
                scanlator: trimmed_name(&jo["group"]),
                upload_date: self.date_format.parse_safe(date.as_deref()),
                branch: (self.languages.len() > 1).then(|| lang.clone()),
                ..self.base.chapter(&id, Some(title), number)
            };
            all.push((lang, chapter));
        }
        pick_uploads(all)
    }
}

/// Several groups often upload the same chapter: one is kept per number, preferably of the group with
/// most chapters, so that the list does not jump between translations.
fn pick_uploads(all: Vec<(String, MangaChapter)>) -> Vec<MangaChapter> {
    let group = |(lang, c): &(String, MangaChapter)| (lang.clone(), c.scanlator.clone());
    let mut counts: HashMap<_, usize> = HashMap::new();
    for upload in &all {
        *counts.entry(group(upload)).or_default() += 1;
    }
    let title_length = |c: &MangaChapter| c.title.as_deref().map_or(0, |t| t.chars().count());
    let better = |a: &(String, MangaChapter), b: &(String, MangaChapter)| {
        counts[&group(a)]
            .cmp(&counts[&group(b)])
            .then_with(|| (b.1.volume > 0).cmp(&(a.1.volume > 0)))
            .then_with(|| title_length(&b.1).cmp(&title_length(&a.1)))
            .then_with(|| a.1.upload_date.cmp(&b.1.upload_date))
            .then_with(|| b.1.id.cmp(&a.1.id))
            == Ordering::Greater
    };
    let mut best: HashMap<(String, u32), (String, MangaChapter)> = HashMap::new();
    for upload in all {
        let key = (upload.0.clone(), upload.1.number.to_bits());
        if best.get(&key).is_none_or(|kept| better(&upload, kept)) {
            best.insert(key, upload);
        }
    }
    let mut chapters: Vec<MangaChapter> = best.into_values().map(|(_, c)| c).collect();
    chapters.sort_by(|a, b| {
        a.number
            .total_cmp(&b.number)
            .then_with(|| (a.volume > 0).cmp(&(b.volume > 0)))
            .then_with(|| a.upload_date.cmp(&b.upload_date))
            .then_with(|| a.branch.cmp(&b.branch))
            .then_with(|| a.title.cmp(&b.title))
    });
    chapters
}

fn name_of<T: PartialEq>(names: &[(T, &'static str)], value: &T) -> Option<&'static str> {
    names.iter().find(|(v, _)| v == value).map(|(_, name)| *name)
}

fn object_id(jo: &Value) -> Option<String> {
    jo.str_or_null("id").or_else(|| jo.str_or_null("_id"))
}

fn trimmed_name(jo: &Value) -> Option<String> {
    non_empty(jo.str_or_null("name").map(|n| n.trim().to_owned()))
}

/// The non-empty strings of a list.
fn texts<'a>(jo: &'a Value, key: &str) -> impl Iterator<Item = String> + 'a {
    jo.arr(key)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// The site's own order: its copy of the cover first, then the pages it was taken from.
fn cover(jo: &Value) -> Option<String> {
    let image = &jo["image"];
    if let Some(path) = image["cover"].str_or_null("path") {
        let path = path.replace('\\', "/");
        return Some(if path.starts_with("http") {
            path
        } else {
            format!("{COVERS}/{}", path.trim().trim_start_matches('/'))
        });
    }
    ["file", "cdn_mangadex", "cdn_mangaupdate", "cdn_mangaupdates"]
        .iter()
        .find_map(|key| image.str_or_null(key))
        .or_else(|| jo.str_or_null("cover"))
}

fn chapter_title(number: f32, volume: i32, name: &str) -> String {
    let short = format!("Chapter {number}");
    let base = if volume > 0 {
        format!("Vol. {volume} {short}")
    } else {
        short.clone()
    };
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return base;
    }
    let normalized = match CHAPTER_PREFIX.captures(&name) {
        Some(found) => {
            let volume = found.get(1).map_or(String::new(), |v| {
                format!("{} ", VOLUME_PREFIX.replace(v.as_str().trim(), "Vol."))
            });
            format!("{volume}Chapter {}", &name[found[0].len()..])
                .trim()
                .to_owned()
        }
        None => name,
    };
    let lower = normalized.to_lowercase();
    if lower.starts_with(&short.to_lowercase())
        || lower.starts_with(&format!("vol. {volume} chapter {number}"))
    {
        normalized
    } else {
        format!("{base}: {normalized}")
    }
}

#[async_trait]
impl MangaParser for MangaBall {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Popularity,
            SortOrder::Rating,
            SortOrder::Newest,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
            SortOrder::Relevance,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_search_with_filters_supported: true,
            is_multiple_tags_supported: true,
            is_tags_exclusion_supported: true,
            ..FilterCapabilities::default()
        }
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![
            self.base.domain_key.clone(),
            self.base.user_agent_key.clone(),
            SHOW_ADULT,
        ]
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        let mut segments = link.path_segments()?;
        if segments.next()? != "title-detail" {
            return None;
        }
        non_empty(segments.next().map(str::to_owned))
    }

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let json = self.base.get_json(&self.list_url(page, order, filter)?).await?;
        let list: Vec<Manga> = json
            .arr("data")
            .into_iter()
            .flatten()
            .filter_map(|jo| self.parse_manga(jo))
            .collect();
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let known = substring_after_last(&manga.url, "-");
        let id = if OBJECT_ID.is_match(known) {
            known
        } else {
            &manga.url
        };
        let json = self
            .base
            .get_json(&format!("/api/v1/title/detail/{}", url_encoded(id)))
            .await?;
        let details = self
            .parse_manga(&json["data"])
            .ok_or_else(|| Error::parse("Title not found", &manga.url))?;
        let title_id = object_id(&json["data"]).unwrap_or_else(|| id.to_owned());
        let url = self
            .base
            .absolute_url("/api/v1/chapter/chapter-listing-by-title-id");
        let chapters: Value = self
            .base
            .web()
            .post_json(&url, &serde_json::json!({ "title_id": title_id }), None)
            .await?
            .json()?;
        Ok(Manga {
            id: manga.id,
            url: manga.url.clone(),
            chapters: Some(self.parse_chapters(&chapters)),
            ..details
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let url = format!("/api/v1/chapter-detail?chapter_id={}", url_encoded(&chapter.url));
        let json = self.base.get_json(&url).await?;
        Ok(json["data"]["chapter"]
            .arr("pages")
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|url| self.base.page(url))
            .collect())
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let json = self.base.get_json("/api/v1/tag/get-grouped").await?;
        let groups = json.obj("data").into_iter().flat_map(|groups| groups.values());
        Ok(FilterOptions {
            available_tags: groups.flat_map(|group| self.tags(group.as_array())).collect(),
            available_states: STATES.iter().map(|(s, _)| *s).collect(),
            available_content_types: TYPES.iter().map(|(t, _)| *t).collect(),
            available_demographics: DEMOGRAPHICS.iter().map(|(d, _)| *d).collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::ctx;
    use serde_json::json;

    fn parser(name: &str) -> MangaBall {
        let (info, languages) = SOURCES.iter().find(|(s, _)| s.name == name).unwrap();
        MangaBall::new(ctx(), info, languages)
    }

    #[test]
    fn titles() {
        let m = parser("MANGABALL_EN")
            .parse_manga(
                &json!({ "id": "685155dc702284f8341785f6", "slug": "a", "name": "A", "alternateName": ["B", " "],
                "image": { "cdn_mangadex": "https://m.test/x.jpg", "cover": { "path": "685\\c.webp" } },
                "status": "hiatus", "tags": [{ "id": "t", "name": "Smut" }], "author": [{ "name": "N " }] }),
            )
            .unwrap();
        assert_eq!(m.url, "a-685155dc702284f8341785f6");
        assert_eq!(m.cover_url.unwrap(), format!("{COVERS}/685/c.webp"));
        assert_eq!((m.alt_titles.len(), m.state), (1, Some(MangaState::Paused)));
        assert_eq!(m.content_rating, Some(ContentRating::Adult));
        assert_eq!(m.authors[0], "N");
    }

    #[test]
    fn chapter_titles() {
        assert_eq!(chapter_title(1.0, 0, ""), "Chapter 1");
        assert_eq!(chapter_title(1.5, 2, ""), "Vol. 2 Chapter 1.5");
        assert_eq!(chapter_title(3.0, 0, "Ch. 3  The  end"), "Chapter 3 The end");
        assert_eq!(chapter_title(3.0, 1, "vol 1 chapter 3"), "Vol. 1 Chapter 3");
        assert_eq!(chapter_title(3.0, 0, "The end"), "Chapter 3: The end");
    }

    #[test]
    fn one_upload_per_number_from_the_biggest_group() {
        let up = |id: &str, n: f32, group: &str, lang: &str| {
            json!({ "id": id, "number": n, "volume": 0, "lang": lang, "group": { "name": group },
                "created_at": "2025-06-17T11:47:40.509000" })
        };
        let all = json!({ "data": [up("s2", 2.0, "S", "en"), up("b2", 2.0, "B", "en"), up("b1", 1.0, "B", "en"),
            up("f", 3.0, "B", "fr")] });
        let c = parser("MANGABALL_EN").parse_chapters(&all);
        let urls: Vec<_> = c.iter().map(|c| c.url.as_str()).collect();
        assert_eq!(urls, ["b1", "b2"]);
        assert_eq!(
            (c[0].upload_date, c[0].branch.as_deref()),
            (1_750_160_860_000, None)
        );
        let both = json!({ "data": [up("a", 1.0, "S", "es"), up("b", 1.0, "S", "es-la")] });
        assert_eq!(parser("MANGABALL_ES").parse_chapters(&both).len(), 2);
    }

    #[test]
    fn a_search_is_ranked_by_the_site() {
        let p = parser("MANGABALL_EN");
        let url = p
            .list_url(1, SortOrder::Updated, &MangaListFilter::search("x"))
            .unwrap();
        assert!(
            url.contains("adult_mode=no_18&chapterLanguage=en&keyword=x"),
            "{url}"
        );
        assert!(!url.contains("sort_by"), "{url}");
        let all = p
            .list_url(1, SortOrder::Updated, &MangaListFilter::default())
            .unwrap();
        assert!(all.contains("sort_by=lastupdate"), "{all}");
    }
}
