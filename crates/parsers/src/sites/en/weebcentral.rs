//! Weeb Central (HTML). Port of `site/en/WeebCentral.kt`.
//!
//! Not ported: the optional sign-in (`MangaParserAuthProvider`).

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("WEEBCENTRAL", "Weeb Central", "en");

const DOMAINS: &[&str] = &["weebcentral.com"];

pub struct WeebCentral {
    base: ParserBase,
    date_format: DateFormat,
}

impl WeebCentral {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            date_format: DateFormat::new("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", "en"),
        }
    }

    fn list_url(&self, offset: usize, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        static SYMBOLS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-zA-Z0-9\s]").expect("regex"));
        let unsupported = |what: &str| Error::Unsupported(format!("unsupported {what}"));
        let mut q: Vec<(&str, String)> = vec![("limit", "32".into()), ("offset", offset.to_string())];
        if let Some(query) = &filter.query {
            let clean = SYMBOLS.replace_all(query, " ");
            q.push(("text", clean.split_whitespace().collect::<Vec<_>>().join(" ")));
        }
        let (sort, direction) = match order {
            SortOrder::Relevance => ("Best Match", "Ascending"),
            SortOrder::Alphabetical => ("Alphabet", "Ascending"),
            SortOrder::AlphabeticalDesc => ("Alphabet", "Descending"),
            SortOrder::Popularity => ("Popularity", "Descending"),
            SortOrder::PopularityAsc => ("Popularity", "Ascending"),
            SortOrder::Rating => ("Subscribers", "Descending"),
            SortOrder::RatingAsc => ("Subscribers", "Ascending"),
            SortOrder::Added => ("Recently Added", "Descending"),
            SortOrder::AddedAsc => ("Recently Added", "Ascending"),
            SortOrder::Updated => ("Latest Updates", "Descending"),
            SortOrder::UpdatedAsc => ("Latest Updates", "Ascending"),
            _ => return Err(unsupported("order")),
        };
        q.push(("sort", sort.into()));
        q.push(("order", direction.into()));
        q.push(("official", "Any".into()));
        q.push(("anime", "Any".into()));
        let rating = &filter.content_rating;
        let (safe, suggestive) = (
            rating.contains(&ContentRating::Safe),
            rating.contains(&ContentRating::Suggestive),
        );
        q.push((
            "adult",
            match (safe, suggestive) {
                _ if rating.is_empty() => "Any",
                (true, true) => "Any",
                (true, false) => "False",
                (false, true) => "True",
                (false, false) => return Err(unsupported("content rating")),
            }
            .into(),
        ));
        for state in &filter.states {
            let v = match state {
                MangaState::Ongoing => "Ongoing",
                MangaState::Finished => "Complete",
                MangaState::Abandoned => "Canceled",
                MangaState::Paused => "Hiatus",
                _ => return Err(unsupported("state")),
            };
            q.push(("included_status", v.into()));
        }
        for t in &filter.types {
            let v = match t {
                ContentType::Manga => "Manga",
                ContentType::Manhwa => "Manhwa",
                ContentType::Manhua => "Manhua",
                ContentType::Comics => "OEL",
                _ => return Err(unsupported("type")),
            };
            q.push(("included_type", v.into()));
        }
        q.extend(filter.tags.iter().map(|t| ("included_tag", t.key.clone())));
        q.extend(
            filter
                .tags_exclude
                .iter()
                .map(|t| ("excluded_tag", t.key.clone())),
        );
        q.push(("display_mode", "Full Display".into()));
        let query: Vec<String> = q.iter().map(|(k, v)| format!("{k}={}", url_encoded(v))).collect();
        Ok(format!(
            "https://{}/search/data?{}",
            self.domain(),
            query.join("&")
        ))
    }

    fn series_url(&self, id: &str) -> String {
        format!("https://{}/series/{id}", self.domain())
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("article:has(section)")
            .into_iter()
            .map(|el| {
                let id = id_from_link(&el.select_first_or_err("a")?)?;
                // Deviation: upstream reads the author and the status from the whole result
                // page, so every title gets the authors of all of them. Clearly a bug.
                let author = joined(&el.select("div:contains(author) a"));
                let status = el.select_first("div:contains(status) span").map(|e| e.text());
                let tags = el
                    .select_first("div:contains(Tag(s): )")
                    .map(|e| {
                        substring_after(&e.text(), "Tag(s): ")
                            .split(", ")
                            .map(|t| self.base.tag(t, t))
                            .collect()
                    })
                    .unwrap_or_default();
                Ok(Manga {
                    public_url: self.series_url(&id),
                    content_rating: Some(
                        if el.select_first("svg:has(style:containsData(ff0000))").is_none() {
                            ContentRating::Safe
                        } else {
                            ContentRating::Suggestive
                        },
                    ),
                    tags,
                    state: parse_state(status.as_deref()),
                    authors: non_empty(Some(author)).into_iter().collect(),
                    ..self.base.manga(
                        &id,
                        el.select_first("div.text-ellipsis.truncate.text-white.text-center.text-lg.z-20")
                            .map_or_else(|| "No name".to_owned(), |e| e.text()),
                        el.select_first("picture img")
                            .and_then(|i| i.attr_as_absolute_url_or_null("src")),
                    )
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let sections = doc.select("section[x-data] > section");
        let [left, right, ..] = sections.as_slice() else {
            return Err(Error::parse("Series sections not found", doc.url().as_str()));
        };
        let mut description = String::from("<div>");
        if let Some(p) = right.select_first("li:has(strong:contains(Description)) > p") {
            description += &p.outer_html();
        }
        let links: String = left
            .select("ul > li:has(strong:contains(Track)) abbr")
            .into_iter()
            .filter_map(|abbr| {
                let a = abbr.select_first("a")?;
                Some(format!(
                    "<li><a href=\"{}\">{}</a></li>",
                    escape(a.attr("href")),
                    escape(abbr.attr("title"))
                ))
            })
            .collect();
        if !links.is_empty() {
            description += &format!("<br><strong>Links:</strong><ul>{links}</ul>");
        }
        description += "</div>";
        let status = left
            .select_first("ul > li:has(strong:contains(Status)) > a")
            .map(|e| e.text());
        let official = left
            .select("ul > li")
            .into_iter()
            .filter(|li| {
                li.children()
                    .iter()
                    .any(|c| c.is("strong:contains(Official Translation)"))
            })
            .any(|li| li.children().iter().any(|c| c.is("a:contains(Yes)")));
        Ok(Manga {
            title: right.select_first_or_err("h1")?.text(),
            alt_titles: right
                .select("li:has(strong:contains(Associated Name)) li")
                .iter()
                .map(Element::text)
                .collect(),
            public_url: self.series_url(&manga.url),
            rating: RATING_UNKNOWN,
            content_rating: Some(if official {
                ContentRating::Suggestive
            } else {
                ContentRating::Safe
            }),
            cover_url: left
                .select_first("img")
                .and_then(|i| i.attr_as_absolute_url_or_null("src")),
            tags: left
                .select("ul > li:has(strong:contains(Tag)) a")
                .iter()
                .map(|a| self.base.tag(a.text(), a.text()))
                .collect(),
            state: parse_state(status.as_deref()),
            authors: [joined(
                &left.select("ul > li:has(strong:contains(Author)) > span > a"),
            )]
            .into_iter()
            .collect(),
            description: Some(description),
            ..manga.clone()
        })
    }

    fn parse_chapters(&self, doc: &Document) -> Result<Vec<MangaChapter>> {
        // Upstream has a `(?<!S)` lookbehind in front, which `\b` already implies.
        static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d+(?:\.\d+)?)\b").expect("regex"));
        static VOLUME: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?:S|vol(?:ume)?)\s*(\d+)").expect("regex"));
        map_chapters(&doc.select("div[x-data] > a"), true, |i, a| {
            let id = id_from_link(a)?;
            let name = a.select_first_or_err("span.flex > span")?.text();
            let date = a
                .select_first("time[datetime]")
                .map(|t| t.attr("datetime").to_owned());
            Ok(Some(MangaChapter {
                volume: find_group(&VOLUME, &name)
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0),
                scanlator: a
                    .select_first("svg")
                    .filter(|s| s.attr("stroke") == "#d8b4fe")
                    .map(|_| "Official".to_owned()),
                upload_date: self.date_format.parse_safe(date.as_deref()),
                ..self.base.chapter(
                    &id,
                    Some(name.clone()),
                    find_group(&NUMBER, &name)
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(i as f32),
                )
            }))
        })
    }
}

