//! MangaKatana (HTML). Port of `site/en/MangaKatana.kt` of kotatsu-parsers-redo.

use rustatsu_net::NetError;

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("MANGAKATANA", "MangaKatana", "en");

const STATES: &[(MangaState, &str)] = &[
    (MangaState::Ongoing, "ongoing"),
    (MangaState::Finished, "completed"),
    (MangaState::Abandoned, "cancelled"),
];
#[rustfmt::skip]
const GENRES: &[(&str, &str)] = &[
    ("4 koma", "4-koma"), ("Action", "action"), ("Adult", "adult"), ("Adventure", "adventure"),
    ("Artbook", "artbook"), ("Award winning", "award-winning"), ("Comedy", "comedy"), ("Cooking", "cooking"),
    ("Doujinshi", "doujinshi"), ("Drama", "drama"), ("Ecchi", "ecchi"), ("Erotica", "erotica"),
    ("Fantasy", "fantasy"), ("Gender Bender", "gender-bender"), ("Gore", "gore"), ("Harem", "harem"),
    ("Historical", "historical"), ("Horror", "horror"), ("Isekai", "isekai"), ("Josei", "josei"),
    ("Loli", "loli"), ("Manhua", "manhua"), ("Manhwa", "manhwa"), ("Martial Arts", "martial-arts"),
    ("Mecha", "mecha"), ("Medical", "medical"), ("Music", "music"), ("Mystery", "mystery"),
    ("One shot", "one-shot"), ("Overpowered MC", "overpowered-mc"), ("Psychological", "psychological"),
    ("Reincarnation", "reincarnation"), ("Romance", "romance"), ("School Life", "school-life"),
    ("Sci-fi", "sci-fi"), ("Seinen", "seinen"), ("Sexual violence", "sexual-violence"), ("Shota", "shota"),
    ("Shoujo", "shoujo"), ("Shoujo Ai", "shoujo-ai"), ("Shounen", "shounen"), ("Shounen Ai", "shounen-ai"),
    ("Slice of Life", "slice-of-life"), ("Sports", "sports"), ("Super power", "super-power"),
    ("Supernatural", "supernatural"), ("Survival", "survival"), ("Time Travel", "time-travel"),
    ("Tragedy", "tragedy"), ("Webtoon", "webtoon"), ("Yaoi", "yaoi"), ("Yuri", "yuri"),
];

static ARRAY_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"data-src['"],\s*(\w+)"#).unwrap());
static ARRAYS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"var\s+(\w+)\s*=\s*\[([^\[]*?)\]").unwrap());
static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new("'([^']+)'").unwrap());
static NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:chapter|ch\.?)\s*([0-9]+(?:\.[0-9]+)?)").unwrap());

