//! VortexScans, HiveComic, NyxScans and SanaScans. Port of `site/iken/IkenParser.kt`; the other three
//! upstream subclasses moved to other platforms or are gone (December 2026). NyxScans and SanaScans come
//! from kotatsu-parsers-redo; its own code for them is not needed, the API answers like the others.
//!
//! Upstream stopped working when the list lost its `author` and `postContent` fields, the
//! reader lost its embedded JSON and `/series` lost its genre menu. What is read
//! differently here because of that is marked below.

use crate::sites::prelude::*;

pub static SOURCES: &[(SourceInfo, &[&str])] = &[
    (
        SourceInfo::new("VORTEXSCANS", "VortexScans", "en"),
        &["vortexscans.org"],
    ),
    (
        SourceInfo::new("HIVECOMIC", "HiveComic", "en"),
        &["hivetoons.org"],
    ),
    (SourceInfo::new("NYXSCANS", "Nyx Scans", "en"), &["nyxscans.com"]),
    (
        SourceInfo::new("SANASCANS", "Sana Scans", "en"),
        &["sanascans.com"],
    ),
];

const STATES: &[(MangaState, &str)] = &[
    (MangaState::Ongoing, "ONGOING"),
    (MangaState::Finished, "COMPLETED"),
    (MangaState::Abandoned, "DROPPED"),
    (MangaState::Upcoming, "COMING_SOON"),
];

const TYPES: &[(ContentType, &str)] = &[
    (ContentType::Manga, "MANGA"),
    (ContentType::Manhua, "MANHUA"),
    (ContentType::Manhwa, "MANHWA"),
    (ContentType::Other, "RUSSIAN"),
];

pub struct Iken {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl Iken {
    pub fn new(ctx: ParserContext, source: &'static SourceInfo, domains: &'static [&'static str]) -> Self {
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::new(18),
            date_format: DateFormat::new("yyyy-MM-dd", "en"),
        }
    }

    fn api(&self, path: &str) -> String {
        format!("https://api.{}/api/{path}", self.domain())
    }

    fn list_url(&self, page: i32, filter: &MangaListFilter) -> Result<String> {
        let query = filter.query.as_deref().map(url_encoded).unwrap_or_default();
        let mut url = self.api(&format!("query?page={page}&perPage=18&searchTerm={query}"));
        if !filter.tags.is_empty() {
            let tags: Vec<&str> = filter.tags.iter().map(|t| t.key.as_str()).collect();
            url += &format!("&genreIds={}", tags.join(","));
        }
        let kind = one_or_err(&filter.types)?
            .and_then(|kind| TYPES.iter().find(|(t, _)| t == kind))
            .map_or("", |(_, name)| *name);
        let state = one_or_err(&filter.states)?
            .and_then(|state| STATES.iter().find(|(s, _)| s == state))
            .map_or("", |(_, name)| *name);
        url += &format!("&seriesType={kind}&seriesStatus={state}");
        Ok(url)
    }

    /// Genres as tags; upstream leaves them out, the API now sends them with every title.
    fn genres(&self, items: Option<&Vec<Value>>) -> OrderedSet<MangaTag> {
        items
            .into_iter()
            .flatten()
            .filter_map(|jo| {
                let name = jo.str_or_null("name")?;
                Some(self.base.tag(jo.str_or_null("id")?, to_title_case(&name)))
            })
            .collect()
    }

    fn parse_manga(&self, jo: &Value) -> Option<Manga> {
        let slug = jo.str_or_null("slug")?;
        let status = jo.str_or_null("seriesStatus").unwrap_or_default();
        Some(Manga {
            // Upstream uses the site's number as it is, so titles of two sites (both count
            // from 1) could replace each other in the library.
            id: self.base.uid_from_id(jo.long_or("id", 0)),
            tags: self.genres(jo.arr("genres")),
            state: match status.as_str() {
                "CANCELLED" => Some(MangaState::Abandoned),
                // Upstream does not know this one.
                "HIATUS" => Some(MangaState::Paused),
                s => STATES.iter().find(|(_, n)| *n == s).map(|(s, _)| *s),
            },
            content_rating: jo.bool_or("hot", false).then_some(ContentRating::Adult),
            ..self.base.manga(
                &format!("/series/{slug}"),
                jo.str_or_null("postTitle")?,
                jo.str_or_null("featuredImage"),
            )
        })
    }

