//! Hitomi.la (binary indexes on a CDN). Port of `site/all/HitomiLaParser.kt`.

use std::sync::Mutex as SyncMutex;
use std::time::{Duration, Instant};

use futures::future::{join_all, try_join_all};
use futures::lock::Mutex;
use sha2::{Digest, Sha256};

use crate::sites::prelude::*;
use crate::util::locale::english_language_name;
use crate::util::url::url_decoded;

pub static SOURCE: SourceInfo =
    SourceInfo::new("HITOMILA", "Hitomi.La", "").content_type(ContentType::Hentai);

const DOMAINS: &[&str] = &["hitomi.la"];
const CDN: &str = "gold-usergeneratedcontent.net";
const LTN: &str = "https://ltn.gold-usergeneratedcontent.net";
const PAGE_SIZE: usize = 25;
/// Size of one node of the search index (a B-tree).
const NODE_SIZE: u64 = 464;
const LANGUAGES: &[&str] = &[
    "id", "jv", "ca", "ceb", "cs", "da", "de", "et", "en", "es", "eo", "fr", "it", "hi", "hu", "pl", "pt",
    "vi", "tr", "ru", "uk", "ar", "ko", "zh", "ja",
];

type Ids = OrderedSet<i32>;

/// The image server table from the site's `gg.js`.
#[derive(Debug, Clone, Default, PartialEq)]
struct Servers {
    default_offset: u8,
    case_offset: u8,
    cases: std::collections::HashSet<i32>,
    path: String,
}

impl Servers {
    fn parse(script: &str) -> Option<Self> {
        let group = |re: &str| find_group(&Regex::new(re).expect("regex"), script);
        let cases = Regex::new(r"case (\d+):").expect("regex");
        Some(Self {
            default_offset: group(r"var o = (\d)")?.parse().ok()?,
            case_offset: group(r"o = (\d); break;")?.parse().ok()?,
            cases: cases
                .captures_iter(script)
                .filter_map(|c| c[1].parse().ok())
                .collect(),
            path: group("b: '(.+)'")?,
        })
    }

    fn offset(&self, hash: &str) -> u8 {
        if self.cases.contains(&image_id(hash)) {
            self.case_offset
        } else {
            self.default_offset
        }
    }

    fn letter(&self, hash: &str) -> char {
        char::from(b'a' + self.offset(hash))
    }

    fn image_url(&self, hash: &str) -> String {
        format!(
            "https://a{}.{CDN}/{}{}/{hash}.avif",
            self.offset(hash) + 1,
            self.path,
            image_id(hash)
        )
    }

    fn thumb_url(&self, hash: &str, kind: &str) -> String {
        let (last, middle) = hash_tail(hash);
        format!(
            "https://{}tn.{CDN}/{kind}/{last}/{middle}/{hash}.webp",
            self.letter(hash)
        )
    }

    /// Port of `rewriteTnPaths` for the one cover that is used.
    fn fix_cover(&self, url: &str) -> String {
        static THUMB: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"//[a-z0-9.-]+/(.+/([0-9a-f]{64})\.\w+)$").expect("regex"));
        match THUMB.captures(url) {
            Some(c) => format!("https://{}tn.{CDN}/{}", self.letter(&c[2]), &c[1]),
            None => format!("https:{url}"),
        }
    }
}

/// The last hex digit of an image hash and the two digits before it.
fn hash_tail(hash: &str) -> (&str, &str) {
    let n = hash.len();
    match (
        hash.get(n.wrapping_sub(1)..),
        hash.get(n.wrapping_sub(3)..n.saturating_sub(1)),
    ) {
        (Some(last), Some(middle)) => (last, middle),
        _ => ("", ""),
    }
}

fn image_id(hash: &str) -> i32 {
    let (last, middle) = hash_tail(hash);
    i32::from_str_radix(&format!("{last}{middle}"), 16).unwrap_or(-1)
}

struct Node {
    keys: Vec<Vec<u8>>,
    /// Offset and length of each key's ids in the data file.
    data: Vec<(u64, u32)>,
    children: Vec<u64>,
}