pub struct MangaKatana {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl MangaKatana {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, &["mangakatana.com"]),
            paged: PagedState::new(20),
            date_format: DateFormat::new("MMM-dd-yyyy", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> String {
        if let Some(query) = filter.query() {
            return format!("/page/{page}?search={}&search_by=book_name", url_encoded(query));
        }
        if filter.is_empty() && order == SortOrder::Updated {
            return format!("/page/{page}");
        }
        let by = match order {
            SortOrder::Newest => "new",
            SortOrder::Alphabetical => "az",
            _ => "latest",
        };
        let mut url = format!("/manga/page/{page}?filter=1&include_mode=and&order={by}");
        for (name, tags) in [("include", &filter.tags), ("exclude", &filter.tags_exclude)] {
            if !tags.is_empty() {
                let keys: Vec<&str> = tags.iter().map(|t| t.key.as_str()).collect();
                url += &format!("&{name}={}", keys.join("_"));
            }
        }
        let state = filter.states.iter().next();
        if let Some((_, name)) = STATES.iter().find(|(s, _)| Some(s) == state) {
            url += &format!("&status={name}");
        }
        url
    }

    fn parse_list(&self, doc: &Document) -> Vec<Manga> {
        // The site answers a search with a single hit with the page of that title. Upstream shows
        // nothing then.
        if doc.select_first("div#book_list").is_none()
            && let Some(title) = doc.select_first("h1.heading")
            && doc.url().path().starts_with("/manga/")
        {
            return vec![self.base.manga(doc.url().path(), title.text(), cover(doc))];
        }
        doc.select("div#book_list > div.item")
            .into_iter()
            .filter_map(|item| {
                let a = item.select_first("div.text > h3 > a")?;
                let cover = item
                    .select_first("img")
                    .and_then(|img| img.attr_as_absolute_url_or_null("src"));
                Some(
                    self.base
                        .manga(&a.attr_as_relative_url_or_null("href")?, a.own_text(), cover),
                )
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let status = elements_text(&doc.select(".value.status")).to_lowercase();
        let description: Vec<String> = doc.select(".summary > p").iter().map(|p| p.html()).collect();
        Ok(Manga {
            title: doc
                .select_first("h1.heading")
                .map_or_else(|| manga.title.clone(), |h| h.text()),
            // Upstream keeps the names as one text and repeats them in the description.
            alt_titles: elements_text(&doc.select(".alt_name"))
                .split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
            description: non_empty(Some(description.join("<br>"))),
            state: STATES
                .iter()
                .find(|(_, name)| status.contains(name))
                .map(|(s, _)| *s),
            tags: doc
                .select(".genres > a")
                .iter()
                .map(|a| self.base.tag(last_path_segment(a.attr("href")), a.text()))
                .collect(),
            authors: doc.select(".author").iter().map(|a| a.text()).collect(),
            cover_url: cover(doc).or_else(|| manga.cover_url.clone()),
            chapters: Some(self.parse_chapters(doc)?),
            ..manga.clone()
        })
    }

    fn parse_chapters(&self, doc: &Document) -> Result<Vec<MangaChapter>> {
        map_chapters(&doc.select("tr:has(.chapter)"), true, |i, row| {
            let Some(a) = row.select_first("a") else {
                return Ok(None);
            };
            let name = a.text();
            let number = find_group(&NUMBER, &name)
                .and_then(|n| n.parse().ok())
                .unwrap_or(i as f32 + 1.0);
            let date = elements_text(&row.select(".update_time"));
            Ok(Some(MangaChapter {
                upload_date: self.date_format.parse_safe(Some(&date)),
                ..self
                    .base
                    .chapter(&a.attr_as_relative_url("href")?, Some(name), number)
            }))
        })
    }

    /// The images are in a script, in an array whose name changes. A second array is a decoy.
    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        let missing = || Error::parse("Cannot find chapter pages", doc.url().as_str());
        let script = doc
            .select_first("script:containsData(data-src)")
            .ok_or_else(missing)?
            .data();
        let name = find_group(&ARRAY_NAME, &script).ok_or_else(missing)?;
        let images = ARRAYS
            .captures_iter(&script)
            .find(|c| c[1] == name)
            .ok_or_else(missing)?;
        Ok(QUOTED
            .captures_iter(&images[2])
            .map(|c| self.base.page(&c[1]))
            .collect())
    }
}

fn cover(doc: &Document) -> Option<String> {
    doc.select_first("div.media div.cover img")?
        .attr_as_absolute_url_or_null("src")
}

#[async_trait]
impl MangaParser for MangaKatana {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Updated, SortOrder::Newest, SortOrder::Alphabetical]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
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
        let list = match self.base.get_doc(&self.list_url(page, order, filter)).await {
            Ok(doc) => self.parse_list(&doc),
            // A search without a result leads to a page that does not exist. Upstream shows an error.
            Err(Error::Net(NetError::NotFound { .. })) if filter.query().is_some() => Vec::new(),
            Err(e) => return Err(e),
        };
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
        Ok(FilterOptions {
            available_tags: static_tags(&self.base, GENRES),
            available_states: STATES.iter().map(|(s, _)| *s).collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn list_details_and_chapters() {
        let p = MangaKatana::new(ctx());
        let list = p.parse_list(&doc(
            r#"<div id="book_list"><div class="item"><div class="media"><img src="https://mangakatana.com/c.jpg"></div>
            <div class="text"><h3 class="title"><a href="/manga/a.1">A</a><span> - Update chapter 2</span></h3></div></div></div>"#,
        ));
        assert_eq!(
            (list[0].url.as_str(), list[0].title.as_str()),
            ("/manga/a.1", "A")
        );
        assert_eq!(
            list[0].cover_url.as_deref(),
            Some("https://mangakatana.com/c.jpg")
        );
        let m = p
            .parse_details(&list[0], &doc(
                r#"<h1 class="heading">A!</h1><div class="alt_name">B ; C</div><a class="author" href="/author/n.1">N</a>
                <div class="genres"><a href="https://mangakatana.com/genre/slice-of-life">Slice of Life</a></div>
                <div class="value status ongoing">Ongoing</div><div class="summary"><div>Description</div><p>D</p></div>
                <table><tr><td><div class="chapter"><a href="/manga/a.1/c2">Chapter 2.5: X</a></div></td><td><div class="update_time">Dec-26-2026</div></td></tr>
                <tr><td><div class="chapter"><a href="/manga/a.1/c1">Prologue</a></div></td><td></td></tr></table>"#,
            ))
            .unwrap();
        assert_eq!((m.title.as_str(), m.alt_titles.len()), ("A!", 2));
        assert_eq!(
            (m.state, m.description.as_deref()),
            (Some(MangaState::Ongoing), Some("D"))
        );
        assert_eq!(m.tags[0].key, "slice-of-life");
        let c = m.chapters.unwrap();
        assert_eq!((c[0].number, c[1].number), (1.0, 2.5));
        assert_eq!(c[1].upload_date, 1_798_243_200_000);
    }

    #[test]
    fn pages_come_from_the_array_the_script_uses() {
        let p = MangaKatana::new(ctx());
        let page = doc(
            r"<script>var ytaw=['https://i.test/no.jpg',];var thzq=['https://i.test/1.jpg','https://i.test/2.jpg',];$(x).attr('data-src', thzq[i]);</script>",
        );
        let urls: Vec<_> = p.parse_pages(&page).unwrap().into_iter().map(|p| p.url).collect();
        assert_eq!(urls, ["https://i.test/1.jpg", "https://i.test/2.jpg"]);
        assert!(p.parse_pages(&doc("<p></p>")).is_err());
    }

    #[test]
    fn addresses() {
        let p = MangaKatana::new(ctx());
        let filter = MangaListFilter {
            tags: [p.base.tag("action", ""), p.base.tag("sci-fi", "")]
                .into_iter()
                .collect(),
            states: [MangaState::Finished].into_iter().collect(),
            ..MangaListFilter::default()
        };
        assert_eq!(
            p.list_url(2, SortOrder::Newest, &filter),
            "/manga/page/2?filter=1&include_mode=and&order=new&include=action_sci-fi&status=completed"
        );
        assert_eq!(
            p.list_url(1, SortOrder::Updated, &MangaListFilter::default()),
            "/page/1"
        );
    }
}
