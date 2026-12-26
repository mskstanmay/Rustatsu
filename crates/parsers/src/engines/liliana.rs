//! Liliana theme engine. Port of `site/liliana/LilianaParser.kt`.

use std::sync::Arc;

use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::sites::prelude::*;
use crate::util::to_title_case_locale;

/// The upstream subclasses that still answered in December 2026.
pub const HAND_PACK: &str = r#"
[[source]]
name = "MANHUAPLUSORG"
title = "ManhuaPlus.org"
locale = "en"
domains = ["manhuaplus.org"]
origin = "liliana/en/ManhuaPlusOrg.kt"

[[source]]
name = "RAW1001"
title = "Raw1001"
locale = "ja"
domains = ["raw1001.net"]
origin = "liliana/ja/Raw1001.kt"
"#;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LilianaConfig {
    pub page_size: usize,
    pub origin: Option<String>,
}

impl Default for LilianaConfig {
    fn default() -> Self {
        Self {
            page_size: 24,
            origin: None,
        }
    }
}

const STATES: &[(MangaState, &[&str])] = &[
    (MangaState::Ongoing, &["on-going", "đang tiến hành", "進行中"]),
    (MangaState::Finished, &["completed", "hoàn thành", "完了"]),
    (MangaState::Paused, &["on-hold", "tạm dừng", "一時停止"]),
    (MangaState::Abandoned, &["canceled", "đã huỷ bỏ", "キャンセル"]),
];

pub struct Liliana {
    base: ParserBase,
    paged: PagedState,
}

impl Engine for Liliana {
    type Config = LilianaConfig;

    fn validate(_def: &SourceDef<LilianaConfig>) -> Result<(), String> {
        Ok(())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<LilianaConfig>>,
    ) -> Self {
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::new(def.config.page_size),
        }
    }
}