impl Node {
    fn parse(mut bytes: &[u8]) -> Option<Self> {
        fn take<'a>(bytes: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
            let (head, tail) = bytes.split_at_checked(n)?;
            *bytes = tail;
            Some(head)
        }
        let int = |b: &mut &[u8]| Some(u32::from_be_bytes(take(b, 4)?.try_into().ok()?));
        let long = |b: &mut &[u8]| Some(u64::from_be_bytes(take(b, 8)?.try_into().ok()?));
        let b = &mut bytes;
        let keys = (0..int(b)?)
            .map(|_| {
                let size = int(b)? as usize;
                (1..=32).contains(&size).then_some(())?;
                Some(take(b, size)?.to_vec())
            })
            .collect::<Option<Vec<_>>>()?;
        let data = (0..int(b)?)
            .map(|_| Some((long(b)?, int(b)?)))
            .collect::<Option<Vec<_>>>()?;
        let children = (0..17).map(|_| long(b)).collect::<Option<Vec<_>>>()?;
        Some(Self { keys, data, children })
    }
}

fn parse_ids(bytes: &[u8]) -> Ids {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| i32::from_be_bytes(*c))
        .collect()
}

pub struct HitomiLa {
    base: ParserBase,
    date_format: DateFormat,
    servers: Mutex<Option<(Instant, Servers)>>,
    index_version: Mutex<Option<String>>,
    /// Ids found by the last search, for its next pages.
    search_ids: SyncMutex<Vec<i32>>,
}

