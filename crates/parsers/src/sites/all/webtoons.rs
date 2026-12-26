//! LINE Webtoon (HTML + mobile JSON API). Port of `site/all/WebtoonsParser.kt`.

use std::sync::LazyLock;

use async_trait::async_trait;
use regex::Regex;
use rustatsu_model::{
    FilterCapabilities, FilterOptions, Manga, MangaChapter, MangaListFilter, MangaPage, MangaState, MangaTag,
    SortOrder, SourceInfo, generate_uid_from_id,
};
use serde_json::Value;

use crate::base::ParserBase;
use crate::config::ConfigKey;
use crate::context::ParserContext;
use crate::parser::MangaParser;
use crate::util::chapters::ChaptersBuilder;
use crate::util::find_group;
use crate::util::html::{Document, elements_text};
use crate::util::json::JsonExt;
use crate::util::url::{to_absolute_url, url_encoded};
use crate::{Error, Result};

/// One source per language.
pub static SOURCES: [SourceInfo; 7] = [
    SourceInfo::new("WEBTOONS_EN", "Webtoons English", "en"),
    SourceInfo::new("WEBTOONS_ID", "Webtoons Indonesia", "id"),
    SourceInfo::new("WEBTOONS_ES", "Webtoons Spanish", "es"),
    SourceInfo::new("WEBTOONS_FR", "Webtoons French", "fr"),
    SourceInfo::new("WEBTOONS_TH", "Webtoons Thai", "th"),
    SourceInfo::new("WEBTOONS_ZH", "Webtoons Chinese", "zh"),
    SourceInfo::new("WEBTOONS_DE", "Webtoons German", "de"),
];

const DOMAINS: &[&str] = &["webtoons.com"];
const MOBILE_API_DOMAIN: &str = "m.webtoons.com";
const STATIC_DOMAIN: &str = "webtoon-phinf.pstatic.net";
const LIST_SIZE: usize = 20;
/// Upstream's own `userAgentKey` for this source.
const USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 12; SM-G991B) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/91.0.4472.120 Mobile Safari/537.36";

const TAGS: &[(&str, &str)] = &[
    ("Action", "action"),
    ("Comedy", "comedy"),
    ("Drama", "drama"),
    ("Fantasy", "fantasy"),
    ("Horror", "horror"),
    ("Romance", "romance"),
    ("Sci-Fi", "sf"),
    ("Slice of Life", "slice_of_life"),
    ("Sports", "sports"),
    ("Supernatural", "supernatural"),
    ("Thriller", "thriller"),
    ("Historical", "historical"),
    ("Mystery", "mystery"),
    ("Superhero", "super_hero"),
    ("Heartwarming", "heartwarming"),
    ("Graphic Novel", "graphic_novel"),
    ("Informative", "tiptoon"),
];

pub struct Webtoons {
    base: ParserBase,
}

impl Webtoons {
    pub fn new(ctx: ParserContext, source: &'static SourceInfo) -> Self {
        Self {
            base: ParserBase::new(ctx, source, DOMAINS).with_user_agent(USER_AGENT),
        }
    }

