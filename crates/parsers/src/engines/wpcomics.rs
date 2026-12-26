//! WpComics engine (the NetTruyen family). Port of `site/wpcomics/WpComicsParser.kt` and of
//! the subclasses in [`HAND_PACK`]. `sites/en/xoxocomics.rs` replaces nearly all of the base
//! class and stays on its own.

use std::sync::Arc;

use futures::lock::Mutex;
use indexmap::IndexMap;
use rustatsu_net::NetError;
use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::sites::prelude::*;
use crate::util::date::english_chapter_date;
use crate::util::html::try_selector;

/// The upstream subclasses that still had a website in December 2026.
pub const HAND_PACK: &str = r#"
[[source]]
name = "NETTRUYEN"
title = "NetTruyen"
locale = "vi"
domains = ["nettruyenar.com"]
page_size = 36
chapters = "slug_and_id"
origin = "wpcomics/vi/NetTruyen.kt"

[[source]]
name = "NETTRUYENVIE"
title = "NetTruyenVie"
locale = "vi"
domains = ["nettruyenvia.com"]
page_size = 36
chapters = "slug"
select_desc = "div.detail-content > div"
origin = "wpcomics/vi/NetTruyenVie.kt"

[[source]]
name = "NHATTRUYENVN"
title = "NhatTruyenVN"
locale = "vi"
domains = ["nhattruyenqq.com"]
page_size = 36
chapters = "slug_with_number"
origin = "wpcomics/vi/NhatTruyenVN.kt"

[[source]]
name = "NETTRUYENHE"
title = "NetTruyenHE"
locale = "vi"
domains = ["nettruyenhe.com"]
page_size = 20
list_url = "/tim-kiem-nang-cao"
advanced_search = true
origin = "wpcomics/vi/NetTruyenHE.kt"
"#;

/// Where a subclass gets its chapters from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Chapters {
    /// The title page (`WpComicsParser.getChapters`).
    #[default]
    Page,
    /// The JSON service, asked with the `name-123` address split into name and id.
    SlugAndId,
    /// The JSON service, asked with the last part of the address.
    Slug,
    /// Like `Slug`, but numbered by the site's `chapter_num`.
    SlugWithNumber,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WpComicsConfig {
    pub page_size: usize,
    pub list_url: String,
    pub date_pattern: String,
    pub select_desc: String,
    pub chapters: Chapters,
    /// `NetTruyenHE`: another search form with more orders, states and genre exclusion.
    pub advanced_search: bool,
    pub origin: Option<String>,
}

impl Default for WpComicsConfig {
    fn default() -> Self {
        Self {
            page_size: 48,
            list_url: "/tim-truyen".into(),
            date_pattern: "dd/MM/yy".into(),
            select_desc: "div.detail-content p".into(),
            chapters: Chapters::Page,
            advanced_search: false,
            origin: None,
        }
    }
}

const ONGOING: &[&str] = &["Đang tiến hành", "Đang cập nhật", "Ongoing", "Updating", "連載中"];
const FINISHED: &[&str] = &["Hoàn thành", "Đã hoàn thành", "Complete", "Completed", "完結済み"];

const SELECT_STATE: &str = "div.col-info li.status p:not(.name)";
const SELECT_AUTHOR: &str = "div.col-info li.author p:not(.name), li.author p.col-xs-8";

/// Deviation: upstream looks for a bare "h" before the months, which turns "2 tháng trước"
/// (two months ago) into two hours.
const UNITS: &[(&[&str], Unit)] = &[
    (&["giây"], Unit::Second),
    (&["phút"], Unit::Minute),
    (&["giờ"], Unit::Hour),
    (&["ngày"], Unit::Day),
    (&["tháng"], Unit::Month),
    (&["năm"], Unit::Year),
];

pub struct WpComics {
    base: ParserBase,
    def: Arc<SourceDef<WpComicsConfig>>,
    paged: PagedState,
    date_format: DateFormat,
    /// Dates of the current year come with a time instead: "10:30 05/03".
    hour_format: DateFormat,
    json_format: DateFormat,
    /// Genre title -> tag (`tagCache`).
    tags: Mutex<Option<IndexMap<String, MangaTag>>>,
}

impl Engine for WpComics {
    type Config = WpComicsConfig;

