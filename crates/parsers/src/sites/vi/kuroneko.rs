//! Kuro Neko / vi-Hentai. Port of `site/vi/KuroNeko.kt`.

use std::time::Duration;

use crate::sites::prelude::*;
use crate::util::throttle::Throttle;

pub static SOURCE: SourceInfo =
    SourceInfo::new("KURONEKO", "Kuro Neko / vi-Hentai", "vi").content_type(ContentType::Hentai);

const DOMAINS: &[&str] = &["vi-hentai.moe", "vi-hentai.org"];

pub struct KuroNeko {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
    /// Chapters are opened at most once every five seconds.
    chapter_delay: Throttle,
}

impl KuroNeko {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(30),
            date_format: DateFormat::new("yyyy-MM-dd HH:mm:ss", "vi"),
            chapter_delay: Throttle::new(Duration::from_secs(5)),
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
        let status: String = filter
            .states
            .iter()
            .map(|s| match s {
                MangaState::Ongoing => "2,",
                MangaState::Finished => "1,",
                _ => "2,1",
            })
            .collect();
        if let Some(author) = filter.author.as_deref().filter(|a| !a.is_empty()) {
            return format!(
                "{root}/tac-gia/{}?sort={sort}&page={page}&filter[status]={status}",
                author.to_lowercase().replace(' ', "-")
            );
        }
        let mut url = format!("{root}/tim-kiem?sort={sort}");
        if let Some(q) = filter.query() {
            url += &format!("&keyword={}", url_encoded(q));
        }
        if page > 1 {
            url += &format!("&page={page}");
        }
        url += &format!("&filter[status]={status}");
        for (name, tags) in [
            ("accept_genres", &filter.tags),
            ("reject_genres", &filter.tags_exclude),
        ] {
            if !tags.is_empty() {
                let keys: Vec<&str> = tags.iter().map(|t| t.key.as_str()).collect();
                url += &format!("&filter[{name}]={}", keys.join(","));
            }
        }
        url
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.grid div.relative")
            .into_iter()
            .map(|div| {
                let href = div
                    .select_first_or_err("a[href^=\"/truyen/\"]")?
                    .attr("href")
                    .trim();
                let cover = div
                    .select_first("div.cover")
                    .and_then(|e| css_url(e.attr("style")))
                    .map(|url| url.trim_matches(['\'', '"']).to_owned());
                let title = elements_text(&div.select("div.p-2 a.text-ellipsis"));
                Ok(self.base.manga(href, title, cover))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let text = |css: &str| doc.select_first(css).and_then(|e| e.text_or_null());
        let scanlator = text("div.mt-2:contains(Nhóm dịch) span a");
        Ok(Manga {
            alt_titles: doc
                .select_last("div.grow div:contains(Tên khác) span")
                .and_then(|e| e.text_or_null())
                .into_iter()
                .collect(),
            state: match text("div.mt-2:contains(Tình trạng) span.text-blue-500").as_deref() {
                Some("Đang tiến hành") => Some(MangaState::Ongoing),
                Some("Đã hoàn thành") => Some(MangaState::Finished),
                _ => None,
            },
            tags: doc
                .select("div.mt-2:contains(Thể loại) a.bg-gray-500")
                .iter()
                .map(|a| self.base.tag(last_path_segment(a.attr("href")), a.text()))
                .collect(),
            authors: text("div.mt-2:contains(Tác giả) span a").into_iter().collect(),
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
                        scanlator: scanlator.clone(),
                        upload_date: self.date_format.parse_safe(date),
                        // Upstream counts from 0 here.
                        ..self.base.chapter(
                            &a.attr_as_relative_url("href")?,
                            Some(
                                a.select_first("span.text-ellipsis")
                                    .map(|e| e.text())
                                    .unwrap_or_default(),
                            ),
                            i as f32,
                        )
                    }))
                },
            )?),
            ..manga.clone()
        })
    }

    fn parse_tags(&self, doc: &Document) -> OrderedSet<MangaTag> {
        static KEY: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"toggleGenre\('([0-9]+)'\)").expect("regex"));
        doc.select("div.grid.grid-cols-3 label")
            .iter()
            .filter_map(|label| {
                Some(
                    self.base
                        .tag(find_group(&KEY, label.attr("@click"))?, label.text()),
                )
            })
            .collect()
    }
}

#[async_trait]
impl MangaParser for KuroNeko {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Popularity,
            SortOrder::Newest,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_multiple_tags_supported: true,
            is_tags_exclusion_supported: true,
            is_search_with_filters_supported: true,
            is_author_search_supported: true,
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
        self.chapter_delay.wait().await;
        self.base
            .get_doc(&chapter.url)
            .await?
            .select("div.text-center img")
            .into_iter()
            .map(|img| Ok(self.base.page(img.require_src()?)))
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_tags: self.parse_tags(&self.base.get_doc("/tim-kiem").await?),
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
        let p = KuroNeko::new(ctx());
        let filter = MangaListFilter {
            query: Some("a b".into()),
            states: [MangaState::Finished].into(),
            tags: [p.base.tag("1", "x"), p.base.tag("2", "y")].into(),
            ..Default::default()
        };
        assert_eq!(
            p.list_url(2, SortOrder::Newest, &filter),
            "https://vi-hentai.moe/tim-kiem?sort=-created_at&keyword=a+b&page=2&filter[status]=1,&filter[accept_genres]=1,2"
        );
        let author = MangaListFilter {
            author: Some("Some One".into()),
            ..Default::default()
        };
        assert_eq!(
            p.list_url(1, SortOrder::Updated, &author),
            "https://vi-hentai.moe/tac-gia/some-one?sort=-updated_at&page=1&filter[status]="
        );
        let list = p
            .parse_list(&doc(r#"<div class="grid"><div class="relative"><a href="/truyen/a"><div class="cover" style="background-image: url('https://c.test/a.jpg')"></div></a><div class="p-2"><a class="text-ellipsis">A</a></div></div></div>"#))
            .unwrap();
        assert_eq!((list[0].url.as_str(), list[0].title.as_str()), ("/truyen/a", "A"));
        assert_eq!(list[0].cover_url.as_deref(), Some("https://c.test/a.jpg"));
        let m = p
            .parse_details(&list[0], &doc(r#"<div class="mt-2">Tình trạng: <span class="text-blue-500">Đang tiến hành</span></div><div class="mt-2">Nhóm dịch: <span><a>Team</a></span></div>
                <div class="mt-2">Thể loại: <a class="bg-gray-500" href="/the-loai/drama/">Drama</a></div>
                <div class="justify-between"><ul class="overflow-y-auto overflow-x-hidden"><li><a href="/truyen/a/2"><span class="text-ellipsis">Chap 2</span></a><span class="timeago" datetime="2024-03-05 00:00:00"></span></li><li><a href="/truyen/a/1"></a></li></ul></div>"#))
            .unwrap();
        assert_eq!(m.state, Some(MangaState::Ongoing));
        assert_eq!(m.tags[0].key, "drama");
        let c = m.chapters.unwrap();
        assert_eq!((c[0].number, c[1].number), (0.0, 1.0));
        assert_eq!(c[1].scanlator.as_deref(), Some("Team"));
        assert_eq!(c[1].upload_date, 1_709_596_800_000);
        let tags = p.parse_tags(&doc(
            r#"<div class="grid grid-cols-3"><label @click="toggleGenre('17')">Drama</label><label>None</label></div>"#,
        ));
        assert_eq!((tags.len(), tags[0].key.as_str()), (1, "17"));
    }
}