impl HitomiLa {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            date_format: DateFormat::new("yyyy-MM-dd HH:mm:ss", "en"),
            servers: Mutex::new(None),
            index_version: Mutex::new(None),
            search_ids: SyncMutex::new(Vec::new()),
        }
    }

    async fn text(&self, url: &str) -> Result<String> {
        Ok(self.base.web().get(url).await?.text())
    }

    async fn servers(&self) -> Result<Servers> {
        let mut cache = self.servers.lock().await;
        if let Some((time, servers)) = &*cache
            && time.elapsed() < Duration::from_secs(60)
        {
            return Ok(servers.clone());
        }
        let url = format!("{LTN}/gg.js");
        let servers = Servers::parse(&self.text(&url).await?)
            .ok_or_else(|| Error::parse("Image server table not found", url))?;
        *cache = Some((Instant::now(), servers.clone()));
        Ok(servers)
    }

    async fn bytes(&self, url: &str, range: Option<(u64, u64)>) -> Result<Vec<u8>> {
        let headers = range.map(|(start, length)| {
            rustatsu_net::headers([("Range", format!("bytes={start}-{}", start + length - 1).as_str())])
        });
        Ok(self
            .base
            .web()
            .get_with_headers(url, headers.as_ref())
            .await?
            .body)
    }

    /// Gallery ids of one `.nozomi` index file.
    async fn nozomi(&self, path: &str, language: &str, range: Option<(u64, u64)>) -> Result<Ids> {
        let url = format!("{LTN}/{path}-{language}.nozomi");
        Ok(parse_ids(&self.bytes(&url, range).await?))
    }

    async fn index_url(&self, extension: &str) -> Result<String> {
        let mut version = self.index_version.lock().await;
        if version.is_none() {
            *version = Some(self.text(&format!("{LTN}/galleriesindex/version")).await?);
        }
        let version = version.as_deref().unwrap_or_default().trim();
        Ok(format!("{LTN}/galleriesindex/galleries.{version}.{extension}"))
    }

    /// Ids for one search term: `namespace:tag`, or a word looked up in the B-tree.
    async fn ids_for_term(&self, term: &str, language: &str) -> Result<Ids> {
        if let Some((namespace, tag)) = term.split_once(':') {
            return match namespace {
                "female" | "male" => self.nozomi(&format!("tag/{term}"), language, None).await,
                "language" => self.nozomi("index", tag, None).await,
                _ => self.nozomi(&format!("{namespace}/{tag}"), language, None).await,
            };
        }
        let key = &Sha256::digest(term.as_bytes())[..4];
        let url = self.index_url("index").await?;
        let mut address = 0;
        loop {
            let node = Node::parse(&self.bytes(&url, Some((address, NODE_SIZE))).await?)
                .ok_or_else(|| Error::parse("Bad search index node", &url))?;
            let position = node
                .keys
                .iter()
                .position(|k| key <= k.as_slice())
                .unwrap_or(node.keys.len());
            if node.keys.get(position).is_some_and(|k| k == key) {
                let Some(&(start, length)) = node.data.get(position) else {
                    return Ok(Ids::new());
                };
                let data_url = self.index_url("data").await?;
                let bytes = self.bytes(&data_url, Some((start, u64::from(length)))).await?;
                // The first number is the count.
                return Ok(parse_ids(bytes.get(4..).unwrap_or_default()));
            }
            match node.children.get(position) {
                Some(&child) if child != 0 => address = child,
                _ => return Ok(Ids::new()),
            }
        }
    }

    /// Deviation: a term that matches nothing gives an empty result. Upstream ignores
    /// such terms, and starts over when two terms have no gallery in common.
    async fn search(&self, query: &str, order: SortOrder, language: &str) -> Result<Vec<i32>> {
        let terms: Vec<String> = query
            .trim()
            .trim_start_matches('?')
            .to_lowercase()
            .split_whitespace()
            .map(|t| t.replace('_', " "))
            .collect();
        let found = try_join_all(terms.iter().map(|term| async move {
            let (name, wanted) = match term.strip_prefix('-') {
                Some(name) => (name, false),
                None => (term.as_str(), true),
            };
            Ok::<_, Error>((wanted, self.ids_for_term(name, language).await?))
        }))
        .await?;
        let mut result = match popular_path(order) {
            Some(path) => Some(self.nozomi(path, language, None).await?),
            None if found.iter().all(|(wanted, _)| !wanted) => {
                Some(self.nozomi("index", language, None).await?)
            }
            None => None,
        };
        for (_, ids) in found.iter().filter(|(wanted, _)| *wanted) {
            match &mut result {
                Some(result) => result.retain(|id| ids.contains(id)),
                None => result = Some(ids.clone()),
            }
        }
        let mut result = result.unwrap_or_default();
        for (_, ids) in found.iter().filter(|(wanted, _)| !wanted) {
            result.retain(|id| !ids.contains(id));
        }
        Ok(result.into_iter().collect())
    }

    async fn load_manga(&self, ids: Vec<i32>) -> Result<Vec<Manga>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let servers = &self.servers().await?;
        let loaded = join_all(ids.into_iter().map(|id| async move {
            let doc = self
                .base
                .get_doc(&format!("{LTN}/galleryblock/{id}.html"))
                .await?;
            self.parse_block(id, &doc, servers)
        }))
        .await;
        // Single galleries may be gone; only a complete failure is an error.
        let (ok, mut failed): (Vec<_>, Vec<_>) = loaded.into_iter().partition(Result::is_ok);
        if ok.is_empty()
            && let Some(Err(e)) = failed.pop()
        {
            return Err(e);
        }
        Ok(ok.into_iter().flatten().collect())
    }

    fn parse_block(&self, id: i32, doc: &Document, servers: &Servers) -> Result<Manga> {
        let cover = doc.select_first_or_err("picture > img")?.attr("data-src");
        let link = doc.select_first_or_err("h1 > a")?;
        Ok(Manga {
            public_url: self.base.absolute_url(&link.attr_as_relative_url("href")?),
            ..self.base.manga(
                &id.to_string(),
                doc.select_first_or_err("h1")?.text(),
                Some(servers.fix_cover(cover)),
            )
        })
    }

    async fn gallery(&self, id: &str) -> Result<Value> {
        let url = format!("{LTN}/galleries/{id}.js");
        let script = self.text(&url).await?;
        serde_json::from_str(substring_after(&script, "var galleryinfo = "))
            .map_err(|e| Error::parse(e.to_string(), url))
    }

    fn parse_details(&self, manga: &Manga, json: &Value, servers: &Servers) -> Manga {
        let names = |list: &str, key: &str| -> Vec<String> {
            json.arr(list)
                .into_iter()
                .flatten()
                .filter_map(|x| x.str_or_null(key))
                .map(|name| camel_case(&name))
                .collect()
        };
        let mut tags = OrderedSet::new();
        for (list, key) in [
            ("characters", "character"),
            ("tags", "tag"),
            ("artists", "artist"),
            ("parodys", "parody"),
            ("groups", "group"),
        ] {
            for jo in json.arr(list).into_iter().flatten() {
                let Some((name, tag)) = jo
                    .str_or_null(key)
                    .zip(jo.str_or_null("url").and_then(|u| tag_key(&u)))
                else {
                    continue;
                };
                let mark = if jo.int_or("female", 0) == 1 {
                    " ♀"
                } else if jo.int_or("male", 0) == 1 {
                    " ♂"
                } else {
                    ""
                };
                tags.insert(self.base.tag(tag, camel_case(&name) + mark));
            }
        }
        let title = json.str_or_null("title");
        let date = json.str_or_null("date").unwrap_or_default();
        Manga {
            large_cover_url: json["files"][0]
                .str_or_null("hash")
                .map(|hash| servers.thumb_url(&hash, "webpbigtn")),
            authors: non_empty(Some(names("artists", "artist").join(", ")))
                .into_iter()
                .collect(),
            public_url: json
                .str_or_null("galleryurl")
                .map_or_else(|| manga.public_url.clone(), |u| self.base.absolute_url(&u)),
            tags,
            chapters: Some(vec![MangaChapter {
                scanlator: json.str_or_null("type").map(|t| to_title_case(&t)),
                branch: json.str_or_null("language_localname"),
                upload_date: self
                    .date_format
                    .parse_safe(Some(substring_before_last(&date, "-"))),
                ..self.base.chapter(&manga.url, title.clone(), 1.0)
            }]),
            title: title.unwrap_or_else(|| manga.title.clone()),
            ..manga.clone()
        }
    }

    fn parse_pages(&self, json: &Value, servers: &Servers) -> Vec<MangaPage> {
        json.arr("files")
            .into_iter()
            .flatten()
            .filter_map(|file| file.str_or_null("hash"))
            .map(|hash| MangaPage {
                id: self.base.uid(&hash),
                preview: Some(servers.thumb_url(&hash, "webpsmallsmalltn")),
                ..self.base.page(servers.image_url(&hash))
            })
            .collect()
    }

    fn parse_tags(&self, doc: &Document) -> Vec<MangaTag> {
        static COUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\((\d+)\)").expect("regex"));
        doc.select(".posts > li")
            .iter()
            .filter(|li| {
                find_group(&COUNT, &li.own_text()).is_some_and(|n| n.parse::<u32>().is_ok_and(|n| n > 100))
            })
            .filter_map(|li| {
                let a = li.select_first("a")?;
                let title = camel_case(&a.own_text())
                    .replace('♂', "(male)")
                    .replace('♀', "(female)");
                Some(
                    self.base
                        .tag(tag_key(&a.attr_as_relative_url("href").ok()?)?, title),
                )
            })
            .collect()
    }
}

