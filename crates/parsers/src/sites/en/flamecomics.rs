//! FlameComics. Port of `site/en/FlameComics.kt`.
//!
//! Upstream stopped working when the site put text novels (`novel_id` instead of
//! `series_id`) into its list; they are skipped here.

use futures::lock::Mutex;
use rustatsu_net::NetError;

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("FLAMECOMICS", "FlameComics", "en");

const DOMAINS: &[&str] = &["flamecomics.xyz"];

pub struct FlameComics {
    base: ParserBase,
    /// Next.js build id, part of every data address.
    build: Mutex<Option<String>>,
}

impl FlameComics {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            build: Mutex::new(None),
        }
    }

    async fn fetch_build(&self) -> Result<String> {
        static BUILD: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"/_next/static/([^/]+)/_buildManifest\.js").expect("regex"));
        let url = format!("https://{}/", self.domain());
        let page = self.base.web().get(&url).await?.text();
        find_group(&BUILD, &page).ok_or_else(|| Error::parse("Unable to find common prefix", url))
    }

    /// The build id and whether it was just looked up.
    async fn build(&self) -> Result<(String, bool)> {
        let mut build = self.build.lock().await;
        if let Some(id) = &*build {
            return Ok((id.clone(), false));
        }
        Ok((build.insert(self.fetch_build().await?).clone(), true))
    }

    /// `pageProps` of a data file. The build id changes with every update of the site, so a
    /// remembered one is looked up again when it is gone (upstream keeps the first).
    async fn data(&self, path: &str) -> Result<Value> {
        loop {
            let (id, is_fresh) = self.build().await?;
            match self.base.get_json(&format!("/_next/data/{id}/{path}")).await {
                Ok(mut json) => return Ok(json["pageProps"].take()),
                Err(Error::Net(NetError::Http { status, .. })) if status.as_u16() == 404 && !is_fresh => {
                    self.build.lock().await.take_if(|old| *old == id);
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn image_url(&self, series: &str, path: &str, width: u32) -> String {
        let domain = self.domain();
        let image = format!("https://cdn.{domain}/uploads/images/series/{series}/{path}");
        // Turns spaces in file names into `%20`, like OkHttp's `HttpUrl`.
        let image = url::Url::parse(&image).map_or(image, Into::into);
        format!(
            "https://{domain}/_next/image?url={}&w={width}&q=100",
            url_encoded(&image)
        )
    }

    fn tag(&self, name: &str) -> MangaTag {
        self.base.tag(name.to_lowercase().trim(), to_title_case(name))
    }

    /// `None` for text novels.
    fn parse_manga(&self, jo: &Value) -> Option<Manga> {
        let id = jo.str_or_null("series_id")?;
        let cover = jo.str_or_null("cover");
        let image = |width| cover.as_ref().map(|c| self.image_url(&id, c, width));
        // The title page now calls them `tags`.
        let tags = jo.arr("categories").or_else(|| jo.arr("tags"));
        Some(Manga {
            id: self.base.uid_from_id(id.parse().ok()?),
            alt_titles: strings(jo.arr("altTitles")).collect(),
            public_url: format!("https://{}/series/{id}", self.domain()),
            tags: strings(tags).map(|name| self.tag(&name)).collect(),
            state: match jo.str_or_null("status").unwrap_or_default().as_str() {
                // Upstream does not know the cancelled and upcoming ones.
                "Dropped" | "Cancelled" => Some(MangaState::Abandoned),
                "Completed" => Some(MangaState::Finished),
                "Hiatus" => Some(MangaState::Paused),
                "Ongoing" => Some(MangaState::Ongoing),
                "Coming Soon" => Some(MangaState::Upcoming),
                _ => None,
            },
            // A list by now; upstream would show its JSON text.
            authors: match &jo["author"] {
                Value::Array(names) => strings(Some(names)).collect(),
                _ => jo.str_or_null("author").into_iter().collect(),
            },
            large_cover_url: image(720),
            description: jo.str_or_null("description"),
            ..self.base.manga(&id, jo.str_or_null("title")?, image(384))
        })
    }

    fn parse_list(&self, json: &Value, filter: &MangaListFilter) -> Vec<Manga> {
        let has = |manga: &Manga, tag: &MangaTag| manga.tags.iter().any(|t| t.key == tag.key);
        let query = filter.query().map(simplify);
        let mut list: Vec<Manga> = json
            .arr("series")
            .into_iter()
            .flatten()
            .filter_map(|jo| self.parse_manga(jo))
            .filter(|m| filter.tags.iter().all(|t| has(m, t)))
            .filter(|m| !filter.tags_exclude.iter().any(|t| has(m, t)))
            .filter(|m| {
                query.as_deref().is_none_or(|q| {
                    std::iter::once(&m.title)
                        .chain(m.alt_titles.iter())
                        .any(|title| simplify(title).contains(q))
                })
            })
            .collect();
        list.sort_by(|a, b| a.title.cmp(&b.title));
        list
    }

    fn parse_details(&self, manga: &Manga, json: &Value) -> Result<Manga> {
        let fresh = self
            .parse_manga(&json["series"])
            .ok_or_else(|| Error::parse("Title not found", &manga.public_url))?;
        let series: i64 = fresh.url.parse().unwrap_or_default();
        let mut chapters: Vec<MangaChapter> = json
            .arr("chapters")
            .into_iter()
            .flatten()
            .map(|jo| MangaChapter {
                id: self
                    .base
                    .uid_from_id((series << 32) | (jo.long_or("chapter_id", 0) & 0xffff_ffff)),
                upload_date: jo.long_or("release_date", 0) * 1000,
                branch: jo.str_or_null("language"),
                ..self.base.chapter(
                    &format!("{series}?{}", jo.str_or_null("token").unwrap_or_default()),
                    // Was `name`.
                    jo.str_or_null("name").or_else(|| jo.str_or_null("title")),
                    jo.float_or("chapter", 0.0),
                )
            })
            .collect();
        chapters.reverse();
        Ok(Manga {
            id: manga.id,
            chapters: Some(chapters),
            ..fresh
        })
    }

    fn parse_pages(&self, series: &str, token: &str, json: &Value) -> Vec<MangaPage> {
        let mut images: Vec<(&String, String)> = json["chapter"]
            .obj("images")
            .into_iter()
            .flatten()
            .filter_map(|(i, jo)| Some((i, jo.str_or_null("name")?)))
            .collect();
        images.sort_by_key(|(i, _)| i.parse::<u32>().unwrap_or(u32::MAX));
        images
            .into_iter()
            .map(|(i, name)| MangaPage {
                id: self.base.uid(&format!("{i}|{token}")),
                preview: Some(self.image_url(series, &format!("{token}/{name}"), 128)),
                ..self
                    .base
                    .page(self.image_url(series, &format!("{token}/{name}"), 1920))
            })
            .collect()
    }
}

fn strings(items: Option<&Vec<Value>>) -> impl Iterator<Item = String> {
    items
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Text for the search: lower case letters, digits and spaces only.
fn simplify(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ')
        .collect()
}

#[async_trait]
impl MangaParser for FlameComics {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Alphabetical]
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

    /// The whole list is one file (upstream: `SinglePageMangaParser`).
    async fn get_list(
        &self,
        offset: usize,
        _order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        if offset > 0 {
            return Ok(Vec::new());
        }
        Ok(self.parse_list(&self.data("browse.json").await?, filter))
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        let last = link.path_segments()?.rfind(|s| !s.is_empty())?;
        last.parse::<u64>().ok().map(|id| id.to_string())
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let id = &manga.url;
        self.parse_details(manga, &self.data(&format!("series/{id}.json?id={id}")).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let (series, token) = chapter
            .url
            .split_once('?')
            .ok_or_else(|| Error::parse("Unknown chapter address", &chapter.url))?;
        let json = self
            .data(&format!("series/{series}/{token}.json?id={series}&token={token}"))
            .await?;
        Ok(self.parse_pages(series, token, &json))
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let json = self.data("browse.json").await?;
        Ok(FilterOptions {
            available_tags: self
                .parse_list(&json, &MangaListFilter::default())
                .into_iter()
                .flat_map(|m| m.tags)
                .collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::ctx;
    use serde_json::json;

    #[test]
    fn list_and_filters() {
        let p = FlameComics::new(ctx());
        let json = json!({ "series": [
            { "series_id": 7, "title": "B's Tale", "categories": ["Action", "School Life"], "author": ["X", ""], "status": "Ongoing", "cover": "thumbnail.webp" },
            { "novel_id": 5, "title": "Novel", "categories": ["Action"] },
            { "series_id": 8, "title": "A", "categories": ["Drama"], "author": [], "status": "Cancelled", "cover": "thumbnail.webp" }] });
        let all = p.parse_list(&json, &MangaListFilter::default());
        assert_eq!(
            all.iter().map(|m| m.title.as_str()).collect::<Vec<_>>(),
            ["A", "B's Tale"]
        );
        assert_eq!((all[1].url.as_str(), all[1].authors.len()), ("7", 1));
        assert_eq!(
            all[1].cover_url.as_deref(),
            Some(
                "https://flamecomics.xyz/_next/image?url=https%3A%2F%2Fcdn.flamecomics.xyz%2Fuploads%2Fimages%2Fseries%2F7%2Fthumbnail.webp&w=384&q=100"
            )
        );
        let search = MangaListFilter {
            query: Some("BS TALE".into()),
            tags: [p.tag("action")].into_iter().collect(),
            ..MangaListFilter::default()
        };
        assert_eq!(p.parse_list(&json, &search).len(), 1);
        let without = MangaListFilter {
            tags_exclude: [p.tag("Action")].into_iter().collect(),
            ..MangaListFilter::default()
        };
        assert_eq!(p.parse_list(&json, &without)[0].title, "A");
    }

    #[test]
    fn details_and_pages() {
        let p = FlameComics::new(ctx());
        let m = p
            .parse_details(
                &p.base.manga_stub("7"),
                &json!({ "series": { "series_id": 7, "title": "B", "altTitles": ["C"], "tags": ["Action"] },
                "chapters": [{ "chapter_id": 2, "chapter": "2.50", "title": "T", "release_date": 5, "token": "ab" },
                { "chapter_id": 1, "chapter": "1.00", "title": "", "release_date": 4, "token": "aa" }] }),
            )
            .unwrap();
        assert_eq!((m.alt_titles.len(), m.tags.len()), (1, 1));
        let c = m.chapters.unwrap();
        assert_eq!(
            (c[1].url.as_str(), c[1].number, c[1].upload_date),
            ("7?ab", 2.5, 5000)
        );
        assert_eq!((c[1].title.as_deref(), c[0].title.as_deref()), (Some("T"), None));
        let pages = p.parse_pages(
            "7",
            "ab",
            &json!({ "chapter": { "images": { "10": { "name": "k.jpg" }, "2": { "name": "c d.jpg" } } } }),
        );
        assert_eq!(
            pages[0].url,
            "https://flamecomics.xyz/_next/image?url=https%3A%2F%2Fcdn.flamecomics.xyz%2Fuploads%2Fimages%2Fseries%2F7%2Fab%2Fc%2520d.jpg&w=1920&q=100"
        );
    }
}
