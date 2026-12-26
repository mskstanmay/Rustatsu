//! ComicK. Port of `site/all/ComickFunParser.kt` as maintained in kotatsu-parsers-redo: the
//! original stopped working when comick.io closed. Titles keep the ids they have in Kotatsu
//! (both are made of the slug), chapters do not.

use std::collections::HashSet;
use std::sync::Mutex;

use futures::{StreamExt, TryStreamExt};
use tokio::sync::OnceCell;

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("COMICK_FUN", "ComicK", "");

/// Upstream puts comick.live first, whose search asks for a browser check. Both show the same site.
const DOMAINS: &[&str] = &["comick.art", "comick.live"];
/// The chapter list comes in parts of 60, one entry per upload. Upstream stops after 10 parts,
/// which cuts off long titles.
const MAX_CHAPTER_PAGES: i64 = 60;
const PARALLEL: usize = 4;

const STATES: &[(MangaState, i32)] = &[
    (MangaState::Ongoing, 1),
    (MangaState::Finished, 2),
    (MangaState::Abandoned, 3),
    (MangaState::Paused, 4),
];
const TYPES: &[(ContentType, &str)] = &[
    (ContentType::Manga, "jp"),
    (ContentType::Manhwa, "kr"),
    (ContentType::Manhua, "cn"),
    (ContentType::Other, "others"),
];
/// The site takes numbers now, upstream still sends names.
const DEMOGRAPHICS: &[(Demographic, &str)] = &[
    (Demographic::Shounen, "1"),
    (Demographic::Shoujo, "4"),
    (Demographic::Seinen, "3"),
    (Demographic::Josei, "2"),
    (Demographic::None, "0"),
];

pub struct ComicK {
    base: ParserBase,
    paged: PagedState,
    /// Where the next page of a search starts.
    next_cursor: Mutex<Option<String>>,
    /// Genres with the numbers the lists use for them.
    genres: OnceCell<Vec<(i64, MangaTag)>>,
    date_format: DateFormat,
}

/// One upload of a chapter.
struct Upload<'a> {
    number: f32,
    hid: String,
    chap: String,
    group: String,
    created: String,
    json: &'a Value,
}

