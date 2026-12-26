//! Weloma. Port of `site/fmreader/FmreaderParser.kt` and `fmreader/ja/Weloma.kt`; it is the
//! only Fmreader source that still answered in December 2026.
//!
//! Upstream fails on the reader, which now hides the image addresses in `data-img`, and its
//! covers and genres are wrong since the site shortened its links.

use crate::sites::prelude::*;
use crate::util::crypto::base64_decode;
use crate::util::date::english_chapter_date;

pub static SOURCE: SourceInfo = SourceInfo::new("WELOMA", "Weloma", "ja");

const DOMAINS: &[&str] = &["weloma.art"];
const GENRE_LINK: &str = "a[data-title^=\"Genre \"]";

pub struct Weloma {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl Weloma {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(20),
            date_format: DateFormat::new("MMMM d, yyyy", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let keys = |tags: &OrderedSet<MangaTag>| {
            let keys: Vec<String> = tags.iter().map(|t| url_encoded(&t.key)).collect();
            keys.join(",")
        };
        let sort = match order {
            SortOrder::Popularity => "views&sort_type=DESC",
            SortOrder::PopularityAsc => "views&sort_type=ASC",
            SortOrder::UpdatedAsc => "last_update&sort_type=ASC",
            SortOrder::Alphabetical => "name&sort_type=ASC",
            SortOrder::AlphabeticalDesc => "name&sort_type=DESC",
            _ => "last_update&sort_type=DESC",
        };
        let status = match one_or_err(&filter.states)? {
            Some(MangaState::Ongoing) => "2",
            Some(MangaState::Finished) => "1",
            Some(MangaState::Abandoned) => "3",
            _ => "",
        };
        let name = filter
            .query()
            .map(|q| format!("&name={}", url_encoded(q)))
            .unwrap_or_default();
        Ok(format!(
            "/manga-list.html?page={page}{name}&genre={}&ungenre={}&sort={sort}&m_status={status}",
            keys(&filter.tags),
            keys(&filter.tags_exclude)
        ))
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.thumb-item-flow")
            .into_iter()
            .map(|div| {
                let a = div.select_first_or_err("div.series-title a")?;
                let cover = div.select_first("div.img-in-ratio").and_then(|e| {
                    let url = e.attr_or_null("data-bg").or_else(|| {
                        // Upstream keeps the quotes around the address.
                        Some(css_url(e.attr("style"))?.trim_matches(['\'', '"']).to_owned())
                    })?;
                    Some(self.base.absolute_url(&url))
                });
                Ok(Manga {
                    // `?imgmax=100` asks for a small preview.
                    large_cover_url: cover.as_deref().map(|c| substring_before(c, "?").to_owned()),
                    ..self.base.manga(&a.attr_as_relative_url("href")?, a.text(), cover)
                })
            })
            .collect()
    }

