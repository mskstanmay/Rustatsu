//! SayHentai (HTML). Port of `site/vi/SayHentai.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo =
    SourceInfo::new("SAYHENTAI", "SayHentai", "vi").content_type(ContentType::Hentai);

const DOMAINS: &[&str] = &["sayhentaii.art"];

const UNITS: &[(&[&str], Unit)] = &[
    (&["giây trước"], Unit::Second),
    (&["phút trước"], Unit::Minute),
    (&["giờ trước"], Unit::Hour),
    (&["ngày trước"], Unit::Day),
    (&["tuần trước"], Unit::Week),
    (&["tháng trước"], Unit::Month),
    (&["năm trước"], Unit::Year),
];

pub struct SayHentai {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl SayHentai {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(20),
            date_format: DateFormat::new("dd/MM/yyyy", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> String {
        let root = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            return format!("{root}/search?s={}&page={page}", url_encoded(q));
        }
        match filter.tags.first() {
            Some(tag) => {
                let sort = match order {
                    SortOrder::Popularity => "views",
                    SortOrder::Alphabetical => "alphabet",
                    SortOrder::Rating => "rating",
                    _ => "latest",
                };
                format!("{root}/genre/{}/?page={page}&m_orderby={sort}", tag.key)
            }
            None => format!("{root}/?page={page}"),
        }
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select(".page-item-detail")
            .into_iter()
            .filter_map(|el| Some((el, el.select_first(".item-summary a")?)))
            .map(|(el, a)| {
                Ok(self.base.manga(
                    &a.attr_as_relative_url("href")?,
                    a.text(),
                    el.select_first(".item-thumb img").and_then(|i| i.src()),
                ))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let text = |css: &str| doc.select_first(css).and_then(|e| e.text_or_null());
        Ok(Manga {
            alt_titles: text("h2.other-name").into_iter().collect(),
            authors: text("div.summary-heading:contains(Tác giả) + div.summary-content")
                .into_iter()
                .collect(),
            tags: doc
                .select("div.genres-content a[rel=tag]")
                .iter()
                .map(|a| {
                    self.base.tag(
                        substring_after_last(a.attr("href"), "/"),
                        to_title_case(&a.text()),
                    )
                })
                .collect(),
            description: doc.select_first("div.summary__content").map(|e| e.html()),
            state: match text("div.summary-heading:contains(Trạng thái) + div.summary-content")
                .map(|s| s.to_lowercase())
                .as_deref()
            {
                Some("đang ra") => Some(MangaState::Ongoing),
                Some("hoàn thành") => Some(MangaState::Finished),
                _ => None,
            },
            chapters: Some(map_chapters(
                &doc.select("li.wp-manga-chapter"),
                true,
                |i, li| {
                    let Some(a) = li.select_first("a") else {
                        return Ok(None);
                    };
                    let date = li
                        .select_first("span.chapter-release-date")
                        .map(|e| e.text())
                        .unwrap_or_default();
                    Ok(Some(MangaChapter {
                        upload_date: if date.contains(" trước") {
                            relative_date(&date, UNITS)
                        } else {
                            self.date_format.parse_safe(Some(&date))
                        },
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
impl MangaParser for SayHentai {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Popularity,
            SortOrder::Alphabetical,
            SortOrder::Rating,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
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
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let list = self.parse_list(&self.base.get_doc(&self.list_url(page, order, filter)).await?)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        Ok(self
            .base
            .get_doc(&chapter.url)
            .await?
            .root()
            .select_or_err("div.page-break img")?
            .into_iter()
            .map(|i| self.base.page(i.src().unwrap_or_default()))
            .collect())
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/genre").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("ul.page-genres li a")
                .iter()
                .map(|a| {
                    self.base.tag(
                        substring_after_last(a.attr("href"), "/"),
                        to_title_case(&a.own_text()),
                    )
                })
                .collect(),
            available_states: [MangaState::Ongoing, MangaState::Finished].into(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn details() {
        let p = SayHentai::new(ctx());
        let m = p
            .parse_details(
                &p.base.manga_stub("/truyen/a"),
                &doc(r#"<div class="post-content_item"><div class="summary-heading">Trạng thái</div><div class="summary-content">Đang ra</div></div>
                <ul><li class="wp-manga-chapter"><a href="/truyen/a/2">Chap 2</a><span class="chapter-release-date">3 giờ trước</span></li>
                <li class="wp-manga-chapter"><a href="/truyen/a/1">Chap 1</a><span class="chapter-release-date">01/02/2024</span></li></ul>"#),
            )
            .unwrap();
        assert_eq!(m.state, Some(MangaState::Ongoing));
        let c = m.chapters.unwrap();
        assert!(c[0].upload_date > 0 && c[1].upload_date > c[0].upload_date);
        assert_eq!(c[1].url, "/truyen/a/2");
    }
}
