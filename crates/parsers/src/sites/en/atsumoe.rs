//! Atsumaru (JSON API). Port of `site/en/AtsuMoe.kt` of kotatsu-parsers-redo.
//!
//! The site limits how much is read at a time: past it, a chapter arrives as one advertisement or with
//! its pages shuffled. Upstream resets that limit; here the reader is told to wait instead.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("ATSUMOE", "Atsu.moe", "en");

const PAGE_SIZE: usize = 40;
const GENRE: &str = "genre:";
const SHOW_ADULT: ConfigKey = ConfigKey::ShowSuspiciousContent(false);
const STATES: &[(MangaState, &str)] = &[
    (MangaState::Ongoing, "Ongoing"),
    (MangaState::Finished, "Completed"),
    (MangaState::Paused, "Hiatus"),
    (MangaState::Abandoned, "Canceled"),
];
/// The site spells it "Manwha" in some places and "Manhwa" in others.
const TYPES: &[(ContentType, &str)] = &[
    (ContentType::Manga, "`Manga`"),
    (ContentType::Manhwa, "`Manwha`,`Manhwa`"),
    (ContentType::Manhua, "`Manhua`"),
    (ContentType::Other, "`OEL`,`Other`"),
];

pub struct AtsuMoe {
    base: ParserBase,
    paged: PagedState,
}