    /// Genres are searched by name (upstream took it from links that are gone).
    fn genre(&self, a: &Element) -> MangaTag {
        let name = a.text();
        self.base.tag(name.clone(), to_title_case(&name))
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let state = doc
            .select_first("ul.manga-info li:contains(Status) a")
            .map(|a| a.text().to_lowercase());
        let alt = doc
            .select_first("ul.manga-info li:contains(Other names)")
            .map(|li| li.text().replace("Other names", ""));
        let chapters = map_chapters(&doc.select("ul.list-chapters a"), true, |i, a| {
            let date = a.select_first("div.chapter-time").map(|e| e.text());
            Ok(Some(MangaChapter {
                upload_date: english_chapter_date(date.as_deref().map(str::trim), &self.date_format),
                ..self.base.chapter(
                    &a.attr_as_relative_url("href")?,
                    Some(a.select_first_or_err("div.chapter-name")?.text()),
                    i as f32 + 1.0,
                )
            }))
        })?;
        Ok(Manga {
            tags: doc
                .select("ul.manga-info li:contains(Genre(s)) a")
                .iter()
                .map(|a| self.genre(a))
                .collect(),
            description: doc.select_first("div.summary-content").map(|e| e.html()),
            // Upstream leaves the colon in and does not split the names.
            alt_titles: alt
                .iter()
                .flat_map(|names| names.trim_start_matches(':').split(','))
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect(),
            authors: doc
                .select_first("ul.manga-info li:contains(Author(s)) a")
                .and_then(|a| a.text_or_null())
                .into_iter()
                .collect(),
            state: match state.as_deref() {
                Some("on going" | "incomplete" | "en curso") => Some(MangaState::Ongoing),
                Some("completed" | "completado") => Some(MangaState::Finished),
                Some("canceled" | "cancelled" | "drop") => Some(MangaState::Abandoned),
                _ => None,
            },
            chapters: Some(chapters),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        doc.select("div.chapter-content img.chapter-img, #chapter-images img.chapter-img")
            .into_iter()
            .map(|img| {
                let url = match img.attr_or_null("data-img") {
                    Some(encoded) => String::from_utf8_lossy(&base64_decode(encoded.trim())?).into_owned(),
                    None => img.require_src()?,
                };
                Ok(self.base.page(to_relative_url(&url, &self.domain())))
            })
            .collect()
    }
}

#[async_trait]
impl MangaParser for Weloma {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::UpdatedAsc,
            SortOrder::Popularity,
            SortOrder::PopularityAsc,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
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
        self.parse_pages(&self.base.get_doc(&chapter.url).await?)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/manga-list.html").await?;
        Ok(FilterOptions {
            available_tags: doc.select(GENRE_LINK).iter().map(|a| self.genre(a)).collect(),
            available_states: [MangaState::Ongoing, MangaState::Finished, MangaState::Abandoned]
                .into_iter()
                .collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn list_details_and_pages() {
        let p = Weloma::new(ctx());
        let list = p
            .parse_list(&doc(
                r#"<div class="thumb-item-flow"><div class="content img-in-ratio" style="background-image: url('https://i.test/a.jpg?imgmax=100'); background-size: cover"></div>
                <div class="thumb_attr series-title"><a href="/m/0P60K" title="A">A</a></div></div>"#,
            ))
            .unwrap();
        assert_eq!(list[0].url, "/m/0P60K");
        assert_eq!(
            list[0].cover_url.as_deref(),
            Some("https://i.test/a.jpg?imgmax=100")
        );
        assert_eq!(list[0].large_cover_url.as_deref(), Some("https://i.test/a.jpg"));
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<ul class="manga-info"><li><b> Other names</b>: B, C</li><li><b> Author(s)</b>: <a>X</a></li>
                <li><b> Genre(s)</b>: <a href="/l/0zkHB">Sci-fi</a></li><li><b> Status</b>: <a>On going</a></li></ul>
                <div class="summary-content"><p>D</p></div>
                <ul class="list-chapters"><a href="/c/2"><li><div class="chapter-name">Chapter 2</div><div class="chapter-time">6 hours ago </div></li></a>
                <a href="/c/1"><li><div class="chapter-name">Chapter 1</div></li></a></ul>"#),
            )
            .unwrap();
        assert_eq!((m.alt_titles.len(), m.state), (2, Some(MangaState::Ongoing)));
        assert_eq!(m.tags[0].key, "Sci-fi");
        let c = m.chapters.unwrap();
        assert_eq!((c[1].url.as_str(), c[1].number), ("/c/2", 2.0));
        assert!((c[1].upload_date - time_ago(6, Unit::Hour)).abs() < 5000);
        let pages = p
            .parse_pages(&doc(
                r#"<div class="chapter-content"><div id="chapter-images"><img class="chapter-img lazyload" src="data:image/gif;base64,R0" data-img="aHR0cHM6Ly9jLzEuanBn"></div></div>"#,
            ))
            .unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].url, "https://c/1.jpg");
    }
}
