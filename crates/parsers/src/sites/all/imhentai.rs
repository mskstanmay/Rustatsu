//! ImHentai. Port of `site/all/ImHentai.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("IMHENTAI", "ImHentai", "").content_type(ContentType::Hentai);

const DOMAINS: &[&str] = &["imhentai.xxx"];

/// Content types and their query flags.
const TYPES: &[(ContentType, &str)] = &[
    (ContentType::Manga, "m"),
    (ContentType::Doujinshi, "d"),
    (ContentType::Comics, "w"),
    (ContentType::ImageSet, "i"),
    (ContentType::ArtistCg, "a"),
    (ContentType::GameCg, "g"),
];

/// Locales and their query flags. Upstream looks for `ja=0`, which the site calls `jp`,
/// so filtering by Japanese finds nothing there.
const LANGUAGES: &[(&str, &str)] = &[
    ("en", "en"),
    ("ja", "jp"),
    ("es", "es"),
    ("fr", "fr"),
    ("ko", "kr"),
    ("de", "de"),
    ("ru", "ru"),
];

pub struct ImHentai {
    base: ParserBase,
    paged: PagedState,
}

impl ImHentai {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(20),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> String {
        let mut url = format!("https://{}/search/?page={page}", self.domain());
        if let Some(q) = filter.query() {
            return url + "&key=" + &url_encoded(q);
        }
        if !filter.tags.is_empty() {
            let keys: Vec<&str> = filter.tags.iter().map(|t| t.key.as_str()).collect();
            url += &format!("&key={}", keys.join(","));
        }
        for (kind, flag) in TYPES {
            let on = filter.types.is_empty() || filter.types.contains(kind);
            url += &format!("&{flag}={}", i32::from(on));
        }
        for (language, flag) in LANGUAGES {
            let on = filter.locale.as_ref().is_none_or(|l| l.language() == *language);
            url += &format!("&{flag}={}", i32::from(on));
        }
        url + match order {
            SortOrder::Popularity => "&lt=0&pp=1",
            SortOrder::Rating => "&lt=0&pp=0",
            _ => "&lt=1&pp=0",
        }
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.galleries div.thumb")
            .into_iter()
            .map(|div| {
                let a = div.select_first_or_err(".inner_thumb a")?;
                Ok(self.base.manga(
                    &a.attr_as_relative_url("href")?,
                    div.select_first(".caption").map(|e| e.text()).unwrap_or_default(),
                    a.select_first("img").and_then(|i| i.src()),
                ))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Manga {
        let own_text = |css: &str| doc.select_first(css).and_then(|e| non_empty(Some(e.own_text())));
        Manga {
            tags: doc
                .select("li:contains(Tags) a.tag")
                .iter()
                .map(|a| self.base.tag(tag_key(a), to_title_case(&a.own_text())))
                .collect(),
            authors: own_text("li:contains(Artists) a.tag").into_iter().collect(),
            chapters: Some(vec![MangaChapter {
                id: manga.id,
                branch: own_text("li:contains(Language) a.tag").map(|l| to_title_case(&l)),
                ..self.base.chapter(&manga.url, None, 1.0)
            }]),
            ..manga.clone()
        }
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        let not_found = |what: &str| Error::parse(format!("{what} not found"), doc.url().as_str());
        let total: i32 = doc
            .select_first_or_err(".pages")?
            .text()
            .replace("Pages: ", "")
            .trim()
            .parse()
            .map_err(|_| not_found("Number of pages"))?;
        let img = doc.select_first_or_err("#append_thumbs img")?;
        let link = img
            .parents()
            .into_iter()
            .find(|e| e.name() == "a")
            .ok_or_else(|| not_found("Page link"))?;
        let href = link.attr_as_relative_url("href")?;
        let thumb = img.src();
        Ok((1..=total)
            .map(|n| MangaPage {
                preview: thumb.as_ref().map(|t| t.replace("/1t.", &format!("/{n}t."))),
                ..self.base.page(href.replace("/1/", &format!("/{n}/")))
            })
            .collect())
    }
}

fn tag_key<'a>(a: &Element<'a>) -> &'a str {
    substring_before_last(substring_after_last(a.attr("href"), "tag/"), "/")
}

#[async_trait]
impl MangaParser for ImHentai {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Updated, SortOrder::Popularity, SortOrder::Rating]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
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
        Ok(self.parse_details(manga, &self.base.get_doc(&manga.url).await?))
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(&self.base.get_doc(&chapter.url).await?)
    }

    async fn get_page_url(&self, page: &MangaPage) -> Result<String> {
        self.base
            .get_doc(&page.url)
            .await?
            .select_first_or_err("#gimg")?
            .require_src()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        // Only the most popular tags: there are too many of them.
        let pages = futures::future::try_join_all((1..=3).map(|page| async move {
            let doc = self.base.get_doc(&format!("/tags/popular/?page={page}")).await?;
            doc.select("div.stags a.tag_btn")
                .iter()
                .map(|a| {
                    let title = a.select_first_or_err("h3.list_tag")?.text();
                    Ok(self.base.tag(tag_key(a), to_title_case(&title)))
                })
                .collect::<Result<Vec<_>>>()
        }))
        .await?;
        Ok(FilterOptions {
            available_tags: pages.into_iter().flatten().collect(),
            available_locales: LANGUAGES.iter().map(|(l, _)| Locale::new(*l)).collect(),
            available_content_types: TYPES.iter().map(|(t, _)| *t).collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn urls_details_and_pages() {
        let p = ImHentai::new(ctx());
        let filter = MangaListFilter {
            locale: Some(Locale::new("ja")),
            types: [ContentType::Manga].into(),
            ..MangaListFilter::default()
        };
        assert_eq!(
            p.list_url(2, SortOrder::Updated, &filter),
            "https://imhentai.xxx/search/?page=2&m=1&d=0&w=0&i=0&a=0&g=0&en=0&jp=1&es=0&fr=0&kr=0&de=0&ru=0&lt=1&pp=0"
        );
        let page = doc(
            r#"<ul><li>Tags: <a class="tag" href="/tag/big-x/">big x <span>1</span></a></li><li>Language: <a class="tag">english</a></li><li class="pages">Pages: 3</li></ul>
            <div id="append_thumbs"><a href="/view/9/1/"><img data-src="https://c/9/1t.jpg"></a></div>"#,
        );
        let m = p.parse_details(&p.base.manga_stub("/gallery/9/"), &page);
        assert_eq!(
            (m.tags[0].key.as_str(), m.tags[0].title.as_str()),
            ("big-x", "Big x")
        );
        assert_eq!(m.chapters.unwrap()[0].branch.as_deref(), Some("English"));
        let pages = p.parse_pages(&page).unwrap();
        assert_eq!((pages.len(), pages[2].url.as_str()), (3, "/view/9/3/"));
        assert_eq!(pages[2].preview.as_deref(), Some("https://c/9/3t.jpg"));
    }
}