fn popular_path(order: SortOrder) -> Option<&'static str> {
    Some(match order {
        SortOrder::PopularityToday => "popular/today",
        SortOrder::PopularityWeek => "popular/week",
        SortOrder::PopularityMonth => "popular/month",
        SortOrder::PopularityYear => "popular/year",
        _ => return None,
    })
}

/// Port of `String.toCamelCase()`: every word capitalized, the rest in lower case.
fn camel_case(s: &str) -> String {
    let mut start = true;
    s.chars()
        .flat_map(|c| {
            let mapped: Vec<char> = if start {
                c.to_uppercase().collect()
            } else {
                c.to_lowercase().collect()
            };
            start = c.is_whitespace();
            mapped
        })
        .collect()
}

/// `/tag/female%3Abig%20x-all.html` → `female:big_x`, `/artist/ann-all.html` → `artist:ann`.
fn tag_key(url: &str) -> Option<String> {
    let mut parts = url.split('/').skip(1);
    let (namespace, name) = (parts.next()?, parts.next()?);
    let name = url_decoded(substring_before_last(name, "-")).replace(' ', "_");
    Some(if name.starts_with("female:") || name.starts_with("male:") {
        name
    } else {
        format!("{namespace}:{name}")
    })
}

#[async_trait]
impl MangaParser for HitomiLa {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Newest,
            SortOrder::PopularityToday,
            SortOrder::PopularityWeek,
            SortOrder::PopularityMonth,
            SortOrder::PopularityYear,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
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
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let language = filter
            .locale
            .as_ref()
            .and_then(|l| english_language_name(l.language()))
            .unwrap_or("all");
        let search = match filter.query() {
            Some(q) => Some((q.to_owned(), "all")),
            None if filter.tags.is_empty() => None,
            None => {
                let keys: Vec<&str> = filter.tags.iter().map(|t| t.key.as_str()).collect();
                Some((keys.join(" "), language))
            }
        };
        let ids: Vec<i32> = if let Some((query, language)) = search {
            if offset == 0 {
                let found = self.search(&query, order, language).await?;
                *self.search_ids.lock().unwrap_or_else(|e| e.into_inner()) = found;
            }
            let ids = self.search_ids.lock().unwrap_or_else(|e| e.into_inner());
            ids.iter().skip(offset).take(PAGE_SIZE).copied().collect()
        } else {
            let range = (offset as u64 * 4, PAGE_SIZE as u64 * 4);
            self.nozomi(popular_path(order).unwrap_or("index"), language, Some(range))
                .await?
                .into_iter()
                .collect()
        };
        self.load_manga(ids).await
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        let last = link.path_segments()?.next_back()?.strip_suffix(".html")?;
        let id = last.rsplit('-').next()?;
        id.parse::<u64>().ok().map(|id| id.to_string())
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let json = self.gallery(&manga.url).await?;
        Ok(self.parse_details(manga, &json, &self.servers().await?))
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let json = self.gallery(&chapter.url).await?;
        Ok(self.parse_pages(&json, &self.servers().await?))
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let pages = try_join_all(('a'..='z').map(|letter| async move {
            let doc = self.base.get_doc(&format!("/alltags-{letter}.html")).await?;
            Ok::<_, Error>(self.parse_tags(&doc))
        }))
        .await?;
        Ok(FilterOptions {
            available_tags: pages.into_iter().flatten().collect(),
            available_locales: LANGUAGES.iter().map(|l| Locale::new(*l)).collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};
    use serde_json::json;

    const HASH: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccdde12f";

    fn servers() -> Servers {
        Servers::parse("var o = 0; switch (g) { case 3858: case 7: o = 1; break; } b: '1700000000/'").unwrap()
    }

    #[test]
    fn image_urls() {
        assert_eq!(image_id(HASH), 0xf12);
        let s = servers();
        assert_eq!(
            s.image_url(HASH),
            format!("https://a2.{CDN}/1700000000/3858/{HASH}.avif")
        );
        assert_eq!(
            s.fix_cover(&format!("//tn.hitomi.la/webpbigtn/f/12/{HASH}.webp")),
            format!("https://btn.{CDN}/webpbigtn/f/12/{HASH}.webp")
        );
        assert_eq!(
            s.thumb_url(HASH, "x"),
            format!("https://btn.{CDN}/x/f/12/{HASH}.webp")
        );
    }

    #[test]
    fn binary_index() {
        assert_eq!(
            parse_ids(&[0, 0, 0, 1, 0, 0, 1, 0])
                .into_iter()
                .collect::<Vec<_>>(),
            [1, 256]
        );
        let mut bytes = vec![0, 0, 0, 1, 0, 0, 0, 4, 9, 9, 9, 9, 0, 0, 0, 1];
        bytes.extend(5u64.to_be_bytes());
        bytes.extend(8u32.to_be_bytes());
        bytes.extend([0; 17 * 8]);
        let node = Node::parse(&bytes).unwrap();
        assert_eq!(
            (node.keys[0].as_slice(), node.data[0]),
            ([9u8; 4].as_slice(), (5, 8))
        );
        assert!(Node::parse(&bytes[..40]).is_none());
    }

    #[test]
    fn details_tags_and_pages() {
        let p = HitomiLa::new(ctx());
        let block = doc(&format!(
            r#"<h1><a href="/doujinshi/a-1.html">A</a></h1><picture><img data-src="//tn.hitomi.la/webpbigtn/f/12/{HASH}.webp"></picture>"#
        ));
        let m = p.parse_block(1, &block, &servers()).unwrap();
        assert_eq!(
            (m.url.as_str(), m.public_url.as_str()),
            ("1", "https://hitomi.la/doujinshi/a-1.html")
        );
        let json = json!({ "title": "A b", "type": "doujinshi", "date": "2024-01-05 00:00:00-06", "files": [{ "hash": HASH }],
            "artists": [{ "artist": "ann lee", "url": "/artist/ann%20lee-all.html" }],
            "tags": [{ "tag": "big x", "female": "1", "url": "/tag/female%3Abig%20x-all.html" }] });
        let d = p.parse_details(&m, &json, &servers());
        assert_eq!(d.authors[0], "Ann Lee");
        assert_eq!(
            (d.tags[0].key.as_str(), d.tags[0].title.as_str()),
            ("female:big_x", "Big X ♀")
        );
        assert_eq!(d.tags[1].key, "artist:ann_lee");
        assert_eq!(d.chapters.unwrap()[0].upload_date, 1_704_412_800_000);
        assert_eq!(p.parse_pages(&json, &servers())[0].id, p.base.uid(HASH));
        let tags = p.parse_tags(&doc(
            r#"<ul class="posts"><li><a href="/tag/x-all.html">x</a> (101)</li><li><a href="/tag/y-all.html">y</a> (5)</li></ul>"#,
        ));
        assert_eq!((tags.len(), tags[0].key.as_str()), (1, "tag:x"));
    }
}