    /// Text novels are left out (unlike upstream): their chapters have no images.
    fn parse_list(&self, json: &Value) -> Vec<Manga> {
        json.arr("posts")
            .into_iter()
            .flatten()
            .filter(|jo| !is_novel(jo))
            .filter_map(|jo| self.parse_manga(jo))
            .collect()
    }

    fn parse_details(&self, manga: &Manga, post: &Value) -> Result<Manga> {
        let fresh = self
            .parse_manga(post)
            .ok_or_else(|| Error::parse("Title not found", &manga.url))?;
        Ok(Manga {
            // Upstream takes these from the list, which no longer has them.
            description: post.str_or_null("postContent"),
            authors: post.str_or_null("author").into_iter().collect(),
            alt_titles: post
                .str_or_null("alternativeTitles")
                .unwrap_or_default()
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
            id: manga.id,
            url: manga.url.clone(),
            public_url: manga.public_url.clone(),
            ..fresh
        })
    }

    fn parse_chapters(&self, json: &Value) -> Result<Vec<MangaChapter>> {
        let post = &json["post"];
        let slug = post.str_or_null("slug");
        let items = post.arr("chapters").map(Vec::as_slice).unwrap_or_default();
        // Like in the fork, which hides the chapters SanaScans sells. The other sites say so when one is
        // opened.
        let hide_locked = self.base.source.name == "SANASCANS";
        map_chapters(items, true, |_, jo| {
            if hide_locked && (jo.bool_or("isLocked", false) || !jo.bool_or("isAccessible", true)) {
                return Ok(None);
            }
            let series = slug.clone().or_else(|| jo["mangaPost"].str_or_null("slug"));
            let Some((series, chapter)) = series.zip(jo.str_or_null("slug")) else {
                return Ok(None);
            };
            let created = jo.str_or_null("createdAt").unwrap_or_default();
            Ok(Some(MangaChapter {
                id: jo.long_or("id", 0),
                upload_date: self.date_format.parse_safe(Some(substring_before(&created, "T"))),
                ..self.base.chapter(
                    &format!("/series/{series}/{chapter}"),
                    None,
                    jo.float_or("number", 0.0),
                )
            }))
        })
    }

    /// Upstream reads the images from JSON inside the page, which is gone.
    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        let images = doc.select(".comic-images-wrapper img");
        if images.is_empty() && doc.select_first("svg.lucide-lock").is_some() {
            return Err(Error::ContentUnavailable("Need to unlock chapter!".into()));
        }
        images
            .into_iter()
            .map(|img| Ok(self.base.page(img.require_src()?)))
            .collect()
    }
}

fn is_novel(jo: &Value) -> bool {
    jo.bool_or("isNovel", false)
        || jo.str_or_null("seriesType").as_deref() == Some("NOVEL")
        || jo
            .str_or_null("postTitle")
            .is_some_and(|title| title.contains("[Novel]"))
}

