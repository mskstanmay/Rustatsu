//! MangaPill (HTML). Port of `site/en/MangaPill.kt`.

use async_trait::async_trait;
use rustatsu_model::{
    ContentType, FilterCapabilities, FilterOptions, Manga, MangaChapter, MangaListFilter, MangaPage,
    MangaState, MangaTag, OrderedSet, RATING_UNKNOWN, SortOrder, SourceInfo,
};

use crate::Result;
use crate::base::ParserBase;
use crate::config::ConfigKey;
use crate::context::ParserContext;
use crate::paginator::PagedState;
use crate::parser::MangaParser;
use crate::util::html::Document;
use crate::util::substring_after;
use crate::util::url::url_encoded;

pub static SOURCE: SourceInfo = SourceInfo::new("MANGAPILL", "MangaPill", "en");

const DOMAINS: &[&str] = &["mangapill.com"];
const PAGE_SIZE: usize = 50;

pub struct MangaPill {
    base: ParserBase,
    paged: PagedState,
}

impl MangaPill {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(PAGE_SIZE),
        }
    }

    fn list_url(page: i32, filter: &MangaListFilter) -> String {
        let has_filters = !filter.types.is_empty()
            || !filter.states.is_empty()
            || filter.query().is_some()
            || !filter.tags.is_empty();
        if !has_filters {
            // Avoid empty results for the "UPDATED" order.
            return format!("/search?status=publishing&page={page}");
        }
        let kind = match filter.types.first() {
            Some(ContentType::Manga) => "manga",
            Some(ContentType::Manhwa) => "manhwa",
            Some(ContentType::Manhua) => "manhua",
            _ => "",
        };
        let status = match filter.states.first() {
            Some(MangaState::Finished) => "finished",
            Some(MangaState::Abandoned) => "discontinued",
            Some(MangaState::Ongoing) => "publishing",
            Some(MangaState::Upcoming) => "not+yet+published",
            _ => "",
        };
        let mut url = format!("/search?type={kind}&status={status}");
        if let Some(q) = filter.query() {
            url += &format!("&q={}", url_encoded(q));
        }
        for tag in &filter.tags {
            url += &format!("&genre={}", tag.key);
        }
        url += &format!("&page={page}");
        url
    }

    fn parse_list(&self, doc: &Document) -> Vec<Manga> {
        doc.select("a.relative.block")
            .into_iter()
            .filter_map(|a| {
                // Upstream throws on a missing href; skipping the card is more robust.
                let href = a.attr_as_relative_url_or_null("href")?;
                let img = a.select_first("img")?;
                let title = a
                    .parent()?
                    .select_first("div.mt-3.font-black.leading-tight.line-clamp-2")?
                    .text();
                Some(Manga {
                    id: self.base.uid(&href),
                    title,
                    alt_titles: OrderedSet::new(),
                    public_url: self.base.absolute_url(&href),
                    url: href,
                    rating: RATING_UNKNOWN,
                    content_rating: self.base.source_content_rating(),
                    cover_url: Some(img.attr("data-src").to_owned()),
                    tags: OrderedSet::new(),
                    state: None,
                    authors: OrderedSet::new(),
                    large_cover_url: None,
                    description: None,
                    chapters: None,
                    source: SOURCE.name.to_owned(),
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let alt_title = doc.select_first("div.text-sm.text-secondary").map(|e| e.text());
        let description = doc.select_first("p.text-sm.text--secondary").map(|e| e.text());
        let status = doc
            .select("label.text-secondary")
            .into_iter()
            .find(|l| l.text() == "Status")
            .and_then(|l| l.next_element_sibling())
            .map(|e| e.text());
        let tags: OrderedSet<MangaTag> = doc
            .select("div")
            .into_iter()
            .find(|div| {
                div.select_first("label.text-secondary")
                    .is_some_and(|l| l.text() == "Genres")
            })
            .map(|div| {
                div.select("a.text-sm.mr-1.text-brand")
                    .into_iter()
                    .map(|a| MangaTag {
                        key: substring_after(a.attr("href"), "/search?genre=").to_owned(),
                        title: a.text(),
                        source: SOURCE.name.to_owned(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut chapters = doc
            .select("div#chapters a")
            .into_iter()
            .map(|a| {
                let href = a.attr_as_relative_url("href")?;
                let name = a.text();
                Ok(MangaChapter {
                    id: self.base.uid(&href),
                    number: substring_after(&name, "Chapter ").trim().parse().unwrap_or(0.0),
                    title: Some(name),
                    url: href,
                    volume: 0,
                    scanlator: None,
                    upload_date: 0,
                    branch: None,
                    source: SOURCE.name.to_owned(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        chapters.reverse();

        Ok(Manga {
            description,
            state: match status.as_deref() {
                Some("publishing") => Some(MangaState::Ongoing),
                Some("finished") => Some(MangaState::Finished),
                Some("discontinued") => Some(MangaState::Abandoned),
                Some("not yet published") => Some(MangaState::Upcoming),
                _ => None,
            },
            tags,
            alt_titles: alt_title.into_iter().collect(),
            chapters: Some(chapters),
            ..manga.clone()
        })
    }
}

#[async_trait]
impl MangaParser for MangaPill {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Updated]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_search_with_filters_supported: true,
            is_multiple_tags_supported: true,
            ..FilterCapabilities::default()
        }
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![self.base.domain_key.clone(), self.base.user_agent_key.clone()]
    }

    async fn get_list(
        &self,
        offset: usize,
        _order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let url = self.base.absolute_url(&Self::list_url(page, filter));
        let response = self.base.web().get(&url).await?;
        let list = self.parse_list(&Document::from_response(&response));
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let response = self.base.web().get(&self.base.absolute_url(&manga.url)).await?;
        self.parse_details(manga, &Document::from_response(&response))
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let response = self.base.web().get(&self.base.absolute_url(&chapter.url)).await?;
        let doc = Document::from_response(&response);
        Ok(doc
            .select("img.js-page")
            .into_iter()
            .map(|img| {
                let url = img.attr("data-src").to_owned();
                MangaPage {
                    id: self.base.uid(&url),
                    url,
                    preview: None,
                    source: SOURCE.name.to_owned(),
                }
            })
            .collect())
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let response = self
            .base
            .web()
            .get(&format!("https://{}/search", self.domain()))
            .await?;
        let doc = Document::from_response(&response);
        let tags = doc
            .select("div.m-1 label input")
            .into_iter()
            .map(|input| {
                let title = input.attr("value").to_owned();
                MangaTag {
                    key: title.replace(' ', "+"),
                    title,
                    source: SOURCE.name.to_owned(),
                }
            })
            .collect();
        Ok(FilterOptions {
            available_tags: tags,
            available_states: [
                MangaState::Ongoing,
                MangaState::Finished,
                MangaState::Abandoned,
                MangaState::Upcoming,
            ]
            .into_iter()
            .collect(),
            available_content_types: [ContentType::Manga, ContentType::Manhwa, ContentType::Manhua]
                .into_iter()
                .collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    fn parser() -> MangaPill {
        MangaPill::new(ParserContext::new(rustatsu_net::HttpClient::new().unwrap()))
    }

    const LIST_HTML: &str = r#"<div class="grid">
      <div><a class="relative block" href="/manga/2/one-piece"><img data-src="https://cdn/op.jpg"></a>
        <div class="mt-3 font-black leading-tight line-clamp-2"> One  Piece </div></div>
      <div><a class="relative block" href="/manga/3/naruto"><img data-src="https://cdn/n.jpg"></a>
        <div class="mt-3 font-black leading-tight line-clamp-2">Naruto</div></div>
    </div>"#;

    const DETAILS_HTML: &str = r#"<div class="text-sm text-secondary">ワンピース</div>
      <p class="text-sm text--secondary">Pirates.</p>
      <div><label class="text-secondary">Status</label><div>publishing</div></div>
      <div><label class="text-secondary">Genres</label>
        <a class="text-sm mr-1 text-brand" href="/search?genre=Action">Action</a>
        <a class="text-sm mr-1 text-brand" href="/search?genre=Slice+of+Life">Slice of Life</a></div>
      <div id="chapters"><a href="/chapters/2-11000/one-piece-chapter-1000">Chapter 1000</a>
        <a href="/chapters/2-10001/one-piece-chapter-1">Chapter 1</a></div>"#;

    #[test]
    fn parses_list() {
        let p = parser();
        let doc = Document::parse(LIST_HTML, Url::parse("https://mangapill.com/search").unwrap());
        let list = p.parse_list(&doc);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].title, "One Piece");
        assert_eq!(list[0].url, "/manga/2/one-piece");
        assert_eq!(list[0].public_url, "https://mangapill.com/manga/2/one-piece");
        assert_eq!(list[0].id, -9015398304376019064); // matches Kotlin generateUid
    }

    #[test]
    fn parses_details() {
        let p = parser();
        let doc = Document::parse(
            DETAILS_HTML,
            Url::parse("https://mangapill.com/manga/2/one-piece").unwrap(),
        );
        let m = p
            .parse_details(&p.base.manga_stub("/manga/2/one-piece"), &doc)
            .unwrap();
        assert_eq!(m.state, Some(MangaState::Ongoing));
        assert_eq!(m.description.as_deref(), Some("Pirates."));
        let keys: Vec<_> = m.tags.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, ["Action", "Slice+of+Life"]);
        let chapters = m.chapters.unwrap();
        assert_eq!(
            chapters[0].number, 1.0,
            "chapters are reversed to ascending order"
        );
        assert_eq!(chapters[1].number, 1000.0);
    }

    #[test]
    fn builds_search_urls() {
        let f = MangaListFilter::search("one piece");
        assert_eq!(
            MangaPill::list_url(2, &f),
            "/search?type=&status=&q=one+piece&page=2"
        );
        assert_eq!(
            MangaPill::list_url(1, &MangaListFilter::default()),
            "/search?status=publishing&page=1"
        );
    }
}