    fn validate(def: &SourceDef<WpComicsConfig>) -> Result<(), String> {
        try_selector(&def.config.select_desc).map(|_| ())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<WpComicsConfig>>,
    ) -> Self {
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::new(def.config.page_size),
            date_format: DateFormat::new(&def.config.date_pattern, source.locale),
            hour_format: DateFormat::new("HH:mm dd/MM", source.locale),
            json_format: DateFormat::new("yyyy-MM-dd HH:mm:ss", source.locale),
            tags: Mutex::new(None),
            def,
        }
    }
}

impl WpComics {
    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let c = &self.def.config;
        let root = format!("https://{}", self.domain());
        if c.advanced_search {
            return Self::advanced_url(&root, &c.list_url, page, order, filter);
        }
        let root = root + &c.list_url;
        if let Some(q) = filter.query() {
            return Ok(format!("{root}?keyword={}&page={page}", url_encoded(q)));
        }
        let genre = one_or_err(&filter.tags)?.map_or(String::new(), |t| format!("/{}", t.key));
        let sort = match order {
            SortOrder::Popularity => 10,
            SortOrder::Newest => 15,
            SortOrder::Rating => 20,
            _ => 0,
        };
        let status = one_or_err(&filter.states)?.map_or("", |s| match s {
            MangaState::Ongoing => "&status=1",
            MangaState::Finished => "&status=2",
            _ => "&status=-1",
        });
        Ok(format!("{root}{genre}?sort={sort}{status}&page={page}"))
    }

    /// `NetTruyenHE.getListPage`.
    fn advanced_url(
        root: &str,
        list_url: &str,
        page: i32,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<String> {
        if let Some(q) = filter.query() {
            return Ok(format!("{root}/search/{page}/?keyword={}", url_encoded(q)));
        }
        let keys =
            |tags: &OrderedSet<MangaTag>| tags.iter().map(|t| t.key.as_str()).collect::<Vec<_>>().join(",");
        let status = one_or_err(&filter.states)?.map_or("", |s| match s {
            MangaState::Ongoing => "&status=on-going",
            MangaState::Finished => "&status=completed",
            MangaState::Paused => "&status=on-hold",
            MangaState::Abandoned => "&status=canceled",
            _ => "&status=-1",
        });
        let sort = match order {
            SortOrder::Popularity => "views",
            SortOrder::Newest => "new",
            SortOrder::Rating => "score",
            SortOrder::Alphabetical => "az",
            SortOrder::AlphabeticalDesc => "za",
            _ => "latest-updated",
        };
        Ok(format!(
            "{root}{list_url}/{page}/?genres={}&notGenres={}&sex=All{status}&chapter_count=0&sort={sort}",
            keys(&filter.tags),
            keys(&filter.tags_exclude),
        ))
    }

    fn parse_list(&self, doc: &Document, tags: &IndexMap<String, MangaTag>) -> Vec<Manga> {
        doc.select("div.items div.item")
            .into_iter()
            .filter_map(|item| {
                let url = item
                    .select_first("div.image > a")?
                    .attr_as_absolute_url_or_null("href")?;
                let tooltip = item.select_first("div.box_tootip");
                let field = |label: &str| {
                    let css = format!("div.message_main > p:contains({label})");
                    tooltip.and_then(|t| t.select_first(&css)).map(|e| e.own_text())
                };
                let title = item
                    .select_first("div.box_tootip div.title, h3 a")
                    .map(|e| e.text())
                    .unwrap_or_default();
                let cover = item.select_first("div.image a img").and_then(image_url);
                Some(Manga {
                    // Only the last part of the address feeds the id.
                    id: self.base.uid(substring_after_last(&url, "/")),
                    state: field("Tình trạng").and_then(|s| state(&s)),
                    tags: field("Thể loại")
                        .unwrap_or_default()
                        .split(',')
                        .filter_map(|t| tags.get(t.trim()).cloned())
                        .collect(),
                    authors: non_empty(field("Tác giả")).into_iter().collect(),
                    description: tooltip
                        .and_then(|t| t.select_first("div.box_text"))
                        .map(|e| e.text()),
                    public_url: url.clone(),
                    ..self
                        .base
                        .manga(&to_relative_url(&url, &self.domain()), title, cover)
                })
            })
            .collect()
    }

    fn parse_tags(&self, doc: &Document) -> Result<IndexMap<String, MangaTag>> {
        let pairs: Vec<(String, String)> = if self.def.config.advanced_search {
            doc.select("div.genre-item")
                .iter()
                .map(|e| {
                    let key = e.select_first_or_err("span")?.attr("data-id");
                    Ok((e.text(), key.to_owned()))
                })
                .collect::<Result<_>>()?
        } else {
            doc.select("div.dropdown-genres select option")
                .iter()
                .map(|e| (e.text(), substring_after_last(e.attr("value"), "/").to_owned()))
                .collect()
        };
        Ok(pairs
            .into_iter()
            .filter(|(title, key)| !title.is_empty() && !key.is_empty())
            .map(|(title, key)| (title.clone(), self.base.tag(key, title)))
            .collect())
    }

    async fn tags(&self) -> Result<IndexMap<String, MangaTag>> {
        let mut cache = self.tags.lock().await;
        if let Some(tags) = cache.as_ref() {
            return Ok(tags.clone());
        }
        let tags = self.parse_tags(&self.base.get_doc(&self.def.config.list_url).await?)?;
        *cache = Some(tags.clone());
        Ok(tags)
    }

    fn parse_details(&self, manga: &Manga, doc: &Document, tags: &IndexMap<String, MangaTag>) -> Manga {
        let rating = doc
            .select_first("div.star input")
            .and_then(|e| e.attr("value").trim().parse::<f32>().ok());
        Manga {
            description: doc.select_first(&self.def.config.select_desc).map(|e| e.html()),
            alt_titles: doc
                .select_first("h2.other-name")
                .and_then(|e| e.text_or_null())
                .into_iter()
                .collect(),
            authors: non_empty(Some(elements_text(&doc.select(SELECT_AUTHOR))))
                .into_iter()
                .collect(),
            state: doc.select_first(SELECT_STATE).and_then(|e| state(&e.text())),
            tags: doc
                .select("li.kind p.col-xs-8 a")
                .iter()
                .filter_map(|a| tags.get(&a.text()).cloned())
                .collect(),
            rating: rating.map_or(RATING_UNKNOWN, |r| r / 5.0),
            ..manga.clone()
        }
    }

    fn parse_page_chapters(&self, doc: &Document) -> Result<Vec<MangaChapter>> {
        map_chapters(
            &doc.select("div.list-chapter li.row:not(.heading)"),
            true,
            |i, li| {
                let a = li.select_first_or_err("a")?;
                let date = li.select_first("div.col-xs-4").map(|e| e.text());
                Ok(Some(MangaChapter {
                    upload_date: self.parse_date(date.as_deref()),
                    ..self
                        .base
                        .chapter(&a.attr_as_relative_url("href")?, Some(a.text()), i as f32 + 1.0)
                }))
            },
        )
    }

    fn parse_date(&self, date: Option<&str>) -> i64 {
        match date {
            Some(d) if d.to_lowercase().ends_with(" trước") => relative_date(d, UNITS),
            Some(d) if d.contains(':') => english_chapter_date(date, &self.hour_format),
            _ => english_chapter_date(date, &self.date_format),
        }
    }

    /// Address of the JSON chapter list, and the slug the chapter addresses start with.
    fn chapters_url(&self, manga_url: &str) -> (String, String) {
        const SERVICE: &str = "/Comic/Services/ComicService.asmx/ChapterList";
        let last = substring_after_last(manga_url, "/");
        if self.def.config.chapters == Chapters::SlugAndId {
            let (slug, id) = last.rsplit_once('-').unwrap_or((last, last));
            (format!("{SERVICE}?slug={slug}&comicId={id}"), slug.to_owned())
        } else {
            (format!("{SERVICE}?slug={last}"), last.to_owned())
        }
    }

    fn parse_json_chapters(&self, json: &Value, slug: &str) -> Result<Vec<MangaChapter>> {
        let missing = |key: &str| Error::parse(format!("{key} is missing"), slug);
        json.arr("data")
            .ok_or_else(|| missing("data"))?
            .iter()
            .rev()
            .enumerate()
            .map(|(i, item)| {
                let field = |key: &str| item.str_or_null(key).ok_or_else(|| missing(key));
                let mut url = format!("/truyen-tranh/{slug}/{}", field("chapter_slug")?);
                if self.def.config.chapters == Chapters::SlugAndId {
                    url += &format!("/{}", field("chapter_id")?);
                }
                let number = if self.def.config.chapters == Chapters::SlugWithNumber {
                    item.float_or("chapter_num", 0.0)
                } else {
                    i as f32 + 1.0
                };
                Ok(MangaChapter {
                    upload_date: self
                        .json_format
                        .parse_safe(item.str_or_null("updated_at").as_deref()),
                    ..self.base.chapter(&url, item.str_or_null("chapter_name"), number)
                })
            })
            .collect()
    }
}