    fn language_code(&self) -> &'static str {
        match self.base.source.locale {
            "zh" => "zh-hant",
            tag => tag,
        }
    }

    fn list_url(&self, order: SortOrder, filter: &MangaListFilter) -> String {
        let root = format!("https://{}/{}", self.domain(), self.language_code());
        if let Some(q) = filter.query() {
            return format!("{root}/search?keyword={}", url_encoded(q));
        }
        if let Some(tag) = filter.tags.first() {
            // Tags read from a title page have the lowercase title as key.
            let genre = TAGS
                .iter()
                .find(|(title, _)| title.to_lowercase() == tag.key)
                .map_or(tag.key.as_str(), |(_, key)| key);
            let sort = match order {
                SortOrder::Rating => "LIKEIT",
                SortOrder::Updated => "UPDATE",
                _ => "MANA",
            };
            return format!("{root}/genres/{genre}?sortOrder={sort}");
        }
        let ranking = match order {
            SortOrder::Rating => "trending",
            SortOrder::Updated => "originals",
            _ => "popular",
        };
        format!("{root}/ranking/{ranking}")
    }

    fn parse_list(&self, doc: &Document, offset: usize, genre: Option<&MangaTag>) -> Result<Vec<Manga>> {
        static TITLE_NO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"title_no=(\d+)").expect("regex"));
        let all = doc
            .select(".webtoon_list li a, .card_wrap .card_item a")
            .into_iter()
            .map(|a| {
                let href = a.attr_as_absolute_url("href")?;
                let title_no = find_group(&TITLE_NO, &href)
                    .ok_or_else(|| Error::parse("Could not extract title_no from URL", &href))?;
                let cover = a.select_first("img").map_or("", |i| i.attr("src"));
                Ok(Manga {
                    id: self.title_id(&title_no, &href)?,
                    title: elements_text(&a.select(".title, .card_title")),
                    public_url: href,
                    cover_url: Some(to_absolute_url(cover, STATIC_DOMAIN)),
                    tags: genre.cloned().into_iter().collect(),
                    content_rating: None,
                    ..self.base.manga_stub(&title_no)
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(all.into_iter().skip(offset).take(LIST_SIZE).collect())
    }

    fn title_id(&self, title_no: &str, url: &str) -> Result<i64> {
        let n: i64 = title_no
            .parse()
            .map_err(|_| Error::parse(format!("invalid title number {title_no:?}"), url))?;
        Ok(generate_uid_from_id(self.base.source.name, n))
    }

    fn parse_details(&self, manga: &Manga, doc: &Document, url: String) -> Result<Manga> {
        let meta = |property: &str| {
            doc.select_first(&format!("meta[property='{property}']"))
                .map(|e| e.attr("content").to_owned())
                .unwrap_or_default()
        };
        let text = |css: &str| elements_text(&doc.select(css));
        let first = |options: Vec<String>| options.into_iter().find(|s| !s.trim().is_empty());

        let cover = meta("og:image");
        let author = first(
            vec![
                meta("com-linewebtoon:webtoon:author"),
                doc.select_first(".detail_header .info .author")
                    .map(|e| e.text())
                    .unwrap_or_default(),
                text(".author_area"),
            ]
            .into_iter()
            .filter(|a| a != "null")
            .collect(),
        );
        let mut genres = doc.select(".detail_header .info .genre");
        if genres.is_empty() {
            genres = doc.select("h2.genre");
        }
        let day_info = first(vec![text("#_asideDetail p.day_info"), text(".day_info")]).unwrap_or_default();
        let has = |words: &[&str]| words.iter().any(|w| day_info.contains(w));
        Ok(Manga {
            id: self.title_id(&manga.url, &url)?,
            title: first(vec![meta("og:title"), text("h1.subj, h3.subj")])
                .unwrap_or_else(|| manga.title.clone()),
            public_url: url,
            cover_url: if cover.trim().is_empty() {
                manga.cover_url.clone()
            } else {
                Some(to_absolute_url(&cover, STATIC_DOMAIN))
            },
            content_rating: None,
            tags: genres
                .iter()
                .map(|e| {
                    let genre = e.text();
                    self.base.tag(genre.to_lowercase(), genre)
                })
                .collect(),
            authors: author.into_iter().collect(),
            description: Some(
                first(vec![
                    meta("og:description"),
                    text("#_asideDetail p.summary"),
                    text(".detail_header .summary"),
                ])
                .unwrap_or_default(),
            ),
            state: if has(&["UP", "EVERY", "NOUVEAU"]) {
                Some(MangaState::Ongoing)
            } else if has(&["END", "COMPLETED", "TERMINÉ"]) {
                Some(MangaState::Finished)
            } else {
                None
            },
            ..self.base.manga_stub(&manga.url)
        })
    }

    fn parse_episodes(&self, title_no: &str, json: &Value, url: &str) -> Result<Vec<MangaChapter>> {
        let episodes = json
            .pointer("/result/episodeList")
            .and_then(Value::as_array)
            .ok_or_else(|| Error::parse(format!("No episodes found for title {title_no}"), url))?;
        let mut builder = ChaptersBuilder::with_capacity(episodes.len());
        for jo in episodes {
            let number = jo.int_or("episodeNo", 0);
            let viewer = jo
                .str_or_null("viewerLink")
                .ok_or_else(|| Error::parse("episode without viewerLink", url))?;
            builder.add(Some(MangaChapter {
                id: self.base.uid(&format!("{title_no}-{number}")),
                upload_date: jo.long_or("exposureDateMillis", 0),
                ..self.base.chapter(
                    &viewer,
                    Some(jo.str_or_null("episodeTitle").unwrap_or_default()),
                    number as f32,
                )
            }));
        }
        let mut chapters = builder.into_vec();
        chapters.sort_by(|a, b| a.number.total_cmp(&b.number));
        Ok(chapters)
    }

    fn parse_pages(&self, chapter: &MangaChapter, doc: &Document) -> Result<Vec<MangaPage>> {
        let extract = |css: &str| -> Vec<MangaPage> {
            doc.select(css)
                .into_iter()
                .enumerate()
                .filter_map(|(i, e)| {
                    let url = Some(e.attr("data-url"))
                        .filter(|u| !u.trim().is_empty())
                        .or_else(|| Some(e.attr("src")).filter(|u| u.contains(STATIC_DOMAIN)))?;
                    Some(MangaPage {
                        id: self.base.uid(&format!("{}-{i}", chapter.id)),
                        ..self.base.page(url)
                    })
                })
                .collect()
        };
        let any_image = format!("img[src*='{STATIC_DOMAIN}'], img[data-url*='{STATIC_DOMAIN}']");
        ["div#_imageList > img", "canvas[data-url]", &any_image]
            .into_iter()
            .map(extract)
            .find(|pages| !pages.is_empty())
            .ok_or_else(|| Error::parse("No images found in chapter.", &chapter.url))
    }
}

#[async_trait]
impl MangaParser for Webtoons {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Popularity, SortOrder::Rating, SortOrder::Updated]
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
        let doc = self.base.get_doc(&self.list_url(order, filter)).await?;
        self.parse_list(&doc, offset, filter.tags.first())
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        // Deviation: upstream opens links of every language in the first one.
        if link.path_segments()?.next() != Some(self.language_code()) {
            return None;
        }
        link.query_pairs()
            .find(|(k, _)| k == "title_no")
            .map(|(_, v)| v.into_owned())
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let url = if manga.public_url.trim().is_empty() {
            format!(
                "https://{}/{}/drama/placeholder/list?title_no={}",
                self.domain(),
                self.language_code(),
                manga.url
            )
        } else {
            manga.public_url.clone()
        };
        let details = {
            let doc = self.base.get_doc(&url).await?;
            self.parse_details(manga, &doc, url)?
        };
        let api = format!(
            "https://{MOBILE_API_DOMAIN}/api/v1/webtoon/{}/episodes?pageSize=99999",
            manga.url
        );
        let json = self.base.get_json(&api).await?;
        Ok(Manga {
            chapters: Some(self.parse_episodes(&manga.url, &json, &api)?),
            ..details
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let doc = self.base.get_doc(&chapter.url).await?;
        self.parse_pages(chapter, &doc)
    }

    async fn get_page_url(&self, page: &MangaPage) -> Result<String> {
        Ok(to_absolute_url(&page.url, STATIC_DOMAIN))
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_tags: TAGS
                .iter()
                .map(|(title, key)| self.base.tag(*key, *title))
                .collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn list_details_episodes_and_pages() {
        let p = Webtoons::new(ctx(), &SOURCES[5]);
        assert_eq!(
            p.list_url(SortOrder::Updated, &MangaListFilter::default()),
            "https://webtoons.com/zh-hant/ranking/originals"
        );
        let list = p
            .parse_list(
                &doc(
                    r#"<ul class="webtoon_list"><li><a href="/en/drama/x/list?title_no=95"><img src="/a.jpg">
                    <strong class="title">Tower</strong></a></li></ul>"#,
                ),
                0,
                None,
            )
            .unwrap();
        assert_eq!(list[0].url, "95");
        assert_eq!(list[0].title, "Tower");
        assert_eq!(list[0].id, generate_uid_from_id("WEBTOONS_ZH", 95));
        assert_eq!(
            list[0].cover_url.as_deref(),
            Some("https://webtoon-phinf.pstatic.net/a.jpg")
        );
        let details = p
            .parse_details(
                &list[0],
                &doc(r#"<head><meta property="og:title" content="Tower of X">
                    <meta property="com-linewebtoon:webtoon:author" content="null"></head>
                    <div class="author_area">Some One</div><h2 class="genre">Slice of Life</h2>
                    <p class="day_info">UP EVERY MON</p>"#),
                "https://webtoons.com/x".into(),
            )
            .unwrap();
        assert_eq!(details.title, "Tower of X");
        assert_eq!(details.authors.first().map(String::as_str), Some("Some One"));
        assert_eq!(details.state, Some(MangaState::Ongoing));
        assert_eq!(details.tags[0].key, "slice of life");

        let json = serde_json::json!({"result": {"episodeList": [
            {"episodeNo": 2, "episodeTitle": "B", "viewerLink": "/v2", "exposureDateMillis": 5},
            {"episodeNo": 1, "episodeTitle": "A", "viewerLink": "/v1", "exposureDateMillis": 4}]}});
        let chapters = p.parse_episodes("95", &json, "").unwrap();
        assert_eq!(chapters[0].url, "/v1");
        assert_eq!(chapters[1].upload_date, 5);

        let pages = p
            .parse_pages(
                &chapters[0],
                &doc(
                    r#"<div id="_imageList"><img data-url="https://webtoon-phinf.pstatic.net/1.jpg"></div>"#,
                ),
            )
            .unwrap();
        assert_eq!(pages[0].url, "https://webtoon-phinf.pstatic.net/1.jpg");
    }
}