impl Liliana {
    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> String {
        let root = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            return format!("{root}/search/{page}/?keyword={}", url_encoded(q));
        }
        let keys =
            |tags: &OrderedSet<MangaTag>| tags.iter().map(|t| t.key.as_str()).collect::<Vec<_>>().join(",");
        let sort = match order {
            SortOrder::Popularity => "views",
            SortOrder::PopularityMonth => "views_month",
            SortOrder::PopularityWeek => "views_week",
            SortOrder::PopularityToday => "views_day",
            SortOrder::Alphabetical => "az",
            SortOrder::AlphabeticalDesc => "za",
            SortOrder::Newest => "new",
            SortOrder::NewestAsc => "old",
            SortOrder::Rating => "score",
            _ => "latest-updated",
        };
        let mut url = format!(
            "{root}/filter/{page}/?sort={sort}&genres={}&notGenres={}",
            keys(&filter.tags),
            keys(&filter.tags_exclude)
        );
        if let Some(state) = filter.states.first() {
            url += "&status=";
            url += match state {
                MangaState::Ongoing => "on-going",
                MangaState::Finished => "completed",
                MangaState::Paused => "on-hold",
                MangaState::Abandoned => "canceled",
                _ => "all",
            };
        }
        url
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("div#main div.grid > div")
            .into_iter()
            .map(|el| {
                Ok(self.base.manga(
                    &el.select_first_or_err("a")?.attr_as_relative_url("href")?,
                    el.select_first(".text-center a")
                        .map(|a| a.text())
                        .unwrap_or_default(),
                    el.select_first("img").and_then(|i| i.src()),
                ))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let locale = self.base.source.locale;
        let state = doc
            .select_first("div.y6x11p i.fas.fa-rss + span.dt")
            .map(|e| e.text().to_lowercase())
            .unwrap_or_default();
        Ok(Manga {
            description: doc.select_first("div#syn-target").map(|e| e.html()),
            large_cover_url: doc.select_first(".a1 > figure img").and_then(|i| i.src()),
            tags: doc
                .select(".a2 div > a[rel='tag'].label")
                .iter()
                .map(|a| {
                    self.base.tag(
                        substring_after_last(a.attr("href"), "/"),
                        to_title_case_locale(&a.text(), locale),
                    )
                })
                .collect(),
            authors: doc
                .select_first("div.y6x11p i.fas.fa-user + span.dt")
                .and_then(|e| e.text_or_null())
                .filter(|a| !a.eq_ignore_ascii_case("updating"))
                .into_iter()
                .collect(),
            state: STATES
                .iter()
                .find(|(_, words)| words.contains(&state.as_str()))
                .map(|(s, _)| *s),
            chapters: Some(map_chapters(
                &doc.root().select_or_err("ul > li.chapter")?,
                true,
                |i, li| {
                    let a = li.select_first_or_err("a")?;
                    let seconds: i64 = li
                        .select_first("time[datetime]")
                        .and_then(|t| t.attr("datetime").parse().ok())
                        .unwrap_or(0);
                    Ok(Some(MangaChapter {
                        upload_date: seconds * 1000,
                        ..self.base.chapter(
                            &a.attr_as_relative_url("href")?,
                            a.text_or_null(),
                            i as f32 + 1.0,
                        )
                    }))
                },
            )?),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, json: &Value, url: &str) -> Result<Vec<MangaPage>> {
        if !json.bool_or("status", false) {
            return Err(Error::parse(
                json.str_or_null("msg")
                    .unwrap_or_else(|| "The page list is not available".into()),
                url,
            ));
        }
        let base = url::Url::parse(url).map_err(|e| Error::parse(e.to_string(), url))?;
        let doc = Document::parse(&json.str_or_null("html").unwrap_or_default(), base);
        doc.root()
            .select_or_err("div")?
            .into_iter()
            .map(|div| Ok(self.base.page(div.select_first_or_err("img")?.attr("src"))))
            .collect()
    }
}

#[async_trait]
impl MangaParser for Liliana {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Popularity,
            SortOrder::PopularityMonth,
            SortOrder::PopularityWeek,
            SortOrder::PopularityToday,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
            SortOrder::Newest,
            SortOrder::NewestAsc,
            SortOrder::Rating,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
            is_tags_exclusion_supported: true,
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
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        static CHAPTER_ID: LazyLock<Regex> =
            LazyLock::new(|| Regex::new("const CHAPTER_ID = ([^;]+);").expect("regex"));
        let id = {
            let doc = self.base.get_doc(&chapter.url).await?;
            let script = doc
                .select_first_or_err("script:containsData(const CHAPTER_ID)")?
                .data();
            find_group(&CHAPTER_ID, &script)
                .ok_or_else(|| Error::parse("Failed to get chapter id", &chapter.url))?
        };
        let url = format!("https://{}/ajax/image/list/chap/{id}", self.domain());
        self.parse_pages(&self.base.get_json(&url).await?, &url)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/filter").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select("div.advanced-genres > div > .advance-item")
                .into_iter()
                .map(|e| {
                    let key = e.select_first_or_err("span[data-genre]")?.attr("data-genre");
                    Ok(self
                        .base
                        .tag(key, to_title_case_locale(&e.text(), self.base.source.locale)))
                })
                .collect::<Result<_>>()?,
            available_states: [
                MangaState::Ongoing,
                MangaState::Finished,
                MangaState::Paused,
                MangaState::Abandoned,
            ]
            .into(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::doc;
    use serde_json::json;

    #[test]
    fn details_and_pages() {
        let p: Liliana = super::super::testing::from_pack(HAND_PACK, "MANHUAPLUSORG");
        let m = p
            .parse_details(
                &p.base.manga_stub("/manga/a"),
                &doc(r#"<div class="y6x11p"><i class="fas fa-user"></i><span class="dt">Updating</span></div>
                <div class="y6x11p"><i class="fas fa-rss"></i><span class="dt">On-going</span></div>
                <ul><li class="chapter"><a href="/manga/a/2">C 2</a><time datetime="1700000000"></time></li><li class="chapter"><a href="/manga/a/1">C 1</a></li></ul>"#),
            )
            .unwrap();
        assert!(m.authors.is_empty());
        assert_eq!(m.state, Some(MangaState::Ongoing));
        let c = m.chapters.unwrap();
        assert_eq!((c[1].upload_date, c[1].number), (1_700_000_000_000, 2.0));
        let json = json!({ "status": true, "html": "<div><img src=\"https://c/1.jpg\"></div><div><img src=\"https://c/2.jpg\"></div>" });
        assert_eq!(p.parse_pages(&json, "https://site.test/x").unwrap().len(), 2);
        assert!(
            p.parse_pages(&json!({ "status": false }), "https://site.test/x")
                .is_err()
        );
    }
}