impl AtsuMoe {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, &["atsu.moe"]),
            paged: PagedState::new(PAGE_SIZE),
        }
    }

    fn show_adult(&self) -> bool {
        self.base.config().get_bool(&SHOW_ADULT)
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> String {
        let home = match order {
            SortOrder::Popularity => Some("popular?timeframe=daily"),
            SortOrder::Updated => Some("recentlyUpdated?"),
            _ => None,
        };
        if let Some(home) = home.filter(|_| filter.is_empty()) {
            let offset = (page - 1) * PAGE_SIZE as i32;
            let adult = if self.show_adult() { "&adult=1" } else { "" };
            return format!(
                "/api/home2/{home}&offset={offset}&limit={PAGE_SIZE}&types=Manga,Manwha,Manhua,OEL&mediums=Comic{adult}"
            )
            .replace("?&", "?");
        }
        let query = filter.query().map(str::trim).filter(|q| !q.is_empty());
        let mut url = format!(
            "/collections/manga/documents/search?q={}&filter_by={}&page={page}&per_page={PAGE_SIZE}&include_fields=id,title,englishTitle,poster,posterMedium,isAdult",
            url_encoded(query.unwrap_or("*")),
            url_encoded(&self.search_filter(filter)),
        );
        url += if query.is_some() {
            "&query_by=title,englishTitle,otherNames,authors&query_by_weights=4,3,2,1&num_typos=4,3,2,1"
        } else {
            match order {
                SortOrder::Rating => "&sort_by=mbRating:desc",
                SortOrder::Alphabetical => "&sort_by=title:asc",
                // The search knows no date of the last chapter.
                SortOrder::Added | SortOrder::Updated => "&sort_by=dateAdded:desc",
                _ => "&sort_by=views:desc",
            }
        };
        url
    }

    fn search_filter(&self, filter: &MangaListFilter) -> String {
        let mut parts = vec![
            "hidden:!=true".to_owned(),
            "medium:!=[`Novel`]".to_owned(),
            "views:>0".to_owned(),
        ];
        if !self.show_adult() {
            parts.push("isAdult:=false".to_owned());
        }
        // A tag key is a genre with a prefix, or else one of the site's 6000 finer tags.
        let field = |tag: &MangaTag| match tag.key.strip_prefix(GENRE) {
            Some(id) => ("genreIds", id.to_owned()),
            None => ("tagIds", tag.key.clone()),
        };
        for tag in &filter.tags {
            let (name, id) = field(tag);
            parts.push(format!("{name}:=`{id}`"));
        }
        for tag in &filter.tags_exclude {
            let (name, id) = field(tag);
            parts.push(format!("{name}:!=[`{id}`]"));
        }
        let types: Vec<&str> = TYPES
            .iter()
            .filter(|(t, _)| filter.types.contains(t))
            .map(|(_, name)| *name)
            .collect();
        if !types.is_empty() {
            parts.push(format!("type:=[{}]", types.join(",")));
        }
        let states: Vec<String> = STATES
            .iter()
            .filter(|(s, _)| filter.states.contains(s))
            .map(|(_, name)| format!("`{name}`"))
            .collect();
        if !states.is_empty() {
            parts.push(format!("status:=[{}]", states.join(",")));
        }
        parts.join(" && ")
    }

    /// Images are on the `cdn.` subdomain.
    fn image_url(&self, path: &str) -> String {
        let url = if path.starts_with("http") {
            path.to_owned()
        } else if let Some(rest) = path.strip_prefix("//") {
            format!("https://{rest}")
        } else {
            let path = path.trim_start_matches('/');
            let path = path.strip_prefix("static/").unwrap_or(path);
            format!("https://{}/static/{path}", self.domain())
        };
        match url.split_once("://") {
            Some((_, rest)) if !rest.starts_with("cdn.") => format!("https://cdn.{rest}"),
            _ => url,
        }
    }

    fn parse_manga(&self, jo: &Value) -> Option<Manga> {
        let id = jo.str_or_null("id")?;
        let title = jo
            .str_or_null("title")
            .or_else(|| jo.str_or_null("englishTitle"))
            .unwrap_or_else(|| "Unknown".into());
        // Lists, searches and title pages name the cover differently.
        let poster = jo.field("poster").filter(|p| p.is_object()).unwrap_or(jo);
        let cover = ["mediumImage", "posterMedium", "image", "poster"]
            .iter()
            .find_map(|key| poster.str_or_null(key));
        Some(Manga {
            id: self.base.uid(&id),
            content_rating: Some(if jo.bool_or("isAdult", false) {
                ContentRating::Adult
            } else {
                ContentRating::Safe
            }),
            ..self
                .base
                .manga(&format!("/manga/{id}"), title, cover.map(|c| self.image_url(&c)))
        })
    }

    fn parse_details(&self, manga: &Manga, page: &Value, chapters: &Value) -> Result<Manga> {
        let fresh = self
            .parse_manga(page)
            .ok_or_else(|| Error::parse("Title not found", &manga.url))?;
        let items = |key| page.arr(key).into_iter().flatten();
        let tag = |jo: &Value, prefix: &str| {
            let key = format!("{prefix}{}", jo.str_or_null("id")?);
            Some(self.base.tag(key, jo.str_or_null("name")?))
        };
        let status = page.str_or_null("status").unwrap_or_default().to_lowercase();
        let teams: HashMap<String, String> = items("scanlators")
            .filter_map(|s| Some((s.str_or_null("id")?, s.str_or_null("name")?)))
            .collect();
        Ok(Manga {
            id: manga.id,
            url: manga.url.clone(),
            // Upstream leaves these out.
            alt_titles: items("otherNames")
                .filter_map(Value::as_str)
                .filter(|name| *name != fresh.title)
                .map(str::to_owned)
                .collect(),
            description: page.str_or_null("synopsis"),
            large_cover_url: page["poster"]
                .str_or_null("largeImage")
                .map(|c| self.image_url(&c)),
            tags: items("genres")
                .filter_map(|jo| tag(jo, GENRE))
                .chain(items("tags").filter_map(|jo| tag(jo, "")))
                .collect(),
            authors: items("authors").filter_map(|a| a.str_or_null("name")).collect(),
            state: match status.as_str() {
                "cancelled" => Some(MangaState::Abandoned),
                s => STATES
                    .iter()
                    .find(|(_, n)| n.eq_ignore_ascii_case(s))
                    .map(|(s, _)| *s),
            },
            chapters: Some(self.parse_chapters(manga, chapters, &teams)),
            ..fresh
        })
    }

    /// Every team that translates the title gets its own list.
    fn parse_chapters(
        &self,
        manga: &Manga,
        json: &Value,
        teams: &HashMap<String, String>,
    ) -> Vec<MangaChapter> {
        let manga_id = last_path_segment(&manga.url);
        let mut chapters: Vec<MangaChapter> = json
            .arr("chapters")
            .into_iter()
            .flatten()
            .filter_map(|jo| {
                let url = format!("{manga_id}/{}", jo.str_or_null("id")?);
                let team = jo
                    .str_or_null("scanlationMangaId")
                    .and_then(|id| teams.get(&id))
                    .cloned();
                Some(MangaChapter {
                    upload_date: jo.long_or("createdAt", 0),
                    branch: team.clone().filter(|_| teams.len() > 1),
                    scanlator: team,
                    ..self
                        .base
                        .chapter(&url, jo.str_or_null("title"), jo.float_or("number", 0.0))
                })
            })
            .collect();
        let same_number = |a: &MangaChapter, b: &MangaChapter| {
            a.number
                .total_cmp(&b.number)
                .then_with(|| a.branch.cmp(&b.branch))
        };
        chapters.sort_by(|a, b| same_number(a, b).then_with(|| a.upload_date.cmp(&b.upload_date)));
        // A team can have several uploads of one number, some of them other chapters with a wrong
        // number. The newest keeps it, the others stay in place without one.
        for i in 1..chapters.len() {
            if same_number(&chapters[i - 1], &chapters[i]) == Ordering::Equal {
                chapters[i - 1].number = 0.0;
            }
        }
        chapters
    }

    fn parse_pages(&self, json: &Value) -> Result<Vec<MangaPage>> {
        let images: Vec<String> = json["readChapter"]
            .arr("pages")
            .into_iter()
            .flatten()
            .filter_map(|p| p.str_or_null("image"))
            .collect();
        if limit_reached(&images) {
            return Err(Error::ContentUnavailable(
                "Atsu.moe's reading limit is reached. Wait a while, then open the chapter again".into(),
            ));
        }
        Ok(images
            .iter()
            .map(|path| self.base.page(self.image_url(path)))
            .collect())
    }
}

