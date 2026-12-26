//! Ykmh. Port of `site/sinmh/SinmhParser.kt` and `sinmh/zh/Ykmh.kt`; it is the only Sinmh
//! source that still answered in December 2026.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("YKMH", "Ykmh", "zh");

const DOMAINS: &[&str] = &["www.ykmh.net"];

pub struct Ykmh {
    base: ParserBase,
    paged: PagedState,
}

impl Ykmh {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(36),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let root = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            return Ok(format!("{root}/search/?keywords={}&page={page}", url_encoded(q)));
        }
        let tag = one_or_err(&filter.tags)?.map_or("", |t| t.key.as_str());
        let state = match one_or_err(&filter.states)? {
            Some(MangaState::Ongoing) => "-lianzai",
            Some(MangaState::Finished) => "-wanjie",
            _ => "",
        };
        let slash = if !filter.tags.is_empty() && !filter.states.is_empty() {
            "/"
        } else {
            ""
        };
        let sort = match order {
            SortOrder::Popularity => "click/",
            _ => "update/",
        };
        Ok(format!("{root}/list/{tag}{state}{slash}{sort}{page}/"))
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        doc.select("#contList > li, li.list-comic")
            .into_iter()
            .map(|li| {
                let rating = li
                    .select_first("span.total_votes")
                    .and_then(|s| s.own_text().trim().parse::<f32>().ok());
                Ok(Manga {
                    rating: rating.map_or(RATING_UNKNOWN, |r| r / 5.0),
                    ..self.base.manga(
                        &li.select_first_or_err("a")?.attr_as_relative_url("href")?,
                        li.select_first("p > a, h3 > a")
                            .map(|e| e.text())
                            .unwrap_or_default(),
                        li.select_first("img").and_then(|i| i.src()),
                    )
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let state = doc
            .select_first("ul.detail-list li:contains(漫画状态) a")
            .map(|e| e.text());
        Ok(Manga {
            tags: doc
                .select("ul.detail-list li:contains(漫画类型) a")
                .iter()
                .map(|a| {
                    self.base
                        .tag(last_path_segment(a.attr("href")), to_title_case(&a.text()))
                })
                .collect(),
            description: doc.select_first("div#intro-all p").map(|e| e.html()),
            state: match state.as_deref() {
                Some("连载中") => Some(MangaState::Ongoing),
                Some("已完结") => Some(MangaState::Finished),
                _ => None,
            },
            chapters: Some(map_chapters(
                &doc.select("ul#chapter-list-1 li"),
                false,
                |i, li| {
                    let a = li.select_first_or_err("a")?;
                    Ok(Some(self.base.chapter(
                        &a.attr_as_relative_url("href")?,
                        a.text_or_null(),
                        i as f32 + 1.0,
                    )))
                },
            )?),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, script: &str, config: &str) -> Vec<MangaPage> {
        let host =
            substring_before(substring_after(config, "domain\":[\""), "\"]}").replace("http:", "https:");
        let path = substring_before(substring_after(script, "chapterPath = \""), "\";var ");
        substring_before(substring_after(script, "chapterImages = ["), "];var chapterPath")
            .replace('"', "")
            .split(',')
            .map(|image| {
                let url = image.replace('\\', "");
                if url.starts_with("https://") {
                    url
                } else if url.starts_with("http://") {
                    url.replacen("http:", "https:", 1)
                } else if url.starts_with('/') {
                    format!("{host}{url}")
                } else {
                    format!("{host}/{path}{image}")
                }
            })
            .map(|url| self.base.page(url))
            .collect()
    }
}

#[async_trait]
impl MangaParser for Ykmh {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Updated, SortOrder::Popularity]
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
        let list = self.parse_list(&self.base.get_doc(&self.list_url(page, order, filter)?).await?)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let config = self
            .base
            .web()
            .get(&self.base.absolute_url("/js/config.js"))
            .await?
            .text();
        let doc = self.base.get_doc(&chapter.url).await?;
        let script = doc
            .select_first_or_err("script:containsData(chapterImages = )")?
            .data();
        Ok(self.parse_pages(&script, &config))
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/list/").await?;
        Ok(FilterOptions {
            available_tags: doc
                .select(".filter-item:contains(按剧情) li a:not(.active)")
                .iter()
                .map(|a| self.base.tag(last_path_segment(a.attr("href")), a.text()))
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
        let p = Ykmh::new(ctx());
        let list = p
            .parse_list(&doc(r#"<ul id="contList"><li><a href="https://site.test/manhua/a/"><img src="/a.jpg"></a><p><a>甲</a></p></li></ul>"#))
            .unwrap();
        assert_eq!(
            (list[0].url.as_str(), list[0].title.as_str()),
            ("/manhua/a/", "甲")
        );
        let m = p
            .parse_details(&list[0], &doc(r#"<ul class="detail-list"><li>漫画状态：<a>连载中</a></li><li>漫画类型：<a href="/list/maoxian/">冒险</a></li></ul>
                <ul id="chapter-list-1"><li><a href="/manhua/a/1.html">第1话</a></li><li><a href="/manhua/a/2.html">第2话</a></li></ul>"#))
            .unwrap();
        assert_eq!(
            (m.state, m.tags[0].key.as_str()),
            (Some(MangaState::Ongoing), "maoxian")
        );
        assert_eq!(m.chapters.unwrap()[1].number, 2.0);
        let pages = p.parse_pages(
            r#"var chapterImages = ["https:\/\/c.test\/1.jpg","\/2.jpg","3.jpg"];var chapterPath = "images/x/";var y = 1"#,
            r#"var SinConf = {"resHost":[{"name":"","domain":["http://res.test"]}]}"#,
        );
        let urls: Vec<_> = pages.iter().map(|p| p.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://c.test/1.jpg",
                "https://res.test/2.jpg",
                "https://res.test/images/x/3.jpg"
            ]
        );
    }
}
