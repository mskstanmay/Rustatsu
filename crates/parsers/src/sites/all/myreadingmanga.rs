//! MyReadingManga. Port of `site/all/MyReadingManga.kt`.
//!
//! Upstream also sends the name of an Android Chrome and a random `X-Requested-With` header to
//! get past the site's checks. Neither is ported: the user opens the website in the app's
//! browser window instead.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo =
    SourceInfo::new("MYREADINGMANGA", "MyReadingManga", "").content_type(ContentType::Hentai);

const DOMAINS: &[&str] = &["myreadingmanga.info"];

/// `(language tag, name in the site's filter)`.
const LANGUAGES: &[(&str, &str)] = &[
    ("en", "english"),
    ("fr", "french"),
    ("ja", "japanese"),
    ("zh", "chinese"),
    ("de", "german"),
    ("it", "italian"),
    ("ko", "korean"),
    ("zh-TW", "traditional-chinese"),
    ("es", "spanish"),
    ("pt", "portuguese"),
    ("ru", "russian"),
    ("tr", "turkish"),
    ("vi", "vietnamese"),
    ("ar", "arabic"),
    ("id", "bahasa"),
    ("th", "thai"),
    ("pl", "polish"),
    ("sv", "swedish"),
    ("nl", "flemish-dutch"),
    ("hu", "hungarian"),
    ("hi", "hindi"),
    ("he", "hebrew"),
    ("el", "greek"),
    ("fi", "finnish"),
    ("fil", "filipino"),
    ("da", "danish"),
    ("cs", "czech"),
    ("hr", "croatian"),
    ("bg", "bulgarian"),
    ("zh-HK", "cantonese"),
    ("fa", "persian"),
    ("sk", "slovak"),
    ("ro", "romanian"),
    ("no", "norwegian-bokmal"),
    ("ms", "malay"),
    ("lt", "lithuanian"),
];

