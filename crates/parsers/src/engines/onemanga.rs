//! OneManga engine. Port of `site/onemanga/OneMangaParser.kt`.

use std::sync::Arc;

use async_trait::async_trait;
use rustatsu_model::{
    FilterCapabilities, FilterOptions, Manga, MangaChapter, MangaListFilter, MangaPage, OrderedSet,
    RATING_UNKNOWN, SortOrder, SourceInfo,
};
use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::Result;
use crate::base::ParserBase;
use crate::config::ConfigKey;
use crate::context::ParserContext;
use crate::parser::MangaParser;
use crate::util::html::{Document, try_selector};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OneMangaConfig {
    pub sort_orders: Option<Vec<SortOrder>>,
}

const SORT_ORDERS: &[SortOrder] = &[SortOrder::Updated];

pub struct OneManga {
    base: ParserBase,
    sort_orders: &'static [SortOrder],
}

impl Engine for OneManga {
    type Config = OneMangaConfig;

    fn validate(def: &SourceDef<OneMangaConfig>) -> Result<(), String> {
        if def.domains.is_empty() {
            return Err("no domains".into());
        }
        try_selector("div.elementor-widget-text-editor ul li:contains(Auteur(s))")?;
        try_selector("div.elementor-widget-container img")?;
        try_selector("ul.elementor-nav-menu li a")?;
        try_selector("div.elementor-widget-text-editor ul li:contains(Nom(s) Alternatif(s))")?;
        try_selector("div.elementor-widget-text-editor ul li")?;
        try_selector("#All_chapters ul li a")?;
        Ok(())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<OneMangaConfig>>,
    ) -> Self {
        let sort_orders = def.config.sort_orders.as_ref().map_or(SORT_ORDERS, |orders| {
            Box::leak(orders.clone().into_boxed_slice()) as &'static [SortOrder]
        });
        Self {
            base: ParserBase::new(ctx, source, domains),
            sort_orders,
        }
    }
}

impl OneManga {
    fn name(&self) -> String {
        self.base.source.name.to_owned()
    }

    fn parse_list(&self, doc: &Document) -> Manga {
        let url = format!("https://{}", self.base.domain());
        let author = doc
            .select_first("div.elementor-widget-text-editor ul li:contains(Auteur(s))")
            .map(|e| e.text().replace("Auteur(s): ", ""))
            .unwrap_or_default();
        let alt_title = doc
            .select_first("div.elementor-widget-text-editor ul li:contains(Nom(s) Alternatif(s))")
            .map(|e| e.text().replace("Nom(s) Alternatif(s) :", ""))
            .filter(|s| !s.is_empty());
        Manga {
            id: self.base.uid(&url),
            url: url.clone(),
            public_url: url,
            cover_url: doc
                .select_first("div.elementor-widget-container img")
                .and_then(|e| e.src()),
            title: doc
                .select_first("ul.elementor-nav-menu li a")
                .map(|e| e.text())
                .unwrap_or_default(),
            alt_titles: alt_title.into_iter().collect(),
            rating: RATING_UNKNOWN,
            tags: OrderedSet::new(),
            authors: [author].into_iter().collect(),
            description: Some(
                doc.select_last("div.elementor-widget-text-editor ul li")
                    .map(|e| e.text())
                    .unwrap_or_default(),
            ),
            state: None,
            content_rating: self.base.source_content_rating(),
            chapters: None,
            large_cover_url: None,
            source: self.name(),
        }
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let chapter_list = doc.select_first_or_err("#All_chapters")?;
        let mut chapters = Vec::new();
        for (index, anchor) in chapter_list.select("ul li a").into_iter().rev().enumerate() {
            let url = anchor.attr_as_relative_url("href")?;
            chapters.push(MangaChapter {
                id: self.base.uid(&url),
                title: Some(anchor.text()),
                number: index as f32 + 1.0,
                volume: 0,
                url,
                scanlator: None,
                upload_date: 0,
                branch: None,
                source: self.name(),
            });
        }
        Ok(Manga {
            chapters: Some(chapters),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, doc: &Document) -> Vec<MangaPage> {
        doc.select("div.elementor-widget-container img")
            .into_iter()
            .filter_map(|img| img.require_src().ok())
            .map(|url| MangaPage {
                id: self.base.uid(&url),
                url,
                preview: None,
                source: self.name(),
            })
            .collect()
    }
}

#[async_trait]
impl MangaParser for OneManga {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        self.sort_orders
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities::default()
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![self.base.domain_key.clone(), self.base.user_agent_key.clone()]
    }

    async fn get_list(
        &self,
        _offset: usize,
        _order: SortOrder,
        _filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let response = self
            .base
            .web()
            .get(&format!("https://{}", self.base.domain()))
            .await?;
        Ok(vec![self.parse_list(&Document::from_response(&response))])
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let response = self.base.web().get(&self.base.absolute_url(&manga.url)).await?;
        self.parse_details(manga, &Document::from_response(&response))
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let response = self.base.web().get(&self.base.absolute_url(&chapter.url)).await?;
        Ok(self.parse_pages(&Document::from_response(&response)))
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    fn parser() -> OneManga {
        let pack: super::super::Pack<OneMangaConfig> = toml::from_str(
            "[[source]]\nname = 'TESTONEMANGA'\ntitle = 'Test'\nlocale = 'fr'\ndomains = ['example.org']",
        )
        .unwrap();
        let def = Arc::new(pack.sources.into_iter().next().unwrap());
        let source: &'static SourceInfo = Box::leak(Box::new(SourceInfo::new("TESTONEMANGA", "Test", "fr")));
        OneManga::create(
            ParserContext::new(rustatsu_net::HttpClient::new().unwrap()),
            source,
            &["example.org"],
            def,
        )
    }

    #[test]
    fn parses_home_page_fields() {
        let parser = parser();
        let doc = Document::parse(
            "<ul class='elementor-nav-menu'><li><a>Series name</a></li></ul><div class='elementor-widget-container'><img src='/cover.jpg'></div><div class='elementor-widget-text-editor'><ul><li>Auteur(s): Author</li><li>Nom(s) Alternatif(s) : Alias</li><li>Summary</li></ul></div>",
            Url::parse("https://example.org").unwrap(),
        );
        let manga = parser.parse_list(&doc);
        assert_eq!(manga.title, "Series name");
        assert_eq!(manga.authors.first().map(String::as_str), Some("Author"));
        assert_eq!(manga.cover_url.as_deref(), Some("https://example.org/cover.jpg"));
        assert_eq!(manga.description.as_deref(), Some("Summary"));
    }

    #[test]
    fn reverses_chapters_and_resolves_pages() {
        let parser = parser();
        let doc = Document::parse(
            "<div id='All_chapters'><ul><li><a href='/chapter/1'>Chapter 1</a></li><li><a href='/chapter/2'>Chapter 2</a></li></ul></div>",
            Url::parse("https://example.org/manga").unwrap(),
        );
        let manga = parser.base.manga_stub("/");
        let details = parser.parse_details(&manga, &doc).unwrap();
        let chapters = details.chapters.unwrap();
        assert_eq!(chapters[0].title.as_deref(), Some("Chapter 2"));
        assert_eq!(chapters[0].number, 1.0);
        let pages = parser.parse_pages(&Document::parse(
            "<div class='elementor-widget-container'><img src='/1.jpg'></div>",
            Url::parse("https://example.org/chapter/2").unwrap(),
        ));
        assert_eq!(pages[0].url, "https://example.org/1.jpg");
    }
}