/// `/series/<id>/<slug>` or `/chapters/<id>`.
fn id_from_link(a: &Element<'_>) -> Result<String> {
    let url = a.attr_as_absolute_url("href")?;
    path_segment(&url, 1).ok_or_else(|| Error::parse("No id in link", url))
}

fn joined(elements: &[Element<'_>]) -> String {
    elements
        .iter()
        .filter_map(Element::text_or_null)
        .collect::<Vec<_>>()
        .join(", ")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

fn parse_state(s: Option<&str>) -> Option<MangaState> {
    Some(match s? {
        "Ongoing" => MangaState::Ongoing,
        "Complete" => MangaState::Finished,
        "Canceled" => MangaState::Abandoned,
        "Hiatus" => MangaState::Paused,
        _ => return None,
    })
}

#[async_trait]
impl AuthProvider for WeebCentral {
    fn auth_url(&self) -> String {
        format!("https://{}", self.domain())
    }

    fn is_authorized(&self) -> bool {
        let cookies = self.base.ctx.http.cookies().for_domain(&self.domain());
        cookies.iter().any(|(name, _)| name == "access_token")
    }

    async fn username(&self) -> Result<String> {
        let doc = self.base.get_doc("/users/me/profiles").await?;
        Ok(doc
            .select_first_or_err("div:has(section > .avatar) .text-4xl")?
            .text())
    }
}

#[async_trait]
impl MangaParser for WeebCentral {
    fn auth(&self) -> Option<&dyn AuthProvider> {
        Some(self)
    }

    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Relevance,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
            SortOrder::Popularity,
            SortOrder::PopularityAsc,
            SortOrder::Rating,
            SortOrder::RatingAsc,
            SortOrder::Added,
            SortOrder::AddedAsc,
            SortOrder::Updated,
            SortOrder::UpdatedAsc,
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

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let doc = self.base.get_doc(&self.list_url(offset, order, filter)?).await?;
        self.parse_list(&doc)
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        link.path_segments()?
            .nth(1)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let series = self.series_url(&manga.url);
        let (details, chapters) = {
            let doc = self.base.get_doc(&series).await?;
            let is_partial = doc
                .select_first("#chapter-list > button[hx-get*=full-chapter-list]")
                .is_some();
            (
                self.parse_details(manga, &doc)?,
                if is_partial {
                    None
                } else {
                    Some(self.parse_chapters(&doc)?)
                },
            )
        };
        let chapters = match chapters {
            Some(c) => c,
            None => {
                let doc = self.base.get_doc(&format!("{series}/full-chapter-list")).await?;
                self.parse_chapters(&doc)?
            }
        };
        Ok(Manga {
            chapters: Some(chapters),
            ..details
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let url = format!(
            "https://{}/chapters/{}/images?is_prev=False&reading_style=long_strip",
            self.domain(),
            chapter.url
        );
        let doc = self.base.get_doc(&url).await?;
        // Jsoup's `[x-data~=scroll]` is a regex test.
        doc.select("section[x-data*=scroll] > img")
            .into_iter()
            .map(|img| Ok(self.base.page(img.attr_as_absolute_url("src")?)))
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self
            .base
            .get_doc(&format!("https://{}/search", self.domain()))
            .await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("section[x-show=show_filter] div:contains(tags) fieldset label")
                .into_iter()
                .map(|l| {
                    let key = l.select_first_or_err("input[id$=value]")?.attr("value");
                    Ok(self.base.tag(key, l.select_first_or_err("span")?.text()))
                })
                .collect::<Result<_>>()?,
            available_states: [
                MangaState::Ongoing,
                MangaState::Finished,
                MangaState::Abandoned,
                MangaState::Paused,
            ]
            .into(),
            available_content_types: [
                ContentType::Manga,
                ContentType::Manhwa,
                ContentType::Manhua,
                ContentType::Comics,
            ]
            .into(),
            available_content_rating: [ContentRating::Safe, ContentRating::Suggestive].into(),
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
        let p = WeebCentral::new(ctx());
        let list = p
            .parse_list(&doc(
                r#"<article><section><a href="/series/01ABC/slug"><picture><img src="/c.webp"></picture>
                <div class="text-ellipsis truncate text-white text-center text-lg z-20 w-[90%]">One</div></a></section>
                <section><div><strong>Author(s): </strong><span><a>A B</a></span></div>
                <div><strong>Status: </strong><span>Ongoing</span></div>
                <div><strong>Tag(s): </strong><span>Action, Comedy</span></div></section></article>"#,
            ))
            .unwrap();
        assert_eq!(list[0].url, "01ABC");
        assert_eq!(list[0].title, "One");
        assert_eq!(list[0].authors.first().map(String::as_str), Some("A B"));
        assert_eq!(list[0].content_rating, Some(ContentRating::Safe));

        let chapters = p
            .parse_chapters(&doc(
                r##"<div x-data="x"><a href="/chapters/C2"><svg stroke="#d8b4fe"></svg><span class="flex"><span>S2 Chapter 10.5</span></span>
                <time datetime="2024-01-02T03:04:05.000Z"></time></a></div>
                <div x-data="x"><a href="/chapters/C1"><span class="flex"><span>Prologue</span></span></a></div>"##,
            ))
            .unwrap();
        assert_eq!((chapters[0].url.as_str(), chapters[0].number), ("C1", 0.0));
        assert_eq!((chapters[1].number, chapters[1].volume), (10.5, 2));
        assert_eq!(chapters[1].scanlator.as_deref(), Some("Official"));

        let url = p
            .list_url(32, SortOrder::Popularity, &MangaListFilter::search("it's  me"))
            .unwrap();
        assert!(url.contains("offset=32&text=it+s+me&sort=Popularity&order=Descending"));
    }
}
