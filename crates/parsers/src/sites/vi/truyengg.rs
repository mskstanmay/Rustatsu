//! FoxTruyen (formerly TruyenGG). Port of `site/vi/TruyenGG.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("TRUYENGG", "FoxTruyen", "vi");

const DOMAINS: &[&str] = &["foxtruyen.com"];

pub struct TruyenGG {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl TruyenGG {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(42),
            date_format: DateFormat::new("dd/MM/yyyy", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let root = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            return Ok(format!("{root}/tim-kiem/trang-{page}.html?q={}", url_encoded(q)));
        }
        let keys =
            |tags: &OrderedSet<MangaTag>| tags.iter().map(|t| t.key.as_str()).collect::<Vec<_>>().join(",");
        let country = one_or_err(&filter.types)?.map_or(0, |t| match t {
            ContentType::Manhua => 1,
            ContentType::Manhwa => 2,
            ContentType::Manga => 3,
            ContentType::Other => 4, // Vietnam
            ContentType::Comics => 5,
            _ => 0,
        });
        let status = one_or_err(&filter.states)?.map_or(-1, |s| match s {
            MangaState::Ongoing => 0,
            MangaState::Finished => 1,
            _ => -1,
        });
        let sort = match order {
            SortOrder::Newest => 0,
            SortOrder::NewestAsc => 1,
            SortOrder::UpdatedAsc => 3,
            SortOrder::Popularity => 4,
            SortOrder::PopularityAsc => 5,
            _ => 2,
        };
        Ok(format!(
            "{root}/tim-kiem-nang-cao/trang-{page}.html?country={country}&status={status}&category={}&notcategory={}&minchapter=0&sort={sort}",
            keys(&filter.tags),
            keys(&filter.tags_exclude),
        ))
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select(".list_item_home .item_home")
            .into_iter()
            .map(|div| {
                Ok(self.base.manga(
                    &div.select_first_or_err("a.book_name")?
                        .attr_as_relative_url("href")?,
                    elements_text(&div.select("a.book_name")),
                    div.select_first(".image-cover img")
                        .and_then(|i| i.attr_as_absolute_url_or_null("data-src")),
                ))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let authors: Vec<String> = doc
            .select("p:contains(Tác Giả) + p")
            .iter()
            .map(Element::text)
            .collect();
        Ok(Manga {
            alt_titles: doc
                .select_first("h2.other-name")
                .and_then(|e| e.text_or_null())
                .into_iter()
                .collect(),
            authors: non_empty(Some(authors.join(", "))).into_iter().collect(),
            tags: doc
                .select("a.clblue")
                .iter()
                .map(|a| {
                    let key = substring_before_last(substring_after_last(a.attr("href"), "-"), ".");
                    self.base.tag(key, to_title_case(&a.text()))
                })
                .collect(),
            description: Some(elements_text(&doc.select("div.story-detail-info"))),
            state: match elements_text(&doc.select("p:contains(Trạng Thái) + p")).as_str() {
                "Đang Cập Nhật" => Some(MangaState::Ongoing),
                "Hoàn Thành" => Some(MangaState::Finished),
                _ => None,
            },
            chapters: Some(map_chapters(
                &doc.select("ul.list_chap > li.item_chap"),
                true,
                |i, li| {
                    let a = li.select_first_or_err("a")?;
                    let date = elements_text(&li.select("span.cl99"));
                    Ok(Some(MangaChapter {
                        upload_date: self.date_format.parse_safe(Some(&date)),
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
impl MangaParser for TruyenGG {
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
        self.base
            .get_doc(&chapter.url)
            .await?
            .select(".content_detail img")
            .into_iter()
            .map(|img| Ok(self.base.page(img.require_src()?)))
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/tim-kiem-nang-cao.html").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select(".advsearch-form div.genre-item")
                .into_iter()
                .map(|e| {
                    let key = e.select_first_or_err("span")?.attr("data-id");
                    Ok(self.base.tag(key, to_title_case(&e.text())))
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
        let p = TruyenGG::new(ctx());
        let filter = MangaListFilter {
            types: [ContentType::Manhwa].into(),
            tags_exclude: [p.base.tag("9", "x")].into(),
            ..Default::default()
        };
        assert_eq!(
            p.list_url(1, SortOrder::Popularity, &filter).unwrap(),
            "https://foxtruyen.com/tim-kiem-nang-cao/trang-1.html?country=2&status=-1&category=&notcategory=9&minchapter=0&sort=4"
        );
        let list = p
            .parse_list(&doc(r#"<div class="list_item_home"><div class="item_home"><div class="image-cover"><img data-src="/a.jpg"></div><a class="book_name" href="/truyen-tranh/a-1.html">A</a></div></div>"#))
            .unwrap();
        assert_eq!(
            (list[0].url.as_str(), list[0].title.as_str()),
            ("/truyen-tranh/a-1.html", "A")
        );
        let m = p
            .parse_details(&list[0], &doc(r#"<p>Tác Giả</p><p>Ann</p><p>Trạng Thái</p><p>Hoàn Thành</p><a class="clblue" href="/the-loai/hanh-dong-26.html">hành động</a>
                <ul class="list_chap"><li class="item_chap"><a href="/a-2.html">Chương 2</a><span class="cl99">05/03/2024</span></li><li class="item_chap"><a href="/a-1.html">Chương 1</a></li></ul>"#))
            .unwrap();
        assert_eq!(
            (m.state, m.authors[0].as_str()),
            (Some(MangaState::Finished), "Ann")
        );
        assert_eq!(
            (m.tags[0].key.as_str(), m.tags[0].title.as_str()),
            ("26", "Hành động")
        );
        let c = m.chapters.unwrap();
        assert_eq!((c[1].number, c[1].upload_date), (2.0, 1_709_596_800_000));
    }
}
