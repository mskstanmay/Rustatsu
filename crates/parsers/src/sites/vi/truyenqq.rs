//! TruyenQQ (HTML). Port of `site/vi/TruyenQQ.kt`.

use std::time::Duration;

use crate::sites::prelude::*;
use crate::util::throttle::Throttle;

pub static SOURCE: SourceInfo = SourceInfo::new("TRUYENQQ", "TruyenQQ", "vi");

const DOMAINS: &[&str] = &["truyenqqgo.com"];

pub struct TruyenQQ {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
    /// Upstream leaves 5 seconds between chapter requests.
    pages_throttle: Throttle,
}

impl TruyenQQ {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(42),
            date_format: DateFormat::new("dd/MM/yyyy", "en"),
            pages_throttle: Throttle::new(Duration::from_secs(5)),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let root = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            return Ok(format!("{root}/tim-kiem/trang-{page}.html?q={}", url_encoded(q)));
        }
        let keys =
            |tags: &OrderedSet<MangaTag>| tags.iter().map(|t| t.key.as_str()).collect::<Vec<_>>().join(",");
        let country = match one_or_err(&filter.types)? {
            Some(ContentType::Manhua) => "1",
            Some(ContentType::Other) => "2", // Việt Nam
            Some(ContentType::Manhwa) => "3",
            Some(ContentType::Manga) => "4",
            Some(ContentType::Comics) => "5",
            _ => "0",
        };
        let sort = match order {
            SortOrder::Newest => "0",
            SortOrder::NewestAsc => "1",
            SortOrder::UpdatedAsc => "3",
            SortOrder::Popularity => "4",
            SortOrder::PopularityAsc => "5",
            _ => "2",
        };
        let status = match one_or_err(&filter.states)? {
            Some(MangaState::Ongoing) => "0",
            Some(MangaState::Finished) => "1",
            _ => "-1",
        };
        Ok(format!(
            "{root}/tim-kiem-nang-cao/trang-{page}.html?country={country}&sort={sort}&status={status}\
             &category={}&notcategory={}&minchapter=0",
            keys(&filter.tags),
            keys(&filter.tags_exclude)
        ))
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select_first_or_err("#main_homepage")?
            .select("li")
            .into_iter()
            .map(|li| {
                Ok(self.base.manga(
                    &li.select_first_or_err("a")?.attr_as_relative_url("href")?,
                    li.select_first(".book_name")
                        .map(|e| e.text())
                        .unwrap_or_default(),
                    li.select_first("img").and_then(|i| i.src()),
                ))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        Ok(Manga {
            alt_titles: doc
                .select_first("h2.other-name")
                .and_then(|e| e.text_or_null())
                .into_iter()
                .collect(),
            tags: doc
                .select("ul.list01 li")
                .into_iter()
                .map(|li| {
                    // Deviation: upstream reads `href` of the `li`, which has none, so all
                    // tags get an empty key. The link is inside.
                    let href = li.select_first("a").map_or("", |a| a.attr("href"));
                    let key = substring_before_last(substring_after_last(href, "-"), ".");
                    self.base.tag(key, li.text())
                })
                .collect(),
            state: match doc
                .select_first(".status p.col-xs-9")
                .map(|e| e.text())
                .as_deref()
            {
                Some("Đang Cập Nhật") => Some(MangaState::Ongoing),
                Some("Hoàn Thành") => Some(MangaState::Finished),
                _ => None,
            },
            authors: doc
                .select_first("li.author a")
                .map(|e| e.text())
                .into_iter()
                .collect(),
            description: doc.select_first(".story-detail-info").map(|e| e.html()),
            chapters: Some(map_chapters(
                &doc.select("div.list_chapter div.works-chapter-item"),
                true,
                |i, div| {
                    let a = div.select_first_or_err("a")?;
                    let date = div.select_first(".time-chap").map(|e| e.text());
                    Ok(Some(MangaChapter {
                        upload_date: self.date_format.parse_safe(date.as_deref()),
                        ..self
                            .base
                            .chapter(&a.attr_as_relative_url("href")?, Some(a.text()), i as f32 + 1.0)
                    }))
                },
            )?),
            ..manga.clone()
        })
    }
}

#[async_trait]
impl MangaParser for TruyenQQ {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::UpdatedAsc,
            SortOrder::Popularity,
            SortOrder::PopularityAsc,
            SortOrder::Newest,
            SortOrder::NewestAsc,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
            is_tags_exclusion_supported: true,
            is_search_supported: true,
            ..FilterCapabilities::default()
        }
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
        self.pages_throttle.wait().await;
        let domain = self.domain();
        let doc = self.base.get_doc(&chapter.url).await?;
        doc.select_first_or_err(".chapter_content")?
            .select("div.page-chapter")
            .into_iter()
            .map(|div| {
                let src = div.select_first_or_err("img")?.require_src()?;
                Ok(self.base.page(to_relative_url(&src, &domain)))
            })
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/tim-kiem-nang-cao.html").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select(".advsearch-form div.genre-item")
                .into_iter()
                .map(|e| {
                    Ok(self
                        .base
                        .tag(e.select_first_or_err("span")?.attr("data-id"), e.text()))
                })
                .collect::<Result<_>>()?,
            available_states: [MangaState::Ongoing, MangaState::Finished].into(),
            available_content_types: [
                ContentType::Manga,
                ContentType::Manhwa,
                ContentType::Manhua,
                ContentType::Comics,
                ContentType::Other,
            ]
            .into(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn list_and_details() {
        let p = TruyenQQ::new(ctx());
        let list = p
            .parse_list(&doc(
                r#"<div id="main_homepage"><ul><li><a href="/truyen-tranh/a-1"><img src="/a.jpg"></a><div class="book_name">A</div></li></ul></div>"#,
            ))
            .unwrap();
        assert_eq!(list[0].title, "A");
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<ul class="list01"><li><a href="/the-loai/action-26.html">Action</a></li></ul>
                <li class="status"><p class="col-xs-9">Đang Cập Nhật</p></li><div class="list_chapter">
                <div class="works-chapter-item"><a href="/truyen-tranh/a-1-chap-2.html">Chương 2</a><div class="time-chap">02/01/2024</div></div>
                <div class="works-chapter-item"><a href="/truyen-tranh/a-1-chap-1.html">Chương 1</a></div></div>"#),
            )
            .unwrap();
        assert_eq!(m.tags[0].key, "26");
        assert_eq!(m.state, Some(MangaState::Ongoing));
        let c = m.chapters.unwrap();
        assert_eq!(c[1].title.as_deref(), Some("Chương 2"));
        assert!(c[1].upload_date > 0);
        let url = p
            .list_url(3, SortOrder::Popularity, &MangaListFilter::default())
            .unwrap();
        assert!(
            url.ends_with("/trang-3.html?country=0&sort=4&status=-1&category=&notcategory=&minchapter=0")
        );
    }
}
