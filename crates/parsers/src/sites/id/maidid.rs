//! MaidId and ShiroDoujin. Port of `site/zmanga/ZMangaParser.kt`, `zmanga/id/MaidId.kt` and
//! `zmanga/id/ShiroDoujin.kt`, the ZManga sources that were not dead in December 2026. The
//! two subclasses are identical. Some of MaidId's scans are password-protected.

use crate::sites::prelude::*;
use crate::util::date::english_chapter_date;

pub static SOURCE: SourceInfo = SourceInfo::new("MAID_ID", "MaidId", "id");

pub static SHIRO_DOUJIN: SourceInfo =
    SourceInfo::new("SHIRO_DOUJIN", "ShiroDoujin", "id").content_type(ContentType::Hentai);

const DOMAINS: &[&str] = &["www.maid.my.id"];

const TYPES: &[(ContentType, &str)] = &[
    (ContentType::Manga, "Manga"),
    (ContentType::Manhwa, "Manhwa"),
    (ContentType::Manhua, "Manhua"),
    (ContentType::OneShot, "One-shot"),
    (ContentType::Doujinshi, "Doujinshi"),
];

pub struct MaidId {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl MaidId {
    pub fn new(ctx: ParserContext) -> Self {
        Self::with(ParserBase::new(ctx, &SOURCE, DOMAINS))
    }

    pub fn shiro_doujin(ctx: ParserContext) -> Self {
        Self::with(ParserBase::new(ctx, &SHIRO_DOUJIN, &["shirodoujin.com"]))
    }

