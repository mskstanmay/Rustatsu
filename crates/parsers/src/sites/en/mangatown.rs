//! MangaTown (HTML). Port of `site/en/MangaTownParser.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("MANGATOWN", "MangaTown", "en");

const DOMAINS: &[&str] = &["www.mangatown.com"];

pub struct MangaTown {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl MangaTown {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(30),
            date_format: DateFormat::new("MMM dd,yyyy", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let root = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            return Ok(format!("{root}/search?name={}&page={page}", url_encoded(q)));
        }
        let genre = one_or_err(&filter.tags)?.map_or("0", |t| t.key.as_str());
        let state = match one_or_err(&filter.states)? {
            Some(MangaState::Ongoing) => "ongoing",
            Some(MangaState::Finished) => "completed",
            _ => "0",
        };
        let sort = match order {
            SortOrder::Popularity => "",
            SortOrder::Alphabetical => "?name.az",
            SortOrder::Rating => "?rating.za",
            _ => "?last_chapter_time.za",
        };
        Ok(format!(
            "{root}/directory/0-{genre}-0-{state}-0-0/{page}.htm{sort}"
        ))
    }

    fn tag_from(&self, a: &Element<'_>, title: &str) -> MangaTag {
        let key = substring_before(substring_after(a.attr("href"), "/directory/0-"), "-0-");
        self.base.tag(key, to_title_case(title))
    }

    fn parse_list(&self, doc: &Document) -> Vec<Manga> {
        doc.select("ul.manga_pic_list li")
            .into_iter()
            .filter_map(|li| {
                let a = li.select_first("a.manga_cover")?;
                let href = a.attr_as_relative_url_or_null("href")?;
                let views = li.select("p.view");
                let field = |texts: Vec<String>, name: &str| {
                    texts
                        .iter()
                        .find(|t| t.starts_with(name))
                        .map(|t| substring_after(t, ":").trim().to_owned())
                };
                let status = field(views.iter().map(Element::own_text).collect(), "Status:");
                let author = field(views.iter().map(Element::text).collect(), "Author:");
                Some(Manga {
                    public_url: to_absolute_url(&href, a.host().unwrap_or(&self.domain())),
                    rating: li
                        .select_first("p.score b")
                        .and_then(|e| e.own_text().parse::<f32>().ok())
                        .map_or(RATING_UNKNOWN, |r| r / 5.0),
                    authors: author.into_iter().collect(),
                    state: match status.map(|s| s.to_lowercase()).as_deref() {
                        Some("ongoing") => Some(MangaState::Ongoing),
                        Some("completed") => Some(MangaState::Finished),
                        _ => None,
                    },
                    tags: li
                        .select("p.keyWord a")
                        .iter()
                        .map(|x| self.tag_from(x, x.attr("title")))
                        .collect(),
                    ..self.base.manga(
                        &href,
                        a.attr("title"),
                        a.select_first("img")
                            .and_then(|i| i.attr_as_absolute_url_or_null("src")),
                    )
                })
            })
            .collect()
    }

    /// The title page; chapters are `None` when it hides them (licensed titles).
    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let root = doc.select_first_or_err("section.main div.article_content")?;
        let info = root.select_first("div.detail_info ul");
        let mut tags = manga.tags.clone();
        if let Some(genres) = info.and_then(|i| {
            i.select("li")
                .into_iter()
                .find(|li| li.select_first("b").is_some_and(|b| b.own_text() == "Genre(s):"))
        }) {
            tags.extend(
                genres
                    .select("a")
                    .iter()
                    .map(|a| self.tag_from(a, a.attr("title"))),
            );
        }
        let chapters = match root.select_first("div.chapter_content ul.chapter_list") {
            Some(list) => Some(map_chapters(&list.select("li"), true, |i, li| {
                let Some(href) = li
                    .select_first("a")
                    .and_then(|a| a.attr_as_relative_url_or_null("href"))
                else {
                    return Ok(None);
                };
                let name = li
                    .select("span")
                    .iter()
                    .filter(|s| s.attr("class").is_empty())
                    .map(Element::text)
                    .collect::<Vec<_>>()
                    .join(" - ");
                Ok(Some(self.chapter(li, &href, &name, i)))
            })?),
            None => None,
        };
        Ok(Manga {
            tags,
            description: info.and_then(|i| i.select_first("#show")).map(|e| e.own_text()),
            chapters,
            ..manga.clone()
        })
    }

    /// `bypassLicensedChapters`: the mobile site still lists them.
    fn parse_mobile_chapters(&self, doc: &Document) -> Result<Vec<MangaChapter>> {
        doc.select("ul.detail-ch-list li")
            .iter()
            .rev()
            .enumerate()
            .filter_map(|(i, li)| Some((i, li, li.select_first("a")?)))
            .map(|(i, li, a)| {
                let href = a.attr_as_relative_url("href")?;
                let name =
                    non_empty(a.select_first("span.vol").map(|e| e.text())).unwrap_or_else(|| a.own_text());
                Ok(self.chapter(li, &href, &name, i))
            })
            .collect()
    }

    fn chapter(&self, li: &Element<'_>, href: &str, name: &str, index: usize) -> MangaChapter {
        let date = li.select_first("span.time").map(|e| e.text()).unwrap_or_default();
        MangaChapter {
            upload_date: if date.contains("Today") {
                time_ago(0, Unit::Day)
            } else if date.contains("Yesterday") {
                time_ago(1, Unit::Day)
            } else {
                self.date_format.parse_safe(Some(&date))
            },
            ..self
                .base
                .chapter(href, non_empty(Some(name.trim().to_owned())), index as f32 + 1.0)
        }
    }

    fn parse_pages(&self, doc: &Document) -> Vec<MangaPage> {
        let selects = doc.select("div.page_select select");
        if selects.is_empty() {
            // Webtoon layout: all images on one page.
            return doc
                .select("div#viewer.read_img img.image")
                .into_iter()
                .map(|i| self.base.page(i.attr("src")))
                .collect();
        }
        doc.select("div.page_select select option")
            .into_iter()
            .filter_map(|o| o.attr_as_relative_url_or_null("value"))
            .filter(|href| !href.ends_with("featured.html"))
            .map(|href| self.base.page(href))
            .fold(Vec::new(), |mut pages, page| {
                // Deviation: the page list is repeated above and below the image; upstream
                // only takes the first `div.page_select`, so drop the duplicates.
                if pages.iter().all(|p: &MangaPage| p.id != page.id) {
                    pages.push(page);
                }
                pages
            })
    }
}