#[async_trait]
impl MangaParser for Iken {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Popularity]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_search_with_filters_supported: true,
            is_multiple_tags_supported: true,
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
        let mut page = paginator.page_for(offset);
        loop {
            let json = self.base.get_json(&self.list_url(page, filter)?).await?;
            let list = self.parse_list(&json);
            // A page with nothing but novels is not the end of the list.
            if list.is_empty() && json.arr("posts").is_some_and(|posts| !posts.is_empty()) {
                page += 1;
                continue;
            }
            paginator.on_list_received(offset, page, list.len());
            return Ok(list);
        }
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let slug = last_path_segment(&manga.url);
        let json = self
            .base
            .get_json(&self.api(&format!("post?postSlug={}", url_encoded(slug))))
            .await?;
        let post = &json["post"];
        let details = self.parse_details(manga, post)?;
        let chapters = self
            .base
            .get_json(&self.api(&format!(
                "chapters?postId={}&skip=0&take=900&order=desc&userid=",
                post.long_or("id", 0)
            )))
            .await?;
        Ok(Manga {
            chapters: Some(self.parse_chapters(&chapters)?),
            ..details
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(&self.base.get_doc(&chapter.url).await?)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        // Upstream reads a menu on `/series` that no longer exists.
        let genres = self.base.get_json(&self.api("genres")).await?;
        Ok(FilterOptions {
            available_tags: self.genres(genres.as_array()),
            available_states: STATES.iter().map(|(s, _)| *s).collect(),
            available_content_types: TYPES.iter().map(|(t, _)| *t).collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};
    use serde_json::json;

    fn parser() -> Iken {
        Iken::new(ctx(), &SOURCES[0].0, SOURCES[0].1)
    }

    #[test]
    fn list_details_and_chapters() {
        let p = parser();
        let post = json!({ "id": 903, "slug": "a", "postTitle": "A", "featuredImage": "https://s.test/a.png",
            "isNovel": false, "seriesStatus": "ONGOING", "hot": false,
            "genres": [{ "id": 1, "name": "Action" }] });
        let list = p.parse_list(
            &json!({ "posts": [post, { "id": 1, "slug": "n", "postTitle": "N", "isNovel": true }] }),
        );
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].url, "/series/a");
        let hive = Iken::new(ctx(), &SOURCES[1].0, SOURCES[1].1);
        assert_ne!(list[0].id, hive.parse_manga(&post).unwrap().id);
        assert_eq!(
            (list[0].tags[0].key.as_str(), list[0].state),
            ("1", Some(MangaState::Ongoing))
        );

        let mut full = post.clone();
        full["postContent"] = json!("<p>D</p>");
        full["author"] = json!("");
        full["alternativeTitles"] = json!("B\n\n C ");
        let m = p.parse_details(&p.base.manga_stub("/series/a"), &full).unwrap();
        assert_eq!(
            (m.title.as_str(), m.description.as_deref()),
            ("A", Some("<p>D</p>"))
        );
        assert_eq!((m.authors.len(), m.alt_titles.len()), (0, 2));

        let c = p
            .parse_chapters(&json!({ "post": { "chapters": [
                { "id": 12, "slug": "chapter-2", "number": 2, "createdAt": "2024-01-02T03:04:05Z", "mangaPost": { "slug": "a" } },
                { "id": 11, "slug": "chapter-1", "number": 1, "createdAt": "2024-01-01T00:00:00Z", "mangaPost": { "slug": "a" } }] } }))
            .unwrap();
        assert_eq!(
            (c[1].id, c[1].url.as_str(), c[1].number),
            (12, "/series/a/chapter-2", 2.0)
        );
        assert_eq!(c[1].upload_date, 1_704_153_600_000);
    }

    #[test]
    fn sanascans_hides_sold_chapters() {
        let chapters = json!({ "post": { "slug": "a", "chapters": [
            { "id": 2, "slug": "chapter-2", "number": 2, "isLocked": true, "isAccessible": false },
            { "id": 1, "slug": "chapter-1", "number": 1, "isLocked": false, "isAccessible": true }] } });
        let count = |name: &str| {
            let (info, domains) = SOURCES.iter().find(|(s, _)| s.name == name).unwrap();
            Iken::new(ctx(), info, domains)
                .parse_chapters(&chapters)
                .unwrap()
                .len()
        };
        assert_eq!((count("SANASCANS"), count("NYXSCANS")), (1, 2));
    }

    #[test]
    fn pages_and_locked_chapters() {
        let p = parser();
        let pages = p
            .parse_pages(&doc(
                r#"<div class="comic-images-wrapper reader-mode-strip"><figure><img src="https://s.test/1.webp"></figure></div><img src="/like.webp">"#,
            ))
            .unwrap();
        assert_eq!(pages.len(), 1);
        let locked = p.parse_pages(&doc(r#"<svg class="lucide lucide-lock"></svg>"#));
        assert!(matches!(locked, Err(Error::ContentUnavailable(_))));
    }

    #[test]
    fn filters_go_into_the_address() {
        let p = parser();
        let filter = MangaListFilter {
            tags: [p.base.tag("1", "Action"), p.base.tag("3", "Shounen")]
                .into_iter()
                .collect(),
            states: [MangaState::Finished].into_iter().collect(),
            ..MangaListFilter::default()
        };
        assert_eq!(
            p.list_url(2, &filter).unwrap(),
            "https://api.vortexscans.org/api/query?page=2&perPage=18&searchTerm=&genreIds=1,3&seriesType=&seriesStatus=COMPLETED"
        );
    }
}