    fn with(base: ParserBase) -> Self {
        Self {
            base,
            paged: PagedState::new(16),
            date_format: DateFormat::new("MMMM d, yyyy", "id"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let mut url = format!("https://{}/advanced-search/", self.domain());
        if page > 1 {
            url += &format!("page/{page}/");
        }
        url += "?order=";
        url += match order {
            SortOrder::Popularity => "popular",
            SortOrder::Alphabetical => "title",
            SortOrder::AlphabeticalDesc => "titlereverse",
            SortOrder::Newest => "latest",
            SortOrder::Rating => "rating",
            _ => "update",
        };
        if let Some(q) = &filter.query {
            url += &format!("&title={}", url_encoded(q));
        }
        if filter.year != 0 {
            url += &format!("&yearx={}", filter.year);
        }
        if let Some(kind) = one_or_err(&filter.types)? {
            let name = TYPES.iter().find(|(t, _)| t == kind).map_or("", |(_, n)| n);
            url += &format!("&type={name}");
        }
        for tag in &filter.tags {
            url += &format!("&genre%5B%5D={}", tag.key);
        }
        if let Some(state) = one_or_err(&filter.states)? {
            url += "&status=";
            url += match state {
                MangaState::Ongoing => "ongoing",
                MangaState::Finished => "completed",
                _ => "",
            };
        }
        Ok(url)
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.flexbox2-item")
            .into_iter()
            .map(|div| {
                let rating = div.select_first("div.info div.score").map(|e| e.own_text());
                Ok(Manga {
                    rating: rating
                        .and_then(|r| r.trim().parse::<f32>().ok())
                        .map_or(RATING_UNKNOWN, |r| r / 10.0),
                    // Upstream gives every title the tags of the whole page.
                    tags: div
                        .select("div.genres a")
                        .iter()
                        .map(|a| self.base.tag(a.attr("class"), to_title_case(&a.text())))
                        .collect(),
                    ..self.base.manga(
                        &div.select_first_or_err("a")?.attr_as_relative_url("href")?,
                        div.select_first_or_err("div.flexbox2-title span:not(.studio)")?
                            .text(),
                        div.select_first("img").and_then(|i| i.src()),
                    )
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let text = |css: &str| doc.select_first(css).and_then(|e| e.text_or_null());
        Ok(Manga {
            tags: doc
                .select("div.series-genres a")
                .iter()
                .map(|a| {
                    self.base.tag(
                        last_path_segment(a.attr("href")),
                        to_title_case(&a.text()).replace(',', ""),
                    )
                })
                .collect(),
            description: Some(doc.select_first_or_err("div.series-synops")?.html()),
            alt_titles: text("div.series-infolist li:contains(Alt) span")
                .into_iter()
                .collect(),
            authors: text("div.series-infolist li:contains(Author) span")
                .into_iter()
                .collect(),
            state: match text("span.status").as_deref() {
                Some("On Going" | "Ongoing") => Some(MangaState::Ongoing),
                Some("Completed") => Some(MangaState::Finished),
                _ => None,
            },
            content_rating: if doc.element_by_id("adt-warning").is_some() {
                Some(ContentRating::Adult)
            } else {
                manga.content_rating
            },
            chapters: Some(map_chapters(
                &doc.select("ul.series-chapterlist li"),
                true,
                |i, li| {
                    let date = li.select_first("span.date").map(|e| e.text());
                    Ok(Some(MangaChapter {
                        upload_date: english_chapter_date(date.as_deref(), &self.date_format),
                        ..self.base.chapter(
                            &li.select_first_or_err("a")?.attr_as_relative_url("href")?,
                            None,
                            i as f32 + 1.0,
                        )
                    }))
                },
            )?),
            ..manga.clone()
        })
    }
}

#[async_trait]
impl MangaParser for MaidId {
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
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
            is_search_supported: true,
            is_search_with_filters_supported: true,
            is_year_supported: true,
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
        let list = self.parse_list(&self.base.get_doc(&self.list_url(page, order, filter)?).await?)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.base
            .get_doc(&chapter.url)
            .await?
            .select("div.reader-area img")
            .into_iter()
            .map(|img| {
                let url = img.require_src()?;
                Ok(self.base.page(to_relative_url(&url, &self.domain())))
            })
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/advanced-search/").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("tr.gnrx div.custom-control")
                .into_iter()
                .map(|e| {
                    let key = e.select_first_or_err("input")?.attr("value");
                    Ok(self.base.tag(key, e.select_first_or_err("label")?.text()))
                })
                .collect::<Result<_>>()?,
            available_states: [MangaState::Ongoing, MangaState::Finished].into(),
            available_content_types: TYPES.iter().map(|(t, _)| *t).collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn shiro_doujin_is_adult() {
        let p = MaidId::shiro_doujin(ctx());
        let list = p
            .parse_list(&doc(r#"<div class="flexbox2-item"><a href="/manga/a/"></a><div class="flexbox2-title"><span>A</span></div></div>"#))
            .unwrap();
        assert_eq!(list[0].content_rating, Some(ContentRating::Adult));
        assert_eq!(list[0].public_url, "https://shirodoujin.com/manga/a/");
    }

    #[test]
    fn list_and_details() {
        let p = MaidId::new(ctx());
        let list = p
            .parse_list(&doc(r#"<div class="flexbox2-item"><a href="/manga/a/"><img src="/a.jpg"></a><div class="flexbox2-title"><span>A</span><span class="studio">S</span></div>
                <div class="info"><div class="score">7.5</div></div><div class="genres"><a class="x">x</a></div></div>"#))
            .unwrap();
        assert_eq!((list[0].rating, list[0].tags.len()), (0.75, 1));
        let m = p
            .parse_details(&list[0], &doc(r#"<div class="series-synops">Text</div><span class="status">Ongoing</span><div id="adt-warning"></div>
                <ul class="series-chapterlist"><li><a href="/a-2/"></a><span class="date">Maret 5, 2024</span></li><li><a href="/a-1/"></a></li></ul>"#))
            .unwrap();
        assert_eq!(m.content_rating, Some(ContentRating::Adult));
        assert_eq!(m.chapters.unwrap()[1].upload_date, 1_709_596_800_000);
    }
}
