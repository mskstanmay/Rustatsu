//! RocksManga. Replaces `site/madara/ar/RocksManga.kt`: the site left WordPress for an own
//! platform on rocksmanga.com in 2026, so only the shape of upstream's parser is left. The
//! addresses (`/manga/<slug>`), and with them the ids, are the ones upstream makes from the
//! new pages.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("ROCKSMANGA", "RocksManga", "ar");

const DOMAINS: &[&str] = &["rocksmanga.com"];

const STATES: &[(MangaState, &str, &str)] = &[
    (MangaState::Ongoing, "releasing", "مستمر"),
    (MangaState::Finished, "completed", "مكتمل"),
    (MangaState::Paused, "on_hold", "متوقف"),
    (MangaState::Abandoned, "canceled", "ملغى"),
];

const TYPES: &[(ContentType, &str)] = &[
    (ContentType::Manga, "manga"),
    (ContentType::Manhua, "manhua"),
    (ContentType::Manhwa, "manhwa"),
    (ContentType::Comics, "comic"),
];

pub struct RocksManga {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl RocksManga {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(24),
            date_format: DateFormat::new("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> String {
        let sort = match order {
            SortOrder::Alphabetical => "alphabetical",
            SortOrder::Popularity => "most_viewed",
            SortOrder::Rating => "highest_rated",
            SortOrder::Newest => "new",
            _ => "recently_updated",
        };
        // Without a type the site also lists text novels.
        let types: Vec<&str> = TYPES
            .iter()
            .filter(|(t, _)| filter.types.is_empty() || filter.types.contains(t))
            .map(|(_, name)| *name)
            .collect();
        let states: Vec<&str> = STATES
            .iter()
            .filter(|(s, ..)| filter.states.contains(s))
            .map(|(_, name, _)| *name)
            .collect();
        let keys = |tags: &OrderedSet<MangaTag>| {
            let keys: Vec<&str> = tags.iter().map(|t| t.key.as_str()).collect();
            keys.join(",")
        };
        let mut url = format!("/browse?page={page}&sort={sort}&type={}", types.join(","));
        for (name, value) in [
            ("status", states.join(",")),
            ("genre", keys(&filter.tags)),
            ("genre_exclude", keys(&filter.tags_exclude)),
            ("search", filter.query().map(url_encoded).unwrap_or_default()),
        ] {
            if !value.is_empty() {
                url += &format!("&{name}={value}");
            }
        }
        if filter.tags.len() > 1 {
            url += "&must_match_all=true";
        }
        url
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div.original.card-lg div.unit")
            .into_iter()
            .map(|unit| {
                let poster = unit.select_first_or_err("a.poster")?;
                let title = unit
                    .select_first("div.info > a")
                    .map(|a| a.text())
                    .unwrap_or_default();
                Ok(self.base.manga(
                    &poster.attr_as_relative_url("href")?,
                    title,
                    poster.select_first("img").and_then(|img| img.src()),
                ))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let info = doc.select_first_or_err("div.info")?;
        let cover = doc.select_first("div.poster img").and_then(|img| img.src());
        let state = info.select_first("p").map(|p| p.text());
        let rating = doc
            .select_first("[data-score]")
            .and_then(|e| e.attr("data-score").parse::<f32>().ok())
            .filter(|r| *r > 0.0);
        let text = |css: &str| info.select_first(css).and_then(|e| e.text_or_null());
        Ok(Manga {
            title: text("h1").unwrap_or_else(|| manga.title.clone()),
            alt_titles: text("h6").into_iter().collect(),
            large_cover_url: cover.clone(),
            cover_url: cover.or_else(|| manga.cover_url.clone()),
            description: info.select_first("div.description .text").map(|e| e.html()),
            tags: doc
                .select("div.meta a[href*=\"genre=\"]")
                .iter()
                .map(|a| self.base.tag(substring_after(a.attr("href"), "genre="), a.text()))
                .collect(),
            state: STATES
                .iter()
                .find(|(.., name)| state.as_deref() == Some(name))
                .map(|(s, ..)| *s),
            rating: rating.map_or(RATING_UNKNOWN, |r| r / 10.0),
            chapters: Some(self.parse_chapters(&manga.url, &page_data(doc))?),
            ..manga.clone()
        })
    }

    /// The page itself only shows the newest chapters' relative dates; the data behind it
    /// has all of them, exactly.
    fn parse_chapters(&self, manga_url: &str, data: &str) -> Result<Vec<MangaChapter>> {
        let items = json_field(data, "chapters").unwrap_or_default();
        map_chapters(items.as_array().map_or(&[][..], |a| a), false, |i, jo| {
            let Some(number) = jo.str_or_null("number") else {
                return Ok(None);
            };
            Ok(Some(MangaChapter {
                upload_date: self
                    .date_format
                    .parse_safe(jo.str_or_null("created_at").as_deref()),
                scanlator: jo["uploader"].str_or_null("display_name"),
                ..self.base.chapter(
                    &format!("{manga_url}/chapter/{number}"),
                    jo.str_or_null("title"),
                    number.parse().unwrap_or(i as f32 + 1.0),
                )
            }))
        })
    }

    /// The page itself only has the first two images.
    fn parse_pages(&self, chapter_url: &str, data: &str) -> Result<Vec<MangaPage>> {
        let pages =
            json_field(data, "pages").ok_or_else(|| Error::parse("Page list not found", chapter_url))?;
        Ok(pages
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|url| match url.strip_prefix("/storage/") {
                Some(path) => self.base.page(format!("https://cdn.{}/{path}", self.domain())),
                None => self.base.page(self.base.absolute_url(url)),
            })
            .collect())
    }

    fn parse_genres(&self, data: &str) -> OrderedSet<MangaTag> {
        json_field(data, "genres")
            .unwrap_or_default()
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|jo| Some(self.base.tag(jo.str_or_null("slug")?, jo.str_or_null("name")?)))
            .collect()
    }
}

/// The data Next.js embeds in a page, spread over the string arguments of several scripts.
fn page_data(doc: &Document) -> String {
    static PUSH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"^\s*self\.__next_f\.push\(\[1,(".*")\]\)\s*$"#).expect("regex"));
    doc.select("script")
        .iter()
        .filter_map(|script| find_group(&PUSH, &script.data()))
        .filter_map(|text| serde_json::from_str::<String>(&text).ok())
        .collect()
}

/// The first array called `name` in `data`.
fn json_field(data: &str, name: &str) -> Option<Value> {
    let (_, rest) = data.split_once(&format!("\"{name}\":["))?;
    let rest = &data[data.len() - rest.len() - 1..];
    serde_json::Deserializer::from_str(rest).into_iter().next()?.ok()
}

#[async_trait]
impl MangaParser for RocksManga {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Alphabetical,
            SortOrder::Popularity,
            SortOrder::Rating,
            SortOrder::Newest,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
            is_tags_exclusion_supported: true,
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
        let list = self.parse_list(&self.base.get_doc(&self.list_url(page, order, filter)).await?)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let data = page_data(&self.base.get_doc(&chapter.url).await?);
        self.parse_pages(&chapter.url, &data)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_tags: self.parse_genres(&page_data(&self.base.get_doc("/browse").await?)),
            available_states: STATES.iter().map(|(s, ..)| *s).collect(),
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
    fn list_and_details() {
        let p = RocksManga::new(ctx());
        let list = p
            .parse_list(&doc(
                r#"<div class="original card-lg"><div class="unit"><a class="poster" href="/manga/a"><img src="/c.webp"></a>
                <div class="info"><div><span class="type">مانجا</span></div><a href="/manga/a">A</a></div></div></div>"#,
            ))
            .unwrap();
        assert_eq!((list[0].url.as_str(), list[0].title.as_str()), ("/manga/a", "A"));
        // The data can be cut anywhere, also inside a word.
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<div class="info"><p>مكتمل</p><h1>A</h1><h6>B</h6><div class="description"><div class="text short">D</div></div></div>
                <div class="meta"><a href="/browse?genre=drama">دراما</a></div><div class="rating-box" data-score="9"></div>
                <script>self.__next_f.push([1,"x:{\"chapters\":[{\"id\":1,\"number\":\"1\",\"title\":null,\"created_at\":\"2024-01-02T03:04:05.000Z\",\"uplo"])</script>
                <script>self.__next_f.push([1,"ader\":{\"display_name\":\"u\"}},{\"id\":2,\"number\":\"22.1\",\"title\":\"T\"}],\"y\":1}"])</script>"#),
            )
            .unwrap();
        assert_eq!((m.state, m.rating), (Some(MangaState::Finished), 0.9));
        assert_eq!(m.tags[0].key, "drama");
        let c = m.chapters.unwrap();
        assert_eq!(
            (c[0].upload_date, c[0].scanlator.as_deref()),
            (1_704_164_645_000, Some("u"))
        );
        assert_eq!((c[1].url.as_str(), c[1].number), ("/manga/a/chapter/22.1", 22.1));
    }

    #[test]
    fn pages_and_genres() {
        let p = RocksManga::new(ctx());
        let pages = p
            .parse_pages(
                "",
                r#"{"pages":["/storage/chapters/1/pages/1.webp?ver=2","https://old.test/2.webp"],"x":1}"#,
            )
            .unwrap();
        assert_eq!(
            pages[0].url,
            "https://cdn.rocksmanga.com/chapters/1/pages/1.webp?ver=2"
        );
        assert_eq!(pages[1].url, "https://old.test/2.webp");
        assert!(p.parse_pages("", "{}").is_err());
        let genres = p.parse_genres(r#""genres":[{"id":1,"name":"أكشن","slug":"action"}],"x":1"#);
        assert_eq!(genres[0].key, "action");
    }
}
