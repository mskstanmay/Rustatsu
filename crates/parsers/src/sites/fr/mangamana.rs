//! MangaMana. Port of `site/fr/MangaMana.kt`.
//!
//! Upstream repeats a failed list request five times; here the error is reported instead.

use rustatsu_net::headers;

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("MANGAMANA", "MangaMana", "fr");

const DOMAINS: &[&str] = &["www.manga-mana.com"];

pub struct MangaMana {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl MangaMana {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(25),
            date_format: DateFormat::new("d MMM yyyy", "fr"),
        }
    }

    /// Form data of the filtered list.
    ///
    /// Deviation: upstream refuses "updated" together with a genre or state; the list can be
    /// sorted by its update date, so that is used.
    fn list_payload(page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let mut payload = format!("page={page}");
        if let Some(tag) = one_or_err(&filter.tags)? {
            payload += &format!("&category={}", tag.key);
        }
        if let Some(state) = one_or_err(&filter.states)? {
            payload += match state {
                MangaState::Ongoing => "&status=1",
                MangaState::Finished => "&status=2",
                MangaState::Abandoned => "&status=3",
                _ => "&status=",
            };
        }
        payload += match order {
            SortOrder::Rating => "&sort_by=score&sort_dir=desc",
            SortOrder::RatingAsc => "&sort_by=score&sort_dir=asc",
            SortOrder::NewestAsc => "&sort_by=updated_at&sort_dir=asc",
            SortOrder::Alphabetical => "&sort_by=name&sort_dir=asc",
            SortOrder::AlphabeticalDesc => "&sort_by=name&sort_dir=desc",
            _ => "&sort_by=updated_at&sort_dir=desc",
        };
        Ok(payload)
    }

    /// An entry of the front page or the list; adult covers sit in another attribute.
    fn parse_entry(&self, div: &Element<'_>, link: &str, title: &str) -> Result<Manga> {
        let adult = div
            .select_first("img[data-adult]")
            .is_some_and(|i| !i.attr("data-adult").is_empty());
        let cover = div.select_first("img").and_then(|img| {
            if adult {
                img.attr_or_null("data-adult")
            } else {
                img.attr_or_null("data-src").map(|src| src.replace(' ', ""))
            }
        });
        Ok(Manga {
            content_rating: adult.then_some(ContentRating::Adult),
            ..self.base.manga(
                &div.select_first_or_err(link)?.attr_as_relative_url("href")?,
                elements_text(&div.select(title)),
                cover,
            )
        })
    }

    fn parse_updated(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.row div.col_home")
            .iter()
            .map(|div| self.parse_entry(div, "h4 a", "h4"))
            .collect()
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.p-2 div.col")
            .iter()
            .map(|div| {
                Ok(Manga {
                    // Upstream gives every title the other names of the first one.
                    alt_titles: div
                        .select_first(".mangalist_item_othernames")
                        .and_then(|e| e.text_or_null())
                        .into_iter()
                        .collect(),
                    rating: rating(div),
                    description: div.select_first(".mangalist_item_description").map(|e| e.text()),
                    tags: self.parse_tags(&div.select("div.mb-1 a")),
                    ..self.parse_entry(div, "a", "h2.fs-6")?
                })
            })
            .collect()
    }

    fn parse_search(&self, json: &Value) -> Result<Vec<Manga>> {
        let domain = self.domain();
        let cdn = format!("cdn{}", domain.strip_prefix("www").unwrap_or(&domain));
        json.as_array()
            .into_iter()
            .flatten()
            .map(|item| {
                let slug = item
                    .str_or_null("slug")
                    .ok_or_else(|| Error::parse("Missing Slug", format!("https://{domain}/search-live")))?;
                Ok(Manga {
                    alt_titles: item.str_or_null("otherNames").into_iter().collect(),
                    content_rating: (item.int_or("caution", 0) == 2).then_some(ContentRating::Adult),
                    description: item.str_or_null("summary_old"),
                    state: match item.int_or("status_id_fr", 4) {
                        1 => Some(MangaState::Ongoing),
                        2 => Some(MangaState::Finished),
                        3 => Some(MangaState::Abandoned),
                        _ => None,
                    },
                    // Search results keep their full address, so their id differs from the
                    // same title's id in the lists. Upstream does the same.
                    ..self.base.manga(
                        &format!("https://{domain}/m/{slug}"),
                        item.str_or_null("name").unwrap_or_default(),
                        Some(format!(
                            "https://{cdn}/uploads/manga/{slug}/cover/cover_thumb.jpg"
                        )),
                    )
                })
            })
            .collect()
    }

    fn parse_tags(&self, links: &[Element<'_>]) -> OrderedSet<MangaTag> {
        links
            .iter()
            .map(|a| self.base.tag(substring_after_last(a.attr("href"), "="), a.text()))
            .collect()
    }

    /// Everything but the chapters, and the number of chapter pages.
    fn parse_details(&self, manga: &Manga, doc: &Document) -> (Manga, i32) {
        let last_page = doc
            .select("ul.pagination a.page-link")
            .iter()
            .filter_map(|a| substring_after_last(a.attr("href"), "=").parse().ok())
            .fold(1, i32::max);
        let state = elements_text(&doc.select("div.show_details div.d-flex:contains(Statut) span"));
        let details = Manga {
            state: match state.as_str() {
                "En Cours" => Some(MangaState::Ongoing),
                "Terminé" => Some(MangaState::Finished),
                "Abandonné" => Some(MangaState::Abandoned),
                _ => None,
            },
            authors: doc
                .select_first("div.show_details span[itemprop=author]")
                .and_then(|e| e.text_or_null())
                .into_iter()
                .collect(),
            description: doc.select_first("dd[itemprop=description]").map(|e| e.text()),
            rating: rating(&doc.root()),
            tags: self.parse_tags(&doc.select("ul.list-unstyled li a.category")),
            ..manga.clone()
        };
        (details, last_page)
    }

    fn parse_chapters(&self, doc: &Document) -> Result<Vec<MangaChapter>> {
        map_chapters(
            &doc.select("ul.list-unstyled li a.chapter_link"),
            false,
            |i, a| {
                let href = a.attr_as_relative_url("href")?;
                let name = a.select_first(".chapter div").map_or_else(
                    || format!("Chapitre {i}"),
                    |e| substring_before(&e.html(), "<").to_owned(),
                );
                let number: String = substring_after_last(&href, "/")
                    .replace('-', ".")
                    .chars()
                    .filter(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                let date = a.select_first(".small").map(|e| e.text());
                Ok(Some(MangaChapter {
                    upload_date: self.date_format.parse_safe(date.as_deref()),
                    ..self
                        .base
                        .chapter(&href, Some(name), number.parse().unwrap_or(0.0))
                }))
            },
        )
    }

    fn parse_pages(&self, doc: &Document, chapter_url: &str) -> Result<Vec<MangaPage>> {
        let domain = self.domain();
        let cdn_script = doc.select_first_or_err("script:containsData(var cdn = )")?.data();
        let cdn = format!(
            "{}{}",
            substring_before(substring_after_last(&cdn_script, "var cdn = \""), "\""),
            domain.strip_prefix("www").unwrap_or(&domain)
        );
        let manga = substring_before_last(substring_after(chapter_url, "/m/"), "/");
        let chapter = substring_after_last(chapter_url, "/");
        let script = doc
            .select_first_or_err("script:containsData(var pages =)")?
            .data();
        let pages: Vec<Value> = serde_json::from_str(substring_before(
            substring_after(&script, "pages = "),
            "; var next_chapter",
        ))?;
        pages
            .iter()
            .map(|page| {
                let image = page
                    .str_or_null("image")
                    .ok_or_else(|| Error::parse("image is missing", chapter_url))?;
                Ok(self.base.page(format!(
                    "https://{cdn}/uploads/manga/{manga}/chapters_fr/{chapter}/{image}?{}",
                    page.int_or("version", 0)
                )))
            })
            .collect()
    }
}

fn rating(root: &Element<'_>) -> f32 {
    root.select_first("#avgrating")
        .and_then(|e| e.own_text().trim().parse::<f32>().ok())
        .map_or(RATING_UNKNOWN, |r| r / 5.0)
}

#[async_trait]
impl MangaParser for MangaMana {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Rating,
            SortOrder::RatingAsc,
            SortOrder::Newest,
            SortOrder::NewestAsc,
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
        let list = if let Some(q) = filter.query() {
            if page > 1 {
                return Ok(Vec::new());
            }
            let url = format!("/search-live?q={}", url_encoded(q));
            self.parse_search(&self.base.get_json(&url).await?)?
        } else if order == SortOrder::Updated && filter.tags.is_empty() && filter.states.is_empty() {
            self.parse_updated(&self.base.get_doc(&format!("/?page={page}")).await?)?
        } else {
            let url = self.base.absolute_url("/liste-mangas");
            // The site's own form sends this token along.
            let token = self
                .base
                .get_doc(&url)
                .await?
                .select_first_or_err("meta[name=csrf-token]")?
                .attr("content")
                .to_owned();
            let headers = headers([
                ("X-CSRF-TOKEN", token.as_str()),
                ("X-Requested-With", "XMLHttpRequest"),
            ]);
            let payload = Self::list_payload(page, order, filter)?;
            let json: Value = self
                .base
                .web()
                .post_payload(&url, &payload, Some(&headers))
                .await?
                .json()?;
            let html = json.str_or_null("html").unwrap_or_default();
            let base = url::Url::parse(&url).map_err(|e| Error::parse(e.to_string(), &url))?;
            self.parse_list(&Document::parse(&html, base))?
        };
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let url = self.base.absolute_url(&manga.url);
        let (details, last_page, mut chapters) = {
            let doc = self.base.get_doc(&url).await?;
            let (details, last_page) = self.parse_details(manga, &doc);
            (details, last_page, self.parse_chapters(&doc)?)
        };
        let rest = futures::future::try_join_all((2..=last_page).map(|page| {
            let url = format!("{url}?page={page}");
            async move { self.parse_chapters(&self.base.get_doc(&url).await?) }
        }))
        .await?;
        chapters.extend(rest.into_iter().flatten());
        chapters.reverse();
        Ok(Manga {
            chapters: Some(chapters),
            ..details
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let url = self.base.absolute_url(&chapter.url);
        self.parse_pages(&self.base.get_doc(&url).await?, &url)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/liste-mangas").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("select.selectpicker option")
                .iter()
                .skip(1)
                .map(|o| self.base.tag(o.attr("value"), o.text()))
                .collect(),
            available_states: [MangaState::Ongoing, MangaState::Finished, MangaState::Abandoned].into(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn lists() {
        let p = MangaMana::new(ctx());
        let home = p
            .parse_updated(&doc(
                r#"<div class="row"><div class="col_home"><img data-src=" https://c.test/a b.jpg"><h4><a href="/m/a">A</a></h4></div>
                <div class="col_home"><img data-adult="https://c.test/b.jpg" data-src="/blur.jpg"><h4><a href="/m/b">B</a></h4></div></div>"#,
            ))
            .unwrap();
        assert_eq!(home[0].cover_url.as_deref(), Some("https://c.test/ab.jpg"));
        assert_eq!(home[1].content_rating, Some(ContentRating::Adult));
        assert_eq!(home[1].cover_url.as_deref(), Some("https://c.test/b.jpg"));
        let list = p
            .parse_list(&doc(
                r#"<div class="p-2"><div class="col"><a href="/m/a"><h2 class="fs-6">A</h2></a><span id="avgrating">4</span><div class="mb-1"><a href="/liste-mangas?category=3">Action</a></div></div></div>"#,
            ))
            .unwrap();
        assert_eq!((list[0].title.as_str(), list[0].rating), ("A", 0.8));
        assert_eq!(list[0].tags[0].key, "3");
        let found = p
            .parse_search(&serde_json::json!([{"slug": "a", "name": "A", "status_id_fr": 2, "caution": 2}]))
            .unwrap();
        assert_eq!(found[0].url, "https://www.manga-mana.com/m/a");
        assert_eq!(
            found[0].cover_url.as_deref(),
            Some("https://cdn.manga-mana.com/uploads/manga/a/cover/cover_thumb.jpg")
        );
        assert_eq!(found[0].state, Some(MangaState::Finished));
        let filter = MangaListFilter {
            tags: [p.base.tag("3", "Action")].into(),
            ..Default::default()
        };
        assert_eq!(
            MangaMana::list_payload(2, SortOrder::Rating, &filter).unwrap(),
            "page=2&category=3&sort_by=score&sort_dir=desc"
        );
    }

    #[test]
    fn details_and_pages() {
        let p = MangaMana::new(ctx());
        let page = doc(
            r#"<div class="show_details"><div class="d-flex">Statut <span>En Cours</span></div><span itemprop="author">Ann</span></div><dd itemprop="description">Text</dd>
            <ul class="list-unstyled"><li><a class="chapter_link" href="/m/a/2-5"><div class="chapter"><div>Chapitre 2.5<br>x</div></div><span class="small">5 mars 2024</span></a></li></ul>
            <ul class="pagination"><a class="page-link" href="/m/a?page=3">3</a><a class="page-link" href="/m/a?page=2">2</a></ul>"#,
        );
        let (m, last_page) = p.parse_details(&p.base.manga("/m/a", "A", None), &page);
        assert_eq!((m.state, last_page), (Some(MangaState::Ongoing), 3));
        assert_eq!(m.authors[0], "Ann");
        let c = &p.parse_chapters(&page).unwrap()[0];
        assert_eq!((c.title.as_deref(), c.number), (Some("Chapitre 2.5"), 2.5));
        assert_eq!(c.upload_date, 1_709_596_800_000);
        let pages = p
            .parse_pages(
                &doc(r#"<script>var cdn = "cdn2";</script><script>var pages = [{"image":"01.webp","version":4}]; var next_chapter = "";</script>"#),
                "https://www.manga-mana.com/m/a/2-5",
            )
            .unwrap();
        assert_eq!(
            pages[0].url,
            "https://cdn2.manga-mana.com/uploads/manga/a/chapters_fr/2-5/01.webp?4"
        );
    }
}
