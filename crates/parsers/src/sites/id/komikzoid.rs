//! KomikzoId. Port of `site/animebootstrap/AnimeBootstrapParser.kt` and
//! `animebootstrap/id/KomikzoId.kt`, the only AnimeBootstrap source that was not dead in
//! December 2026.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("KOMIKZOID", "KomikzoId", "id");

const DOMAINS: &[&str] = &["komikzoid.id"];

pub struct KomikzoId {
    base: ParserBase,
    paged: PagedState,
}

impl KomikzoId {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(24),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let mut url = format!("https://{}/manga?page={page}&type=all", self.domain());
        if let Some(q) = &filter.query {
            url += &format!("&search={}", url_encoded(q));
        }
        if let Some(tag) = one_or_err(&filter.tags)? {
            url += &format!("&categorie={}", tag.key);
        }
        if let Some(kind) = one_or_err(&filter.types)? {
            // Upstream sends `type` twice; the site reads the last one.
            url += match kind {
                ContentType::Manga => "&type=manga",
                ContentType::Manhwa => "&type=manhwa",
                ContentType::Manhua => "&type=manhua",
                _ => "&type=all",
            };
        }
        url += match order {
            SortOrder::Popularity => "&sort=view",
            SortOrder::Alphabetical => "&sort=default",
            SortOrder::Newest => "&sort=published",
            _ => "&sort=updated",
        };
        Ok(url)
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.col-6 div.product__item")
            .into_iter()
            .map(|div| {
                Ok(self.base.manga(
                    &div.select_first_or_err("a")?.attr_as_relative_url("href")?,
                    div.select_first_or_err("div.product__item__text")?.text(),
                    div.select_first_or_err("div.product__item__pic")?
                        .attr_as_absolute_url_or_null("data-setbg"),
                ))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let ongoing = doc
            .select_first("div.anime__details__widget li:contains(Ongoing)")
            .is_some();
        Ok(Manga {
            tags: doc
                .select("div.anime__details__widget li:contains(Categorie) a")
                .iter()
                .map(|a| {
                    self.base.tag(
                        substring_after_last(a.attr("href"), "="),
                        to_title_case(&a.text()).replace(',', ""),
                    )
                })
                .collect(),
            description: Some(doc.select_first_or_err("div.anime__details__text p")?.html()),
            state: Some(if ongoing {
                MangaState::Ongoing
            } else {
                MangaState::Finished
            }),
            chapters: Some(map_chapters(
                &doc.select("div.anime__details__episodes a"),
                true,
                |i, a| {
                    // The address stays as written, usually absolute.
                    Ok(Some(self.base.chapter(
                        a.attr("href"),
                        Some(a.text()),
                        i as f32 + 1.0,
                    )))
                },
            )?),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        let Some(script) = doc.select_first("script:containsData(page_image)") else {
            return Ok(doc
                .select("div.read-img img")
                .iter()
                .map(|img| {
                    let url = img
                        .attr("onerror")
                        .replace("this.onerror=null;this.src=`", "")
                        .replace("`;", "");
                    self.base.page(url)
                })
                .collect());
        };
        let data = script.data();
        let json: Vec<Value> =
            serde_json::from_str(substring_before(substring_after_last(&data, "var pages = "), ";"))?;
        json.iter()
            .map(|page| {
                page.str_or_null("page_image")
                    .map(|url| self.base.page(url))
                    .ok_or_else(|| Error::parse("page_image is missing", doc.url().as_str()))
            })
            .collect()
    }
}

#[async_trait]
impl MangaParser for KomikzoId {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Popularity,
            SortOrder::Newest,
            SortOrder::Alphabetical,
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
        let doc = self.base.get_doc("/manga").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("div.product__page__filter div:contains(Genre:) option")
                .iter()
                .map(|o| self.base.tag(o.attr("value"), to_title_case(&o.text())))
                .collect(),
            available_content_types: [ContentType::Manga, ContentType::Manhwa, ContentType::Manhua].into(),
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
        let p = KomikzoId::new(ctx());
        let list = p
            .parse_list(&doc(
                r#"<div class="col-6"><div class="product__item"><a href="https://site.test/manga/a"><div class="product__item__pic" data-setbg="/a.jpg"></div></a><div class="product__item__text">A</div></div></div>"#,
            ))
            .unwrap();
        assert_eq!((list[0].url.as_str(), list[0].title.as_str()), ("/manga/a", "A"));
        assert_eq!(list[0].cover_url.as_deref(), Some("https://site.test/a.jpg"));
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<div class="anime__details__text"><p>Text</p></div><div class="anime__details__widget"><li>Status: Ongoing</li><li>Categorie: <a href="/manga?categorie=3">action,</a></li></div>
                <div class="anime__details__episodes"><a href="https://site.test/a/2">2</a><a href="https://site.test/a/1">1</a></div>"#),
            )
            .unwrap();
        assert_eq!(m.state, Some(MangaState::Ongoing));
        assert_eq!(
            (m.tags[0].key.as_str(), m.tags[0].title.as_str()),
            ("3", "Action")
        );
        assert_eq!(m.chapters.unwrap()[1].url, "https://site.test/a/2");

        let urls = |html: &str| -> Vec<String> {
            let pages = p.parse_pages(&doc(html)).unwrap();
            pages.into_iter().map(|page| page.url).collect()
        };
        assert_eq!(
            urls(r#"<script>var pages = [{"page_image":"https:\/\/c.test\/1.jpg"}];</script>"#),
            ["https://c.test/1.jpg"]
        );
        assert_eq!(
            urls(
                r#"<div class="read-img"><img onerror="this.onerror=null;this.src=`https://c.test/2.jpg`;"></div>"#
            ),
            ["https://c.test/2.jpg"]
        );
    }
}
