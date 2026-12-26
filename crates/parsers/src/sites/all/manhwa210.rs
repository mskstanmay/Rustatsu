//! Manhwa210. Port of `site/all/Manhwa210.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo =
    SourceInfo::new("MANHWA210", "Manhwa210", "").content_type(ContentType::Manhwa);

const DOMAINS: &[&str] = &["manhwa210.com"];

pub struct Manhwa210 {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl Manhwa210 {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(60),
            date_format: DateFormat::new("yyyy-MM-dd HH:mm:ss", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> String {
        let root = format!("https://{}", self.domain());
        let sort = match order {
            SortOrder::Popularity => "-views",
            SortOrder::Newest => "-created_at",
            SortOrder::Alphabetical => "name",
            SortOrder::AlphabeticalDesc => "-name",
            _ => "-updated_at",
        };
        let mut url = if let Some(q) = filter.query() {
            format!(
                "{root}/search?filter[name]={}&page={page}&sort={sort}",
                url_encoded(q)
            )
        } else if let Some(tag) = filter.tags.first() {
            format!("{root}/genre/{}?page={page}&sort={sort}", tag.key)
        } else {
            format!("{root}/list?sort={sort}&page={page}")
        };
        if !filter.states.is_empty() {
            url += "&filter[status]=";
            for state in &filter.states {
                url += match state {
                    MangaState::Ongoing => "2,",
                    MangaState::Finished => "1,",
                    _ => "1,2",
                };
            }
        }
        url
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.grid div.relative")
            .into_iter()
            .map(|div| {
                let href = div.select_first_or_err("a[href^=\"/manga/\"]")?.attr("href");
                let cover = div
                    .select_first("div.cover")
                    .map(|e| substring_before(substring_after(e.attr("style"), "url('"), "')").to_owned());
                Ok(Manga {
                    content_rating: Some(ContentRating::Adult),
                    ..self
                        .base
                        .manga(href, elements_text(&div.select("div.p-2 a.text-ellipsis")), cover)
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let state = doc
            .select_first("div.mt-2:contains(Status) span.text-blue-500")
            .map(|e| e.text());
        Ok(Manga {
            alt_titles: doc
                .select_last("div.grow div:contains(Alt name) span")
                .and_then(|e| e.text_or_null())
                .into_iter()
                .collect(),
            state: match state.as_deref() {
                Some("Ongoing") => Some(MangaState::Ongoing),
                Some("Completed") => Some(MangaState::Finished),
                _ => None,
            },
            tags: doc
                .select("div.mt-2:contains(Genres) a.bg-gray-500")
                .iter()
                .map(|a| self.base.tag(last_path_segment(a.attr("href")), a.text()))
                .collect(),
            authors: doc
                .select_first("div.mt-2:contains(Artist) span a")
                .and_then(|e| e.text_or_null())
                .into_iter()
                .collect(),
            description: doc
                .select_first("meta[name=description]")
                .and_then(|e| e.attr_or_null("content")),
            chapters: Some(map_chapters(
                &doc.select("div.justify-between ul.overflow-y-auto.overflow-x-hidden a"),
                true,
                |i, a| {
                    let date = a
                        .parent()
                        .and_then(|p| p.select_first("span.timeago"))
                        .map(|e| e.attr("datetime"));
                    Ok(Some(MangaChapter {
                        upload_date: self.date_format.parse_safe(date),
                        ..self.base.chapter(
                            &a.attr_as_relative_url("href")?,
                            Some(
                                a.select_first("span.text-ellipsis")
                                    .map(|e| e.text())
                                    .unwrap_or_default(),
                            ),
                            i as f32, // upstream counts from zero
                        )
                    }))
                },
            )?),
            ..manga.clone()
        })
    }
}

#[async_trait]
impl MangaParser for Manhwa210 {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Newest,
            SortOrder::Popularity,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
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
        self.base
            .get_doc(&chapter.url)
            .await?
            .select("div.text-center img.lazy")
            .into_iter()
            .map(|img| Ok(self.base.page(img.require_src()?)))
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("ul.grid.grid-cols-2 a")
                .iter()
                .map(|a| self.base.tag(last_path_segment(a.attr("href")), a.text()))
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
    fn list_and_details() {
        let p = Manhwa210::new(ctx());
        let list = p
            .parse_list(&doc(r#"<div class="grid"><div class="relative"><a href="/manga/a"><div class="cover" style="background-image: url('https://c/1.jpg')"></div></a><div class="p-2"><a class="text-ellipsis">A</a></div></div></div>"#))
            .unwrap();
        assert_eq!(
            (list[0].title.as_str(), list[0].cover_url.as_deref()),
            ("A", Some("https://c/1.jpg"))
        );
        let m = p
            .parse_details(&list[0], &doc(r#"<div class="mt-2">Status <span class="text-blue-500">Completed</span></div>
                <div class="justify-between"><ul class="overflow-y-auto overflow-x-hidden"><li><a href="/manga/a/2"><span class="text-ellipsis">2</span></a><span class="timeago" datetime="2024-01-05 00:00:00"></span></li>
                <li><a href="/manga/a/1"><span class="text-ellipsis">1</span></a></li></ul></div>"#))
            .unwrap();
        assert_eq!(m.state, Some(MangaState::Finished));
        let c = m.chapters.unwrap();
        assert_eq!((c[1].number, c[1].upload_date), (1.0, 1_704_412_800_000));
    }
}