#[async_trait]
impl MangaParser for MangaTown {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Alphabetical,
            SortOrder::Rating,
            SortOrder::Popularity,
            SortOrder::Updated,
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
        let list = self.parse_list(&self.base.get_doc(&self.list_url(page, order, filter)?).await?);
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let mut details = self.parse_details(manga, &self.base.get_doc(&manga.url).await?)?;
        if details.chapters.is_none() {
            let domain = self.domain();
            let mobile = format!("m.{}", domain.strip_prefix("www.").unwrap_or(&domain));
            let doc = self.base.get_doc(&to_absolute_url(&manga.url, &mobile)).await?;
            details.chapters = Some(self.parse_mobile_chapters(&doc)?);
        }
        Ok(details)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        Ok(self.parse_pages(&self.base.get_doc(&chapter.url).await?))
    }

    async fn get_page_url(&self, page: &MangaPage) -> Result<String> {
        if page.url.starts_with("//") {
            return Ok(self.base.absolute_url(&page.url));
        }
        self.base
            .get_doc(&page.url)
            .await?
            .select_first_or_err("#image")?
            .attr_as_absolute_url("src")
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/directory/").await?;
        let root = doc
            .select_first("aside.right *:containsOwn(Genres)")
            .and_then(|e| e.next_element_sibling())
            .ok_or_else(|| Error::parse("Root not found", doc.url().as_str()))?;
        Ok(FilterOptions {
            available_tags: root
                .select("li")
                .iter()
                .filter_map(|li| li.select_first("a"))
                .map(|a| self.tag_from(&a, &a.text()))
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
    fn list_details_and_pages() {
        let p = MangaTown::new(ctx());
        let list = p.parse_list(&doc(
            r#"<ul class="manga_pic_list"><li><a class="manga_cover" href="/manga/a/" title="A"><img src="/a.jpg"></a>
            <p class="score"><b>4.5</b></p><p class="keyWord"><a href="/directory/0-action-0-0-0-0/" title="action">x</a></p>
            <p class="view">Author:<a>Who</a></p><p class="view">Status:Ongoing</p></li></ul>"#,
        ));
        assert_eq!(list[0].rating, 0.9);
        assert_eq!(list[0].authors.first().map(String::as_str), Some("Who"));
        assert_eq!(list[0].state, Some(MangaState::Ongoing));
        assert_eq!(
            (list[0].tags[0].key.as_str(), list[0].tags[0].title.as_str()),
            ("action", "Action")
        );

        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<section class="main"><div class="article_content"><div class="detail_info"><ul>
                <li><b>Genre(s):</b><a href="/directory/0-drama-0-0-0-0/" title="drama">d</a></li><li><span id="show">Text</span></li></ul></div>
                <div class="chapter_content"><ul class="chapter_list"><li><a href="/manga/a/c002/">2</a><span>Two</span><span class="time">Jan 02,2024</span></li>
                <li><a href="/manga/a/c001/">1</a><span class="time">Today</span></li></ul></div></div></section>"#),
            )
            .unwrap();
        assert_eq!(m.tags.len(), 2);
        let c = m.chapters.unwrap();
        assert_eq!((c[1].title.as_deref(), c[1].number), (Some("Two"), 2.0));
        assert!(c[1].upload_date > 0 && c[0].upload_date > c[1].upload_date);

        let options = r#"<div class="page_select"><select><option value="/manga/a/c001/">1</option>
            <option value="/manga/a/c001/2.html">2</option><option value="/manga/a/c001/featured.html">F</option></select></div>"#;
        assert_eq!(p.parse_pages(&doc(&options.repeat(2))).len(), 2);
    }
}
