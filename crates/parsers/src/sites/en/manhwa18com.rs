//! Manhwa18.com (HTML). Port of `site/en/Manhwa18Com.kt`.
//!
//! Deviation: upstream labels the results with another source (`MANHWA18`), so its
//! titles open in the wrong parser. Here they keep their own source name.

use std::collections::HashMap;

use futures::lock::Mutex;

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo =
    SourceInfo::new("MANHWA18COM", "Manhwa18.com", "en").content_type(ContentType::Hentai);

const DOMAINS: &[&str] = &["manhwa18.com"];

pub struct Manhwa18Com {
    base: ParserBase,
    paged: PagedState,
    /// Lowercase genre name -> tag (`tagsMap`).
    tags: Mutex<Option<HashMap<String, MangaTag>>>,
}

impl Manhwa18Com {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(18),
            tags: Mutex::new(None),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let keys =
            |tags: &OrderedSet<MangaTag>| tags.iter().map(|t| t.key.as_str()).collect::<Vec<_>>().join(",");
        let mut url = format!("https://{}/tim-kiem?page={page}", self.domain());
        if let Some(q) = &filter.query {
            url += &format!("&q={}", url_encoded(q));
        }
        url += &format!(
            "&accept_genres={}&reject_genres={}&sort={}",
            keys(&filter.tags),
            keys(&filter.tags_exclude),
            match order {
                SortOrder::Alphabetical => "az",
                SortOrder::AlphabeticalDesc => "za",
                SortOrder::Popularity => "top",
                SortOrder::Newest => "new",
                SortOrder::Rating => "like",
                _ => "update",
            }
        );
        if let Some(state) = one_or_err(&filter.states)? {
            url += "&status=";
            url += match state {
                MangaState::Ongoing => "1",
                MangaState::Finished => "3",
                MangaState::Paused => "2",
                _ => "",
            };
        }
        Ok(url)
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        let domain = self.domain();
        doc.select(".card-body .thumb-item-flow")
            .into_iter()
            .map(|item| {
                let a = item.select_first_or_err(".thumb_attr.series-title > a")?;
                let url = a.attr_as_absolute_url("href")?;
                let cover = item
                    .select_first("div.img-in-ratio")
                    .map(|e| e.attr_as_absolute_url("data-bg"))
                    .transpose()?;
                Ok(Manga {
                    public_url: url.clone(),
                    ..self.base.manga(&to_relative_url(&url, &domain), a.text(), cover)
                })
            })
            .collect()
    }

    fn parse_details(
        &self,
        manga: &Manga,
        doc: &Document,
        known: &HashMap<String, MangaTag>,
    ) -> Result<Manga> {
        let domain = self.domain();
        let info = doc.select_first("div.series-information");
        let row = |css: &str| info.and_then(|i| i.select_first(css)).and_then(|e| e.parent());
        let author = row(".info-name:contains(Author)").map(|r| {
            r.select("a")
                .iter()
                .map(Element::text)
                .collect::<Vec<_>>()
                .join(", ")
        });
        let state = row(".info-name:contains(Status)")
            .and_then(|r| r.select_first("a"))
            .and_then(|a| match a.text().to_lowercase().as_str() {
                "on going" => Some(MangaState::Ongoing),
                "completed" => Some(MangaState::Finished),
                "on hold" => Some(MangaState::Paused),
                _ => None,
            });
        let alt = row("b:contains(Other names)").map(|r| {
            let t = r.own_text();
            t.strip_prefix(": ").map(str::to_owned).unwrap_or(t)
        });
        Ok(Manga {
            alt_titles: non_empty(alt).into_iter().collect(),
            authors: non_empty(author).into_iter().collect(),
            description: doc
                .select_first(".series-summary .summary-content")
                .map(|e| e.html()),
            tags: row(".info-name:contains(Genre)")
                .map(|r| r.select("a"))
                .unwrap_or_default()
                .iter()
                .filter_map(|a| known.get(&a.text().to_lowercase()).cloned())
                .collect(),
            state,
            chapters: Some(map_chapters(
                &doc.select(".card-body > .list-chapters > a"),
                true,
                |i, a| {
                    let Some(url) = a.attr_as_absolute_url_or_null("href") else {
                        return Ok(None);
                    };
                    let time = a.select_first(".chapter-time").map(|e| e.text());
                    Ok(Some(MangaChapter {
                        upload_date: time.as_deref().map_or(0, parse_upload_date),
                        ..self.base.chapter(
                            &to_relative_url(&url, &domain),
                            a.select_first(".chapter-name").and_then(|e| e.text_or_null()),
                            i as f32 + 1.0,
                        )
                    }))
                },
            )?),
            ..manga.clone()
        })
    }

    async fn tags(&self) -> Result<HashMap<String, MangaTag>> {
        let mut cache = self.tags.lock().await;
        if let Some(tags) = cache.as_ref() {
            return Ok(tags.clone());
        }
        let doc = self
            .base
            .get_doc(&format!("https://{}/tim-kiem?q=", self.domain()))
            .await?;
        let tags: HashMap<_, _> = doc
            .select("[data-genre-id]")
            .into_iter()
            .map(|e| {
                let name = e.text();
                (
                    name.to_lowercase(),
                    self.base.tag(e.attr("data-genre-id"), to_title_case(&name)),
                )
            })
            .collect();
        *cache = Some(tags.clone());
        Ok(tags)
    }
}