/// An advertisement instead of the pages, or pages named 0, 1, 2, ... that are not in that order. Files
/// with other names do not show whether they are shuffled.
fn limit_reached(images: &[String]) -> bool {
    if let [only] = images {
        return only.contains("/static/promo/");
    }
    let numbers: Option<Vec<u32>> = images
        .iter()
        .map(|image| {
            let file = last_path_segment(substring_before(image, "?"));
            substring_before_last(file, ".").parse().ok()
        })
        .collect();
    numbers.is_some_and(|numbers| !numbers.is_sorted())
}

#[async_trait]
impl MangaParser for AtsuMoe {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Popularity,
            SortOrder::Updated,
            SortOrder::Rating,
            SortOrder::Alphabetical,
            SortOrder::Added,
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
        vec![self.base.domain_key.clone(), SHOW_ADULT]
    }

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let json = self.base.get_json(&self.list_url(page, order, filter)).await?;
        let list: Vec<Manga> = match json.arr("items") {
            Some(items) => items.iter().filter_map(|jo| self.parse_manga(jo)).collect(),
            None => json
                .arr("hits")
                .into_iter()
                .flatten()
                .filter_map(|hit| self.parse_manga(&hit["document"]))
                .collect(),
        };
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let id = last_path_segment(&manga.url);
        let page_url = format!("/api/manga/page?id={id}");
        let chapters_url = format!("/api/manga/allChapters?mangaId={id}");
        let (page, chapters) =
            futures::try_join!(self.base.get_json(&page_url), self.base.get_json(&chapters_url))?;
        self.parse_details(manga, &page["mangaPage"], &chapters)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let (manga, id) = chapter
            .url
            .split_once('/')
            .ok_or_else(|| Error::parse("Unexpected chapter address", &chapter.url))?;
        let url = format!("/api/read/chapter?mangaId={manga}&chapterId={id}");
        self.parse_pages(&self.base.get_json(&url).await?)
    }

    async fn get_related(&self, _seed: &Manga) -> Result<Vec<Manga>> {
        Ok(Vec::new())
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let json = self.base.get_json("/api/explore/availableFilters").await?;
        Ok(FilterOptions {
            available_tags: json
                .arr("genres")
                .into_iter()
                .flatten()
                .filter_map(|g| {
                    let key = format!("{GENRE}{}", g.str_or_null("id")?);
                    Some(self.base.tag(key, g.str_or_null("name")?))
                })
                .collect(),
            available_states: STATES.iter().map(|(s, _)| *s).collect(),
            available_content_types: TYPES.iter().map(|(t, _)| *t).collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::ctx;
    use serde_json::json;

    #[test]
    fn titles_and_covers() {
        let p = AtsuMoe::new(ctx());
        let m = p
            .parse_manga(&json!({ "id": "m_0t", "title": "A", "image": "posters/a.jpg",
                "mediumImage": "posters/a-w360.avif", "isAdult": true }))
            .unwrap();
        assert_eq!((m.id, m.url.as_str()), (p.base.uid("m_0t"), "/manga/m_0t"));
        assert_eq!(
            m.cover_url.as_deref(),
            Some("https://cdn.atsu.moe/static/posters/a-w360.avif")
        );
        assert_eq!(m.content_rating, Some(ContentRating::Adult));
        assert_eq!(
            p.image_url("/static/a.webp"),
            "https://cdn.atsu.moe/static/a.webp"
        );
        assert_eq!(
            p.image_url("//cdn.atsu.moe/a.webp"),
            "https://cdn.atsu.moe/a.webp"
        );
    }

    #[test]
    fn one_branch_per_team() {
        let p = AtsuMoe::new(ctx());
        let page = json!({ "id": "x", "title": "A", "otherNames": ["A", "B"], "status": "Hiatus", "synopsis": "D",
            "poster": { "mediumImage": "m.avif", "largeImage": "l.avif" }, "genres": [{ "id": "6", "name": "Comedy" }],
            "tags": [{ "id": "11", "name": "Office" }], "scanlators": [{ "id": "t1", "name": "T1" }, { "id": "t2", "name": "T2" }] });
        let up = |id: &str, number: i32, team: &str, date: i64| json!({ "id": id, "number": number, "scanlationMangaId": team, "createdAt": date, "title": "T" });
        let chapters = json!({ "chapters": [up("c", 2, "t1", 9), up("a", 1, "t1", 5), up("b", 1, "t1", 4), up("d", 1, "t2", 1)] });
        let m = p
            .parse_details(&p.base.manga_stub("/manga/x"), &page, &chapters)
            .unwrap();
        assert_eq!((m.state, m.alt_titles.len()), (Some(MangaState::Paused), 1));
        let keys: Vec<_> = m.tags.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, ["genre:6", "11"]);
        let list: Vec<_> = m
            .chapters
            .as_deref()
            .unwrap()
            .iter()
            .map(|c| (c.url.as_str(), c.number, c.branch.as_deref().unwrap()))
            .collect();
        assert_eq!(
            list,
            [
                ("x/b", 0.0, "T1"),
                ("x/a", 1.0, "T1"),
                ("x/d", 1.0, "T2"),
                ("x/c", 2.0, "T1")
            ]
        );
    }

    #[test]
    fn a_reached_limit_is_reported() {
        let p = AtsuMoe::new(ctx());
        let read = |images: &[&str]| {
            let pages: Vec<_> = images.iter().map(|i| json!({ "image": i })).collect();
            p.parse_pages(&json!({ "readChapter": { "pages": pages } }))
        };
        assert_eq!(read(&["/a/0.webp", "/a/1.webp", "/a/10.webp"]).unwrap().len(), 3);
        assert_eq!(read(&["/a/f3.webp", "/a/b1.webp"]).unwrap().len(), 2);
        assert!(read(&["/a/2.webp", "/a/0.webp", "/a/1.webp"]).is_err());
        assert!(read(&["/static/promo/app.webp"]).is_err());
    }

    #[test]
    fn addresses() {
        let p = AtsuMoe::new(ctx());
        let all = MangaListFilter::default();
        assert_eq!(
            p.list_url(2, SortOrder::Updated, &all),
            "/api/home2/recentlyUpdated?offset=40&limit=40&types=Manga,Manwha,Manhua,OEL&mediums=Comic"
        );
        assert!(
            p.list_url(1, SortOrder::Popularity, &all)
                .contains("popular?timeframe=daily&offset=0")
        );
        let filter = MangaListFilter {
            tags: [p.base.tag("genre:6", ""), p.base.tag("11", "")]
                .into_iter()
                .collect(),
            states: [MangaState::Finished].into_iter().collect(),
            types: [ContentType::Manhwa].into_iter().collect(),
            ..MangaListFilter::default()
        };
        assert_eq!(
            p.search_filter(&filter),
            "hidden:!=true && medium:!=[`Novel`] && views:>0 && isAdult:=false && genreIds:=`6` && tagIds:=`11` && type:=[`Manwha`,`Manhwa`] && status:=[`Completed`]"
        );
    }
}
