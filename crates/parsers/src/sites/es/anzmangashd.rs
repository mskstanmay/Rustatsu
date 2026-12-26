//! AnzMangasHD and ReadComicsOnline. Port of `site/mmrcms/MmrcmsParser.kt`,
//! `mmrcms/es/AnzMangasHd.kt` and `mmrcms/en/ReadComicsOnline.kt`, the Mmrcms sources that
//! were not dead in December 2026.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("ANZMANGASHD", "AnzMangasHd", "es");

pub static READCOMICSONLINE: SourceInfo =
    SourceInfo::new("READCOMICSONLINE", "ReadComicsOnline.ru", "en").content_type(ContentType::Comics);

const DOMAINS: &[&str] = &["www.anzmangashd.com"];

/// The `select*` overrides of a subclass.
struct Labels {
    state: &'static str,
    tags: &'static str,
    authors: &'static str,
    alt_titles: &'static str,
}

const SPANISH: Labels = Labels {
    state: "dl.dl-horizontal dt:contains(Estado)",
    tags: "dt:contains(Categorías)",
    authors: "dt:contains(Autor(es))",
    alt_titles: "dt:contains(Otros nombres)",
};

/// ReadComicsOnline keeps the base class's French labels for the last two.
const ENGLISH: Labels = Labels {
    state: "dl.dl-horizontal dt:contains(Status)",
    tags: "dt:contains(Categories)",
    authors: "dt:contains(Auteur(s))",
    alt_titles: "dt:contains(Autres noms)",
};

const ONGOING: &[&str] = &["On Going", "Ongoing", "En curso"];
const FINISHED: &[&str] = &["Completed", "Completo", "Complete"];

pub struct AnzMangasHd {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
    labels: &'static Labels,
}

impl AnzMangasHd {
    pub fn new(ctx: ParserContext) -> Self {
        Self::with(ParserBase::new(ctx, &SOURCE, DOMAINS), &SPANISH)
    }

    pub fn read_comics_online(ctx: ParserContext) -> Self {
        Self::with(
            ParserBase::new(ctx, &READCOMICSONLINE, &["readcomicsonline.ru"]),
            &ENGLISH,
        )
    }

    fn with(base: ParserBase, labels: &'static Labels) -> Self {
        Self {
            base,
            labels,
            paged: PagedState::new(20),
            date_format: DateFormat::new("dd MMM. yyyy", "en"), // `sourceLocale` override
        }
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.media")
            .into_iter()
            .map(|div| {
                let rating = div
                    .select_first("span")
                    .and_then(|s| s.own_text().trim().parse::<f32>().ok());
                Ok(Manga {
                    rating: rating.map_or(RATING_UNKNOWN, |r| r / 5.0),
                    ..self.base.manga(
                        &div.select_first_or_err("a")?.attr_as_relative_url("href")?,
                        div.select_first("div.media-body h5")
                            .map(|e| e.text())
                            .unwrap_or_default(),
                        div.select_first("img").and_then(|i| i.src()),
                    )
                })
            })
            .collect()
    }

