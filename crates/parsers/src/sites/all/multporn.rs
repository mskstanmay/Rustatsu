//! Multporn. Port of `site/all/Multporn.kt`.
//!
//! Upstream sends an old desktop Chrome User-Agent; the site also answers the default one.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("MULTPORN", "Multporn", "");

const DOMAINS: &[&str] = &["multporn.net"];
const LANGUAGES: &[(&str, &str)] = &[("en", "1"), ("de", "2"), ("ru", "3"), ("zh", "4"), ("es", "5")];

pub struct Multporn {
    base: ParserBase,
    paged: PagedState,
}

impl Multporn {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::with_first_page(42, 0),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let root = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            let words: Vec<String> = q.split_whitespace().map(url_encoded).collect();
            return Ok(format!(
                "{root}/search?search_api_views_fulltext={}&undefined=Search&page={page}",
                words.join("+")
            ));
        }
        if let Some(tag) = filter.tags.first() {
            let sort = if order == SortOrder::Newest {
                "created"
            } else {
                "title"
            };
            return Ok(format!(
                "{root}/category/{}?sort_by={sort}&page=0,{page}",
                tag.key
            ));
        }
        let kind = match one_or_err(&filter.types)? {
            Some(ContentType::Comics) => "1",
            Some(ContentType::Hentai) => "2",
            _ => "All",
        };
        let language = filter.locale.as_ref().map_or(String::new(), |locale| {
            let id = LANGUAGES
                .iter()
                .find(|(l, _)| *l == locale.language())
                .map_or("All", |(_, id)| id);
            format!("&language={id}")
        });
        let sort = match order {
            SortOrder::NewestAsc => "created&sort_order=ASC",
            SortOrder::Updated => "changed&sort_order=DESC",
            SortOrder::UpdatedAsc => "changed&sort_order=ASC",
            _ => "created&sort_order=DESC",
        };
        Ok(format!(
            "{root}/new?type={kind}{language}&field_user_discription_value=All&sort_by={sort}&undefined=Apply&page={page}"
        ))
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select(".masonry-item")
            .into_iter()
            .map(|div| {
                Ok(Manga {
                    content_rating: Some(ContentRating::Adult),
                    ..self.base.manga(
                        &div.select_first_or_err(".views-field-title a")?
                            .attr_as_relative_url("href")?,
                        elements_text(&div.select(".views-field-title")),
                        Some(div.select_first_or_err(".views-field img")?.require_src()?),
                    )
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Manga {
        let field = |label: &str| -> Vec<String> {
            doc.select(&format!(".field:has(.field-label:contains({label}:)) .links a"))
                .iter()
                .map(Element::text)
                .collect()
        };
        let mut authors: OrderedSet<String> = field("Author").into_iter().collect();
        for class in [
            "field-name-field-author",
            "field-name-field-authors-gr",
            "field-name-field-img-group",
            "field-name-field-hentai-img-group",
            "field-name-field-rule-63-section",
        ] {
            authors.extend(doc.select(&format!(".{class} a")).iter().map(Element::text));
        }
        let (sections, characters) = (field("Section"), field("Characters"));
        let ongoing = doc
            .select(".field .links a")
            .iter()
            .any(|a| a.text() == "Ongoings");
        Manga {
            authors,
            tags: field("Tags")
                .iter()
                .chain(&sections)
                .chain(&characters)
                .map(|tag| self.base.tag(tag.to_lowercase().replace(' ', "_"), tag.as_str()))
                .collect(),
            description: Some(format!(
                "Pages: {}\n\nSection: {}\n\nCharacters: {}",
                doc.select(".jb-image img").len(),
                sections.join(", "),
                characters.join(", ")
            )),
            state: Some(if ongoing {
                MangaState::Ongoing
            } else {
                MangaState::Finished
            }),
            chapters: Some(vec![self.base.chapter(
                &manga.url,
                Some("Oneshot".to_owned()),
                1.0,
            )]),
            ..manga.clone()
        }
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        doc.select(".jb-image img")
            .into_iter()
            .map(|img| {
                let url = img
                    .attr_as_absolute_url("src")?
                    .replace("/styles/juicebox_2k/public", "");
                Ok(self.base.page(substring_before(&url, "?")))
            })
            .collect()
    }
}

#[async_trait]
impl MangaParser for Multporn {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Newest,
            SortOrder::NewestAsc,
            SortOrder::Updated,
            SortOrder::UpdatedAsc,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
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
        Ok(self.parse_details(manga, &self.base.get_doc(&manga.url).await?))
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(&self.base.get_doc(&chapter.url).await?)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_locales: LANGUAGES.iter().map(|(l, _)| Locale::new(*l)).collect(),
            available_content_types: [ContentType::Comics, ContentType::Hentai].into(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn details_and_pages() {
        let p = Multporn::new(ctx());
        let page = doc(
            r#"<div class="field"><div class="field-label">Section:</div><div class="links"><a>My Section</a><a>Ongoings</a></div></div>
            <div class="field-name-field-author"><a>Ann</a></div>
            <div class="jb-image"><img src="https://c/styles/juicebox_2k/public/1.jpg?itok=x"></div>"#,
        );
        let m = p.parse_details(&p.base.manga_stub("/comics/a"), &page);
        assert_eq!(
            (m.state, m.authors[0].as_str()),
            (Some(MangaState::Ongoing), "Ann")
        );
        assert_eq!(m.tags[0].key, "my_section");
        assert_eq!(p.parse_pages(&page).unwrap()[0].url, "https://c/1.jpg");
    }
}