fn state(text: &str) -> Option<MangaState> {
    if ONGOING.contains(&text) {
        Some(MangaState::Ongoing)
    } else if FINISHED.contains(&text) {
        Some(MangaState::Finished)
    } else {
        None
    }
}

/// `Element.findImageUrl`: any attribute holding a full address, `src` last.
fn image_url(img: Element<'_>) -> Option<String> {
    let mut urls: Vec<(&str, &str)> = img
        .inner()
        .value()
        .attrs()
        .filter(|(_, v)| url::Url::parse(v).is_ok_and(|u| matches!(u.scheme(), "http" | "https")))
        .collect();
    urls.sort_by_key(|(name, _)| *name == "src");
    urls.first().map(|(_, v)| (*v).to_owned())
}

#[async_trait]
impl MangaParser for WpComics {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        const ALL: &[SortOrder] = &[
            SortOrder::Updated,
            SortOrder::Newest,
            SortOrder::Popularity,
            SortOrder::Rating,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
        ];
        if self.def.config.advanced_search {
            ALL
        } else {
            &ALL[..4]
        }
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_multiple_tags_supported: self.def.config.advanced_search,
            is_tags_exclusion_supported: self.def.config.advanced_search,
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
        let url = self.list_url(page, order, filter)?;
        let response = match self.base.web().get(&url).await {
            // The site answers a search without results with 404.
            Err(NetError::NotFound { .. }) if filter.query().is_some() => return Ok(Vec::new()),
            other => other?,
        };
        let tags = self.tags().await?;
        let list = self.parse_list(&Document::from_response(&response), &tags);
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let tags = self.tags().await?;
        if self.def.config.chapters == Chapters::Page {
            let doc = self.base.get_doc(&manga.url).await?;
            return Ok(Manga {
                chapters: Some(self.parse_page_chapters(&doc)?),
                ..self.parse_details(manga, &doc, &tags)
            });
        }
        let (chapters_url, slug) = self.chapters_url(&manga.url);
        let page = async {
            let doc = self.base.get_doc(&manga.url).await?;
            Ok(self.parse_details(manga, &doc, &tags))
        };
        let (details, json) = futures::try_join!(page, self.base.get_json(&chapters_url))?;
        Ok(Manga {
            chapters: Some(self.parse_json_chapters(&json, &slug)?),
            ..details
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.base
            .get_doc(&chapter.url)
            .await?
            .select("div.page-chapter > img, li.blocks-gallery-item img")
            .into_iter()
            .map(|img| {
                let url = img.require_src()?;
                Ok(self.base.page(to_relative_url(&url, &self.domain())))
            })
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        const STATES: [MangaState; 4] = [
            MangaState::Ongoing,
            MangaState::Finished,
            MangaState::Paused,
            MangaState::Abandoned,
        ];
        let states = if self.def.config.advanced_search { 4 } else { 2 };
        Ok(FilterOptions {
            available_tags: self.tags().await?.into_values().collect(),
            available_states: STATES[..states].iter().copied().collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::from_pack;
    use super::*;
    use crate::sites::testing::doc;

    fn parser(name: &str) -> WpComics {
        from_pack(HAND_PACK, name)
    }

    #[test]
    fn list_urls() {
        let url = |name: &str, filter: &MangaListFilter| {
            let url = parser(name).list_url(2, SortOrder::Popularity, filter).unwrap();
            url.split_once(".com").unwrap().1.to_owned()
        };
        let base = &parser("NETTRUYEN").base;
        let genre = MangaListFilter {
            tags: [base.tag("action", "Action")].into(),
            states: [MangaState::Finished].into(),
            ..Default::default()
        };
        assert_eq!(
            url("NETTRUYEN", &genre),
            "/tim-truyen/action?sort=10&status=2&page=2"
        );
        assert_eq!(
            url("NETTRUYEN", &MangaListFilter::search("a b")),
            "/tim-truyen?keyword=a+b&page=2"
        );
        assert_eq!(
            url("NETTRUYENHE", &genre),
            "/tim-kiem-nang-cao/2/?genres=action&notGenres=&sex=All&status=completed&chapter_count=0&sort=views"
        );
        assert_eq!(
            url("NETTRUYENHE", &MangaListFilter::search("a b")),
            "/search/2/?keyword=a+b"
        );
    }

    #[test]
    fn lists_and_details() {
        let p = parser("NETTRUYENVIE");
        let tags = p
            .parse_tags(&doc(
                r#"<div class="dropdown-genres"><select><option value="">All</option><option value="https://site.test/tim-truyen/action">Action</option></select></div>"#,
            ))
            .unwrap();
        assert_eq!(tags.len(), 1);
        let list = p.parse_list(
            &doc(r#"<div class="items"><div class="item"><div class="image"><a href="https://nettruyenvia.com/truyen-tranh/abc"><img src="https://c.test/small.jpg" alt="x" data-original="https://c.test/1.jpg"></a></div>
                <div class="box_tootip"><div class="title">Abc</div><div class="message_main"><p><label>Tình trạng:</label>Đang tiến hành</p><p><label>Thể loại:</label>Action, Other</p></div></div></div>
                <div class="item"></div></div>"#),
            &tags,
        );
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].url.as_str(), list[0].title.as_str()),
            ("/truyen-tranh/abc", "Abc")
        );
        assert_eq!(list[0].id, p.base.uid("abc"));
        assert_eq!(list[0].cover_url.as_deref(), Some("https://c.test/1.jpg"));
        assert_eq!(list[0].state, Some(MangaState::Ongoing));
        assert_eq!(list[0].tags.len(), 1);

        let m = p.parse_details(
            &list[0],
            &doc(r#"<h2 class="other-name">Other</h2><div class="col-info"><li class="status"><p class="name">Tình trạng</p><p>Hoàn thành</p></li></div>
                <li class="author"><p class="col-xs-8">Ann</p></li><li class="kind"><p class="col-xs-8"><a>Action</a></p></li>
                <div class="star"><input value="4"></div><div class="detail-content"><div>Text</div></div>"#),
            &tags,
        );
        assert_eq!(m.state, Some(MangaState::Finished));
        assert_eq!((m.authors[0].as_str(), m.rating), ("Ann", 0.8));
        assert_eq!(m.description.as_deref(), Some("Text"));
        assert_eq!(m.tags.len(), 1);
    }

    #[test]
    fn json_chapters() {
        let json = serde_json::json!({"data": [
            {"chapter_id": 12, "chapter_slug": "chuong-2", "chapter_name": "Chapter 2", "chapter_num": 2.5, "updated_at": "2024-03-05 00:00:00"},
            {"chapter_id": 11, "chapter_slug": "chuong-1", "chapter_name": "Chapter 1", "chapter_num": 1, "updated_at": ""},
        ]});
        let read = |name: &str| {
            let p = parser(name);
            let (url, slug) = p.chapters_url("/truyen-tranh/abc-def-77");
            let last = p.parse_json_chapters(&json, &slug).unwrap().pop().unwrap();
            (url, last.url, last.number, last.upload_date)
        };
        const SERVICE: &str = "/Comic/Services/ComicService.asmx/ChapterList";
        assert_eq!(
            read("NETTRUYEN"),
            (
                format!("{SERVICE}?slug=abc-def&comicId=77"),
                "/truyen-tranh/abc-def/chuong-2/12".into(),
                2.0,
                1_709_596_800_000
            )
        );
        let (url, chapter, number, _) = read("NHATTRUYENVN");
        assert_eq!(url, format!("{SERVICE}?slug=abc-def-77"));
        assert_eq!(
            (chapter.as_str(), number),
            ("/truyen-tranh/abc-def-77/chuong-2", 2.5)
        );
        assert!(
            parser("NETTRUYEN")
                .parse_json_chapters(&serde_json::json!({}), "x")
                .is_err()
        );
    }

    #[test]
    fn chapters_of_the_page() {
        let p = parser("NETTRUYENHE");
        let chapters = p
            .parse_page_chapters(&doc(
                r#"<div class="list-chapter"><ul><li class="row heading"></li><li class="row"><a href="/a/2">C2</a><div class="col-xs-4">2 tháng trước</div></li>
                <li class="row"><a href="/a/1">C1</a><div class="col-xs-4">05/03/24</div></li></ul></div>"#,
            ))
            .unwrap();
        assert_eq!(chapters[0].upload_date, 1_709_596_800_000);
        assert_eq!(chapters[1].number, 2.0);
        let days = (time_ago(0, Unit::Day) - chapters[1].upload_date) / 86_400_000;
        assert!((58..=63).contains(&days), "{days}");
    }
}