impl ComicK {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(20),
            next_cursor: Mutex::new(None),
            genres: OnceCell::new(),
            date_format: DateFormat::new("yyyy-MM-dd'T'HH:mm:ss", "en"),
        }
    }

    async fn genres(&self) -> Result<&[(i64, MangaTag)]> {
        self.genres
            .get_or_try_init(|| async {
                let json = self.base.get_json("/api/metadata").await?;
                Ok(self.parse_genres(&json))
            })
            .await
            .map(Vec::as_slice)
    }

    fn parse_genres(&self, json: &Value) -> Vec<(i64, MangaTag)> {
        json.arr("genres")
            .into_iter()
            .flatten()
            .filter_map(|jo| {
                let title = to_title_case(&jo.str_or_null("name")?);
                Some((jo.long_or("id", 0), self.base.tag(jo.str_or_null("slug")?, title)))
            })
            .collect()
    }

    /// `None` after the last page.
    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<Option<String>> {
        if filter.is_empty() && order == SortOrder::Popularity {
            let days = match page {
                1 | 4 => 7,
                2 | 5 => 30,
                3 | 6 => 90,
                _ => return Ok(None),
            };
            let kind = if page <= 3 { "follow" } else { "most_follow_new" };
            return Ok(Some(format!("/api/comics/top?days={days}&type={kind}")));
        }
        if filter.is_empty() && order == SortOrder::Updated {
            return Ok(Some(format!("/api/chapters/latest?order=new&page={page}")));
        }
        if filter.query().is_some_and(|q| q.trim().chars().count() < 3) {
            return Err(Error::Unsupported(
                "ComicK searches need at least 3 characters".into(),
            ));
        }
        // Names that can occur more than once need `[]`, which upstream leaves out: the site then
        // reads only the last one.
        let mut url = String::from("/api/search?type=comic&showAll=false&exclude_mylist=false");
        let mut add = |key: &str, value: &str| url += &format!("&{key}={}", url_encoded(value));
        if let Some(query) = filter.query() {
            add("q", query.trim());
        }
        // Unlike upstream, a search in the default order leaves the order to the site, which then
        // puts the best match first.
        if filter.query().is_none() || order != SortOrder::Updated {
            let by = match order {
                SortOrder::Newest => "created_at",
                SortOrder::Popularity => "user_follow_count",
                SortOrder::Rating => "rating",
                _ => "uploaded",
            };
            add("order_by", by);
            add("order_direction", "desc");
        }
        for tag in &filter.tags {
            add("genres[]", &tag.key);
        }
        for tag in &filter.tags_exclude {
            add("excludes[]", &tag.key);
        }
        for (value, name) in DEMOGRAPHICS {
            if filter.demographics.contains(value) {
                add("demographic[]", name);
            }
        }
        for (value, name) in TYPES {
            if filter.types.contains(value) {
                add("country[]", name);
            }
        }
        if let Some(state) = one_or_err(&filter.states)?
            && let Some((_, number)) = STATES.iter().find(|(s, _)| s == state)
        {
            add("status", &number.to_string());
        }
        if filter.year_from != 0 {
            add("from", &filter.year_from.to_string());
        }
        if filter.year_to != 0 {
            add("to", &filter.year_to.to_string());
        }
        if page > 1 {
            let cursor = self.next_cursor.lock().unwrap_or_else(|e| e.into_inner());
            match cursor.as_deref() {
                Some(cursor) => add("cursor", cursor),
                None => return Ok(None),
            }
        }
        Ok(Some(url))
    }

    /// The latest chapters name a title once per chapter, so a title is kept only once.
    fn parse_list(&self, json: &Value, genres: &[(i64, MangaTag)]) -> Vec<Manga> {
        let mut seen = HashSet::new();
        json.arr("data")
            .into_iter()
            .flatten()
            .filter_map(|jo| {
                let slug = jo.str_or_null("slug")?;
                let title = jo.str_or_null("title")?;
                seen.insert(slug.clone()).then(|| Manga {
                    public_url: self.base.absolute_url(&format!("/comic/{slug}")),
                    content_rating: Some(content_rating(jo)),
                    tags: jo
                        .arr("genres")
                        .into_iter()
                        .flatten()
                        .filter_map(|g| find_genre(genres, g))
                        .cloned()
                        .collect(),
                    state: if jo.bool_or("is_ended", false) {
                        Some(MangaState::Finished)
                    } else {
                        state(jo).or(Some(MangaState::Ongoing))
                    },
                    ..self.base.manga(&slug, title, jo.str_or_null("default_thumbnail"))
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let jo: Value = serde_json::from_str(&doc.select_first_or_err("#comic-data")?.data())?;
        let names = |key| {
            jo.arr(key)
                .into_iter()
                .flatten()
                .filter_map(|a| a.str_or_null("name"))
        };
        let kind = match jo.str_or_null("country").as_deref() {
            Some("jp") => Some(("manga", "Manga")),
            Some("cn") => Some(("manhua", "Manhua")),
            Some("ko" | "kr") => Some(("manhwa", "Manhwa")),
            _ => None,
        };
        // The site renamed `genres` and `titles`; the old names are kept as a fallback.
        let genres = jo.arr("md_comic_md_genres").or_else(|| jo.arr("genres"));
        let tags = genres.into_iter().flatten().filter_map(|g| {
            let g = g.field("md_genres").or_else(|| g.field("genres"))?;
            Some(self.base.tag(g.str_or_null("slug")?, g.str_or_null("name")?))
        });
        Ok(Manga {
            title: jo.str_or_null("title").unwrap_or_else(|| manga.title.clone()),
            alt_titles: jo
                .arr("md_titles")
                .or_else(|| jo.arr("titles"))
                .into_iter()
                .flatten()
                .filter_map(|t| t.str_or_null("title"))
                .collect(),
            content_rating: Some(content_rating(&jo)),
            cover_url: jo
                .str_or_null("default_thumbnail")
                .or_else(|| manga.cover_url.clone()),
            description: jo.str_or_null("desc"),
            state: state(&jo).or(manga.state),
            tags: kind
                .map(|(key, title)| self.base.tag(key, title))
                .into_iter()
                .chain(tags)
                .collect(),
            authors: names("authors").chain(names("artists")).collect(),
            public_url: self.base.absolute_url(&format!("/comic/{}", manga.url)),
            ..manga.clone()
        })
    }

    async fn load_chapters(&self, slug: &str) -> Result<Vec<MangaChapter>> {
        let url = format!("/api/comics/{}/chapter-list", url_encoded(slug));
        let first = self.base.get_json(&url).await?;
        let last = first["pagination"].long_or("last_page", 1).min(MAX_CHAPTER_PAGES);
        let urls: Vec<String> = (2..=last).map(|page| format!("{url}?page={page}")).collect();
        let rest: Vec<Value> = futures::stream::iter(urls)
            .map(|url| async move { self.base.get_json(&url).await })
            .buffered(PARALLEL)
            .try_collect()
            .await?;
        let uploads: Vec<&Value> = std::iter::once(&first)
            .chain(&rest)
            .flat_map(|json| json.arr("data").into_iter().flatten())
            .collect();
        Ok(self.pick_chapters(slug, &uploads))
    }

    /// Several teams upload the same chapter. One is kept per number: that of the team with the most
    /// uploads if it has it, else the one readers liked best.
    fn pick_chapters(&self, slug: &str, all: &[&Value]) -> Vec<MangaChapter> {
        let mut teams: Vec<(String, usize)> = Vec::new();
        let mut uploads = Vec::new();
        for json in all {
            let lang = json.str_or_null("lang").unwrap_or_else(|| "en".into());
            let Some(hid) = json.str_or_null("hid").filter(|_| lang == "en") else {
                continue;
            };
            let group = group_name(json);
            match teams.iter_mut().find(|(name, _)| *name == group) {
                Some((_, count)) => *count += 1,
                None if !group.is_empty() => teams.push((group.clone(), 1)),
                None => {}
            }
            let chap = json.str_or_null("chap").unwrap_or_else(|| "0".into());
            uploads.push(Upload {
                number: chap.parse().unwrap_or(0.0),
                hid,
                chap,
                group,
                created: json.str_or_null("created_at").unwrap_or_default(),
                json,
            });
        }
        // The first one wins a tie, like Kotlin's `maxByOrNull`.
        let best_team = teams
            .iter()
            .rev()
            .max_by_key(|(_, count)| *count)
            .map(|(name, _)| name.as_str());
        let score = |u: &Upload| {
            let team = if Some(u.group.as_str()) == best_team {
                1000
            } else {
                0
            };
            team + u.json.int_or("up_count", 0) * 10
        };
        // Upstream gives points for uploads of the last ten days; here the newer one wins a tie.
        uploads.sort_by(|a, b| {
            a.number
                .total_cmp(&b.number)
                .then_with(|| score(b).cmp(&score(a)))
                .then_with(|| b.created.cmp(&a.created))
        });
        uploads.dedup_by(|next, kept| next.number == kept.number);
        uploads.into_iter().map(|u| self.chapter(slug, u)).collect()
    }

    fn chapter(&self, slug: &str, u: Upload) -> MangaChapter {
        let vol = u.json.str_or_null("vol");
        let mut title = format!("Ch. {}", u.chap);
        if let Some(vol) = &vol {
            title = format!("Vol. {vol} {title}");
        }
        if let Some(name) = u.json.str_or_null("title") {
            title += &format!(": {name}");
        }
        let url = format!("/comic/{slug}/{}-chapter-{}-en", u.hid, u.chap);
        MangaChapter {
            id: self.base.uid(&u.hid),
            volume: vol.and_then(|v| v.parse().ok()).unwrap_or(0),
            scanlator: non_empty(Some(u.group)),
            upload_date: self
                .date_format
                .parse_safe(Some(substring_before(&u.created, "."))),
            ..self.base.chapter(&url, Some(title), u.number)
        }
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        let json: Value = serde_json::from_str(&doc.select_first_or_err("#sv-data")?.data())?;
        Ok(json["chapter"]
            .arr("images")
            .into_iter()
            .flatten()
            .filter_map(|image| Some(self.base.page(image.str_or_null("url")?)))
            .collect())
    }
}

/// Lists name genres by number, or as objects.
fn find_genre<'a>(genres: &'a [(i64, MangaTag)], jo: &Value) -> Option<&'a MangaTag> {
    let slug = jo.str_or_null("slug");
    genres
        .iter()
        .find(|(id, tag)| Some(*id) == jo.as_i64() || Some(&tag.key) == slug.as_ref())
        .map(|(_, tag)| tag)
}

fn content_rating(jo: &Value) -> ContentRating {
    match jo.str_or_null("content_rating").as_deref() {
        Some("suggestive") => ContentRating::Suggestive,
        // Upstream does not know "pornographic" and calls it safe.
        Some("erotica" | "pornographic") => ContentRating::Adult,
        _ => ContentRating::Safe,
    }
}

/// Upstream only tells whether a title has ended.
fn state(jo: &Value) -> Option<MangaState> {
    let number = jo.int_or("status", 0);
    STATES.iter().find(|(_, n)| *n == number).map(|(s, _)| *s)
}

fn group_name(jo: &Value) -> String {
    match jo.arr("group_name") {
        Some(names) => names
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        None => jo.str_or_null("group_name").unwrap_or_default(),
    }
}

#[async_trait]
impl MangaParser for ComicK {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Popularity,
            SortOrder::Updated,
            SortOrder::Rating,
            SortOrder::Newest,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
            is_tags_exclusion_supported: true,
            is_search_supported: true,
            is_search_with_filters_supported: true,
            is_year_range_supported: true,
            ..FilterCapabilities::default()
        }
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![self.base.domain_key.clone(), self.base.user_agent_key.clone()]
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        let mut segments = link.path_segments()?;
        if segments.next()? != "comic" {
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
        let Some(url) = self.list_url(page, order, filter)? else {
            return Ok(Vec::new());
        };
        let genres = self.genres().await?;
        let json = self.base.get_json(&url).await?;
        *self.next_cursor.lock().unwrap_or_else(|e| e.into_inner()) = json.str_or_null("next_cursor");
        let list = self.parse_list(&json, genres);
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let page = async {
            let doc = self.base.get_doc(&format!("/comic/{}", manga.url)).await?;
            self.parse_details(manga, &doc)
        };
        let (details, chapters) = futures::try_join!(page, self.load_chapters(&manga.url))?;
        Ok(Manga {
            chapters: Some(chapters),
            ..details
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(&self.base.get_doc(&chapter.url).await?)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_tags: self.genres().await?.iter().map(|(_, t)| t.clone()).collect(),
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
    use crate::sites::testing::{ctx, doc};
    use serde_json::json;

    #[test]
    fn list_keeps_kotatsu_ids_and_each_title_once() {
        let p = ComicK::new(ctx());
        let genres = p.parse_genres(&json!({ "genres": [{ "id": 813, "name": "harem", "slug": "harem" }] }));
        let row = json!({ "slug": "a", "title": "A", "content_rating": "erotica", "genres": [813, 5], "status": 2 });
        let list = p.parse_list(&json!({ "data": [row, row] }), &genres);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].id, list[0].url.as_str()), (p.base.uid("a"), "a"));
        assert_eq!(list[0].public_url, "https://comick.art/comic/a");
        assert_eq!(list[0].tags[0].key, "harem");
        assert_eq!(list[0].state, Some(MangaState::Finished));
        assert_eq!(list[0].content_rating, Some(ContentRating::Adult));
    }

    #[test]
    fn one_upload_per_chapter() {
        let p = ComicK::new(ctx());
        let up = |hid: &str, chap: &str, group: &str, likes: i32, lang: &str| {
            json!({ "hid": hid, "chap": chap, "group_name": [group], "up_count": likes, "lang": lang,
                "vol": null, "title": "", "created_at": "2025-09-30T16:00:25.000000Z" })
        };
        let all = [
            up("b2", "2", "Big", 0, "en"),
            up("b1", "1", "Big", 0, "en"),
            up("s1", "1", "Small", 9, "en"),
            up("s3", "3", "Small", 1, "en"),
            up("o3", "3", "Other", 5, "en"),
            up("b5", "5", "Big", 0, "en"),
            up("f4", "4", "Big", 0, "fr"),
        ];
        let chapters = p.pick_chapters("a", &all.iter().collect::<Vec<_>>());
        let urls: Vec<_> = chapters.iter().map(|c| c.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "/comic/a/b1-chapter-1-en",
                "/comic/a/b2-chapter-2-en",
                "/comic/a/o3-chapter-3-en",
                "/comic/a/b5-chapter-5-en"
            ]
        );
        assert_eq!(chapters[0].title.as_deref(), Some("Ch. 1"));
        assert_eq!(chapters[0].upload_date, 1_759_248_025_000);
    }

    #[test]
    fn details_and_pages() {
        let p = ComicK::new(ctx());
        let page = doc(
            r#"<script type="application/json" id="comic-data">{"title":"A","slug":"a","status":1,"desc":"D","country":"kr",
            "md_titles":[{"title":"B"}],"md_comic_md_genres":[{"md_genres":{"name":"Isekai","slug":"isekai"}}],
            "authors":[{"name":"U"}],"artists":[{"name":"U"},{"name":"S"}]}</script>"#,
        );
        let m = p.parse_details(&p.base.manga_stub("a"), &page).unwrap();
        assert_eq!(
            (m.title.as_str(), m.authors.len(), m.alt_titles.len()),
            ("A", 2, 1)
        );
        let tags: Vec<_> = m.tags.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(tags, ["manhwa", "isekai"]);
        let reader =
            doc(r#"<script id="sv-data">{"chapter":{"images":[{"url":"https://c.test/1.webp"}]}}</script>"#);
        assert_eq!(p.parse_pages(&reader).unwrap()[0].url, "https://c.test/1.webp");
    }

    #[test]
    fn addresses() {
        let p = ComicK::new(ctx());
        let search = MangaListFilter::search("reader");
        let url = p.list_url(1, SortOrder::Updated, &search).unwrap().unwrap();
        assert!(url.contains("&q=reader") && !url.contains("order_by"), "{url}");
        assert!(p.list_url(2, SortOrder::Updated, &search).unwrap().is_none());
        assert!(
            p.list_url(1, SortOrder::Updated, &MangaListFilter::search("so"))
                .is_err()
        );
        let filter = MangaListFilter {
            tags: [p.base.tag("isekai", "Isekai"), p.base.tag("action", "Action")]
                .into_iter()
                .collect(),
            demographics: [Demographic::Josei].into_iter().collect(),
            types: [ContentType::Manhwa].into_iter().collect(),
            ..MangaListFilter::default()
        };
        let url = p.list_url(1, SortOrder::Popularity, &filter).unwrap().unwrap();
        assert!(
            url.ends_with(
                "&order_by=user_follow_count&order_direction=desc&genres[]=isekai&genres[]=action&demographic[]=2&country[]=kr"
            ),
            "{url}"
        );
        let link = url::Url::parse("https://comick.art/comic/a/x-chapter-1-en").unwrap();
        assert_eq!(p.link_url(&link).as_deref(), Some("a"));
    }
}