pub struct MyReadingManga {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl MyReadingManga {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(18),
            date_format: DateFormat::new("MMMM dd, yyyy", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let mut url = format!("https://{}", self.domain());
        if page > 1 {
            url += &format!("/page/{page}");
        }
        url += "/?ep_sort=";
        url += match order {
            SortOrder::Newest => "date",
            SortOrder::NewestAsc => "date_asc",
            _ => "",
        };
        url += "&s=";
        if let Some(q) = filter.query() {
            // Upstream leaves the words as they are; "&" and "#" would end the search there.
            let words: Vec<String> = q.split_whitespace().map(url_encoded).collect();
            url += &words.join("+");
        }
        if let Some(name) = filter.locale.as_ref().and_then(language_name) {
            url += &format!("&ep_filter_lang={name}");
        }
        if let Some(state) = one_or_err(&filter.states)? {
            url += "&ep_filter_status=";
            url += match state {
                MangaState::Ongoing => "ongoing",
                MangaState::Finished => "completed",
                MangaState::Paused => "hiatus",
                MangaState::Abandoned => "dropped",
                _ => "",
            };
        }
        if !filter.tags.is_empty() {
            let keys: Vec<&str> = filter.tags.iter().map(|t| t.key.as_str()).collect();
            url += &format!("&ep_filter_genre={}", keys.join(","));
        }
        Ok(url)
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]").expect("regex"));
        doc.select("div.content-archive article.post:not(.category-video)")
            .into_iter()
            .filter_map(|el| {
                let a = el.select_first("h2.entry-title a")?;
                let text = a.text();
                let title = BRACKETS.replace_all(&text, "");
                let title = substring_before_last(&title, "(").trim();
                let cover = el
                    .select_first("a.entry-image-link img")
                    .and_then(|i| image_src(&i));
                Some(a.attr_as_relative_url("href").map(|url| Manga {
                    // The id is made from the full address.
                    id: self.base.uid(a.attr("href")),
                    public_url: a.attr_as_absolute_url_or_null("href").unwrap_or_default(),
                    ..self.base.manga(&url, title, cover)
                }))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Manga {
        let title = doc
            .select_first("h1.entry-title")
            .map_or_else(|| manga.title.clone(), |e| e.text());
        let alt_titles = paragraphs_after(doc, "p.alt-title-class", &["info-class", "chapter-class"]);
        let info = paragraphs_after(doc, "p.info-class", &["chapter-class", "alt-title-class"]);
        let description = non_empty(Some(info.join("\n\n")))
            .or_else(|| {
                let strong: Vec<String> = doc
                    .select("div.entry-content p strong")
                    .iter()
                    .map(Element::text)
                    .collect();
                non_empty(Some(strong.join("\n").trim().to_owned()))
            })
            .unwrap_or_else(|| title.clone());
        let author = doc
            .select("span.entry-tags a[href*=\"/tag/\"]")
            .iter()
            .map(Element::text)
            .find(|t| t.contains('(') && t.contains(')'))
            .unwrap_or_else(|| {
                substring_before(substring_after(&title, "["), "]")
                    .trim()
                    .to_owned()
            });
        let state = doc.select_first("a[href*=status]").map(|e| e.text());
        Manga {
            alt_titles: alt_titles.into_iter().collect(),
            description: Some(description),
            tags: doc
                .select("span.entry-terms:has(span:contains(Genre:)) a")
                .iter()
                .map(|a| {
                    let key = substring_before(substring_after_last(a.attr("href"), "/genre/"), "/");
                    let text = a.text();
                    self.base.tag(key, text.strip_suffix(',').unwrap_or(&text).trim())
                })
                .collect(),
            state: match state.as_deref() {
                Some("Ongoing") => Some(MangaState::Ongoing),
                Some("Completed") => Some(MangaState::Finished),
                Some("Hiatus") => Some(MangaState::Paused),
                Some("Dropped") => Some(MangaState::Abandoned),
                _ => None,
            },
            authors: non_empty(Some(author))
                .filter(|a| *a != title)
                .into_iter()
                .collect(),
            chapters: Some(self.parse_chapters(doc)),
            ..manga.clone()
        }
    }

    /// The site has no chapters, only numbered parts of one post.
    fn parse_chapters(&self, doc: &Document) -> Vec<MangaChapter> {
        let url = doc.url().as_str().trim_end_matches('/');
        let date = self
            .date_format
            .parse_safe(Some(&elements_text(&doc.select("time.entry-time"))));
        let name = doc.select_first("div.chapter-class").and_then(|start| {
            std::iter::successors(start.next_element_sibling(), Element::next_element_sibling)
                .take_while(|e| e.name() != "div")
                .find(|e| e.name() == "p" && e.text().to_lowercase().contains("chapter"))
                .map(|e| e.text())
        });
        let parts = doc
            .select("div.entry-pagination a.page-numbers, div.chapter-class .entry-pagination a.page-numbers")
            .iter()
            .filter_map(|a| a.text().parse::<u32>().ok())
            .max()
            .unwrap_or(1);
        if parts <= 1 {
            return vec![MangaChapter {
                upload_date: date,
                ..self
                    .base
                    .chapter(url, Some(name.unwrap_or_else(|| "Complete".into())), 1.0)
            }];
        }
        (1..=parts)
            .map(|i| {
                let title = match &name {
                    Some(name) if i == 1 => name.clone(),
                    Some(name) => name.replace('1', &i.to_string()),
                    None => format!("Chapter {i}"),
                };
                let part = if i == 1 {
                    url.to_owned()
                } else {
                    format!("{url}/{i}/")
                };
                MangaChapter {
                    id: self.base.uid(&format!("{url}/{i}")),
                    upload_date: date,
                    ..self.base.chapter(&part, Some(title), i as f32)
                }
            })
            .collect()
    }

    fn parse_pages(&self, doc: &Document) -> Vec<MangaPage> {
        let mut urls: Vec<String> = Vec::new();
        for img in doc.select("div.entry-content img.img-myreadingmanga, div.entry-content div > img") {
            // Upstream leaves these addresses out as advertisements.
            let is_ad = |src: &str| {
                ["GH-", "nucarnival", "/wp-content/uploads/202"]
                    .iter()
                    .any(|part| src.contains(part))
            };
            if let Some(src) = image_src(&img).filter(|src| !is_ad(src) && !urls.contains(src)) {
                urls.push(src);
            }
        }
        urls.into_iter().map(|url| self.base.page(url)).collect()
    }
}

/// Texts of the paragraphs between a heading and the next heading of another kind.
fn paragraphs_after(doc: &Document, heading: &str, ends: &[&str]) -> Vec<String> {
    let Some(start) = doc.select_first(heading) else {
        return Vec::new();
    };
    std::iter::successors(start.next_element_sibling(), Element::next_element_sibling)
        .take_while(|e| e.name() == "p" && !e.attr("class").split_whitespace().any(|c| ends.contains(&c)))
        .filter_map(|e| e.text_or_null())
        .collect()
}

fn image_src(img: &Element<'_>) -> Option<String> {
    let is_image = |name: &&&str| {
        [".jpg", ".png", ".jpeg", ".webp"]
            .iter()
            .any(|ext| img.attr(name).contains(ext))
    };
    let name = ["data-src", "data-cfsrc", "src"]
        .iter()
        .find(is_image)
        .unwrap_or(&"data-lazy-src");
    img.attr_as_absolute_url_or_null(name)
}

fn language_name(locale: &Locale) -> Option<&'static str> {
    let find = |tag: &str| LANGUAGES.iter().find(|(t, _)| *t == tag).map(|(_, name)| *name);
    find(locale.tag()).or_else(|| find(locale.language()))
}

#[async_trait]
impl MangaParser for MyReadingManga {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Newest, SortOrder::NewestAsc, SortOrder::Relevance]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_search_with_filters_supported: true,
            is_multiple_tags_supported: true,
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
        Ok(self.parse_pages(&self.base.get_doc(&chapter.url).await?))
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("h4.widget-title.widgettitle:contains(Genres) + .tagcloud a")
                .iter()
                .map(|a| {
                    let title = a.text();
                    self.base
                        .tag(last_path_segment(a.attr("href")), substring_before(&title, " ("))
                })
                .collect(),
            available_states: [
                MangaState::Ongoing,
                MangaState::Finished,
                MangaState::Paused,
                MangaState::Abandoned,
            ]
            .into(),
            available_content_rating: [ContentRating::Adult].into(),
            available_locales: LANGUAGES.iter().map(|(tag, _)| Locale::new(*tag)).collect(),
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
        let p = MyReadingManga::new(ctx());
        let filter = MangaListFilter {
            query: Some("a  b".into()),
            locale: Some(Locale::new("zh-TW")),
            states: [MangaState::Paused].into(),
            ..Default::default()
        };
        assert_eq!(
            p.list_url(2, SortOrder::Newest, &filter).unwrap(),
            "https://myreadingmanga.info/page/2/?ep_sort=date&s=a+b&ep_filter_lang=traditional-chinese&ep_filter_status=hiatus"
        );
        assert_eq!(language_name(&Locale::new("pt-BR")), Some("portuguese"));
        let list = p
            .parse_list(&doc(r#"<div class="content-archive"><article class="post"><h2 class="entry-title"><a href="https://site.test/a/">[Ann (Bee)] Title A [Eng] (Series)</a></h2><a class="entry-image-link"><img src="data:x" data-src="/a.jpg"></a></article>
                <article class="post category-video"><h2 class="entry-title"><a href="/v/">V</a></h2></article></div>"#))
            .unwrap();
        assert_eq!((list.len(), list[0].title.as_str()), (1, "Title A"));
        assert_eq!(list[0].id, p.base.uid("https://site.test/a/"));
        assert_eq!(list[0].cover_url.as_deref(), Some("https://site.test/a.jpg"));

        let m = p.parse_details(
            &list[0],
            &doc(r#"<h1 class="entry-title">[Ann (Bee)] Title A</h1><time class="entry-time">March 05, 2024</time>
                <div class="entry-content"><p class="info-class">Info</p><p>One</p><p>Two</p><p class="alt-title-class">Alt</p><p>Other</p><div class="chapter-class">
                <div class="entry-pagination"><a class="page-numbers">2</a><a class="page-numbers">3</a></div></div><p>Chapter 1</p></div>
                <span class="entry-terms"><span>Genre:</span><a href="https://site.test/genre/drama/">Drama,</a></span><a href="/status/completed/">Completed</a>"#),
        );
        assert_eq!(m.description.as_deref(), Some("One\n\nTwo"));
        assert_eq!(m.alt_titles[0], "Other");
        assert_eq!(m.authors[0], "Ann (Bee)");
        assert_eq!(
            (m.tags[0].key.as_str(), m.tags[0].title.as_str()),
            ("drama", "Drama")
        );
        assert_eq!(m.state, Some(MangaState::Finished));
        let c = m.chapters.unwrap();
        assert_eq!((c.len(), c[0].url.as_str()), (3, "https://site.test/page"));
        assert_eq!(
            (c[2].url.as_str(), c[2].title.as_deref()),
            ("https://site.test/page/3/", Some("Chapter 3"))
        );
        assert_eq!(c[2].id, p.base.uid("https://site.test/page/3"));
        assert_eq!(c[0].upload_date, 1_709_596_800_000);
        let single = p.parse_chapters(&doc(""));
        assert_eq!(single[0].title.as_deref(), Some("Complete"));
    }

    #[test]
    fn pages_skip_ads_and_repeats() {
        let p = MyReadingManga::new(ctx());
        let pages = p.parse_pages(&doc(
            r#"<div class="entry-content"><div><img data-lazy-src="/x/1.jpg"></div><img class="img-myreadingmanga" src="/x/2.png"><div><img src="/x/2.png"><img src="/x/GH-ad.jpg"></div></div>"#,
        ));
        let urls: Vec<_> = pages.iter().map(|p| p.url.as_str()).collect();
        assert_eq!(urls, ["https://site.test/x/1.jpg", "https://site.test/x/2.png"]);
    }
}