    fn parse_updated(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.manga-item")
            .into_iter()
            .map(|div| {
                let href = div.select_first_or_err("a")?.attr_as_relative_url("href")?;
                let cover = format!(
                    "https://{}/uploads/manga/{}/cover/cover_250x350.jpg",
                    self.domain(),
                    substring_after_last(&href, "/")
                );
                let title = div.select_first("h3 a").map(|e| e.text()).unwrap_or_default();
                Ok(self.base.manga(&href, title, Some(cover)))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        doc.select_first_or_err("dl.dl-horizontal")?;
        let value = |css: &str| doc.select_first(css).and_then(|e| e.next_element_sibling());
        let text = |css: &str| value(css).and_then(|e| e.text_or_null());
        let state = text(self.labels.state).unwrap_or_default();
        Ok(Manga {
            tags: value(self.labels.tags)
                .map(|e| e.select("a"))
                .unwrap_or_default()
                .iter()
                .map(|a| {
                    self.base
                        .tag(last_path_segment(a.attr("href")), to_title_case(&a.text()))
                })
                .collect(),
            authors: text(self.labels.authors).into_iter().collect(),
            alt_titles: text(self.labels.alt_titles).into_iter().collect(),
            description: Some(doc.select_first("div.well").map(|e| e.text()).unwrap_or_default()),
            state: if ONGOING.contains(&state.as_str()) {
                Some(MangaState::Ongoing)
            } else if FINISHED.contains(&state.as_str()) {
                Some(MangaState::Finished)
            } else {
                None
            },
            chapters: Some(map_chapters(
                &doc.select("ul.chapters > li:not(.btn)"),
                true,
                |i, li| {
                    let date = li.select_first("div.date-chapter-title-rtl").map(|e| e.text());
                    Ok(Some(MangaChapter {
                        upload_date: self.date_format.parse_safe(date.as_deref()),
                        ..self.base.chapter(
                            &li.select_first_or_err("a")?.attr_as_relative_url("href")?,
                            li.select_first("h5").and_then(|e| e.text_or_null()),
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
impl MangaParser for AnzMangasHd {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Popularity,
            SortOrder::PopularityAsc,
            SortOrder::Updated,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_search_with_filters_supported: true,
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
        let root = format!("https://{}", self.domain());
        // Deviation: upstream throws when a search or genre is combined with "updated",
        // which the filter list can sort by name instead.
        let list = if order == SortOrder::Updated && filter.query().is_none() && filter.tags.is_empty() {
            let url = format!("{root}/latest-release?page={page}");
            self.parse_updated(&self.base.get_doc(&url).await?)?
        } else {
            let sort = match order {
                SortOrder::Popularity => "views&asc=false",
                SortOrder::PopularityAsc => "views&asc=true",
                SortOrder::AlphabeticalDesc => "name&asc=false",
                _ => "name&asc=true",
            };
            let url = format!(
                "{root}/filterList/?page={page}&author=&tag=&alpha={}&cat={}&sortBy={sort}",
                filter.query().map(url_encoded).unwrap_or_default(),
                one_or_err(&filter.tags)?.map_or("", |t| t.key.as_str()),
            );
            self.parse_list(&self.base.get_doc(&url).await?)?
        };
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
            .select("div#all img")
            .into_iter()
            .map(|img| {
                let url = img.require_src()?;
                Ok(self.base.page(to_relative_url(&url, &self.domain())))
            })
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/manga-list/").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("ul.list-category li")
                .iter()
                .filter_map(|li| li.select_first("a"))
                .map(|a| {
                    self.base
                        .tag(substring_after_last(a.attr("href"), "cat="), a.text())
                })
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
    fn english_labels() {
        let p = AnzMangasHd::read_comics_online(ctx());
        let m = p
            .parse_details(
                &p.base.manga("/comic/a", "A", None),
                &doc(r#"<dl class="dl-horizontal"><dt>Status</dt><dd>Completed</dd>
                <dt>Categories</dt><dd><a href="/comic-list/category/dc-comics">DC Comics</a></dd></dl>
                <ul class="chapters"><li><h5><a href="/comic/a/1">A #1</a></h5></li></ul>"#),
            )
            .unwrap();
        assert_eq!(m.state, Some(MangaState::Finished));
        assert_eq!(m.tags[0].key, "dc-comics");
        assert_eq!(m.chapters.unwrap()[0].title.as_deref(), Some("A #1"));
    }

    #[test]
    fn list_and_details() {
        let p = AnzMangasHd::new(ctx());
        let list = p
            .parse_updated(&doc(
                r#"<div class="manga-item"><h3><a href="/manga/abc">Abc</a></h3></div>"#,
            ))
            .unwrap();
        assert_eq!(
            list[0].cover_url.as_deref(),
            Some("https://www.anzmangashd.com/uploads/manga/abc/cover/cover_250x350.jpg")
        );
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<dl class="dl-horizontal"><dt>Estado</dt><dd>Ongoing</dd><dt>Autor(es)</dt><dd>Ann</dd>
                <dt>Categorías</dt><dd><a href="/manga-list/category/accion">acción</a></dd></dl>
                <ul class="chapters"><li><h5>Dos</h5><a href="/manga/abc/2">x</a><div class="date-chapter-title-rtl">05 Jan. 2024</div></li>
                <li><h5>Uno</h5><a href="/manga/abc/1">x</a></li><li class="btn"></li></ul>"#),
            )
            .unwrap();
        assert_eq!(
            (m.state, m.authors[0].as_str()),
            (Some(MangaState::Ongoing), "Ann")
        );
        assert_eq!(m.tags[0].title, "Acción");
        let c = m.chapters.unwrap();
        assert_eq!((c.len(), c[1].upload_date), (2, 1_704_412_800_000));
    }
}