/// `"3 days ago"`.
fn parse_upload_date(text: &str) -> i64 {
    let words: Vec<&str> = text.split(' ').collect();
    let [n, unit, _] = words.as_slice() else { return 0 };
    let Ok(n) = n.parse() else { return 0 };
    let unit = match *unit {
        "minute" | "minutes" => Unit::Minute,
        "hour" | "hours" => Unit::Hour,
        "day" | "days" => Unit::Day,
        "week" | "weeks" => Unit::Week,
        "month" | "months" => Unit::Month,
        "year" | "years" => Unit::Year,
        _ => return 0,
    };
    time_ago(n, unit)
}

#[async_trait]
impl MangaParser for Manhwa18Com {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Popularity,
            SortOrder::Alphabetical,
            SortOrder::Newest,
            SortOrder::Rating,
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
        let list = self.parse_list(&self.base.get_doc(&self.list_url(page, order, filter)?).await?)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let tags = self.tags().await?;
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?, &tags)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        Ok(self
            .base
            .get_doc(&chapter.url)
            .await?
            .select_first_or_err("#chapter-content")?
            .select("img")
            .into_iter()
            .filter_map(|i| {
                i.attr_as_relative_url_or_null("data-src")
                    .or_else(|| i.attr_as_relative_url_or_null("src"))
            })
            .map(|url| self.base.page(url))
            .collect())
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_tags: self.tags().await?.into_values().collect(),
            available_states: [MangaState::Ongoing, MangaState::Finished, MangaState::Paused].into(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn details() {
        let p = Manhwa18Com::new(ctx());
        let known = HashMap::from([("drama".to_owned(), p.base.tag("7", "Drama"))]);
        let m = p
            .parse_details(
                &p.base.manga_stub("/manga/a"),
                &doc(r#"<div class="series-information"><div><b>Other names</b>: Alias</div>
                <div><span class="info-name">Genre(s):</span><a>Drama</a><a>Unknown</a></div>
                <div><span class="info-name">Status:</span><a>On going</a></div></div>
                <div class="card-body"><ul class="list-chapters"><a href="https://manhwa18.com/manga/a/2"><div class="chapter-name">Two</div>
                <div class="chapter-time">3 days ago</div></a><a href="https://manhwa18.com/manga/a/1"></a></ul></div>"#),
                &known,
            )
            .unwrap();
        assert_eq!(m.tags.len(), 1);
        assert_eq!(m.state, Some(MangaState::Ongoing));
        assert_eq!(m.alt_titles.first().map(String::as_str), Some("Alias"));
        let c = m.chapters.unwrap();
        assert_eq!(c[0].url, "/manga/a/1");
        assert_eq!(c[1].title.as_deref(), Some("Two"));
        assert!(c[1].upload_date > 0);
        assert_eq!(c[1].source, "MANHWA18COM");
    }
}
