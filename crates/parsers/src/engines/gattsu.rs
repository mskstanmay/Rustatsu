//! Gattsu theme engine. Port of `site/gattsu/GattsuParser.kt`.

use std::sync::Arc;

use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::sites::prelude::*;

/// The upstream subclasses that still answered in December 2026.
pub const HAND_PACK: &str = r#"
[[source]]
name = "UNIVERSOHENTAI"
title = "UniversoHentai"
locale = "pt"
content_type = "HENTAI"
domains = ["universohentai.com"]
tag_prefix = "category"
universo = true
origin = "gattsu/pt/UniversoHentai.kt"

[[source]]
name = "MUNDOHENTAIOFICIAL"
title = "MundoHentaiOficial"
locale = "pt"
content_type = "HENTAI"
domains = ["mundohentaioficial.com"]
tag_url = "tags"
last_link = true
origin = "gattsu/pt/MundoHentaiOficial.kt"

[[source]]
name = "HENTAITOKYO"
title = "HentaiTokyo"
locale = "pt"
content_type = "HENTAI"
domains = ["hentaitokyo.net"]
tag_url = "tags"
origin = "gattsu/pt/HentaiTokyo.kt"
"#;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GattsuConfig {
    pub page_size: usize,
    pub tag_prefix: String,
    pub tag_url: String,
    /// `UniversoHentai`: tags are `/category/` links and all images are on one page.
    pub universo: bool,
    /// `MundoHentaiOficial.parseMangaList` takes the last link of a card, not the first.
    pub last_link: bool,
    pub origin: Option<String>,
}

impl Default for GattsuConfig {
    fn default() -> Self {
        Self {
            page_size: 20,
            tag_prefix: "tag".into(),
            tag_url: "generos".into(),
            universo: false,
            last_link: false,
            origin: None,
        }
    }
}

pub struct Gattsu {
    base: ParserBase,
    def: Arc<SourceDef<GattsuConfig>>,
    paged: PagedState,
}

impl Engine for Gattsu {
    type Config = GattsuConfig;

    fn validate(_def: &SourceDef<GattsuConfig>) -> Result<(), String> {
        Ok(())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<GattsuConfig>>,
    ) -> Self {
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::new(def.config.page_size),
            def,
        }
    }
}

impl Gattsu {
    fn list_url(&self, page: i32, filter: &MangaListFilter) -> Result<String> {
        let root = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            return Ok(format!("{root}/page/{page}/?s={}", url_encoded(q)));
        }
        Ok(match one_or_err(&filter.tags)? {
            Some(tag) => format!("{root}/{}/{}/page/{page}", self.def.config.tag_prefix, tag.key),
            None => format!("{root}/page/{page}"),
        })
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        let domain = self.domain();
        let mut out = Vec::new();
        for li in doc.select("div.lista ul li, div.videos div.video") {
            let a = if self.def.config.last_link {
                li.select_last("a")
            } else {
                li.select_first("a")
            }
            .ok_or_else(|| Error::parse("Link not found", doc.url().as_str()))?;
            let href = a.attr_as_absolute_url("href")?;
            // Some sources include ads in manga lists.
            if href.contains(&domain) {
                out.push(
                    self.base.manga(
                        &href,
                        li.select_last(".thumb-titulo, .video-titulo")
                            .map(|e| e.text())
                            .unwrap_or_default(),
                        li.select_first("img").and_then(|i| i.src()),
                    ),
                );
            }
        }
        Ok(out)
    }

    fn parse_tags(&self, root: &Element<'_>) -> OrderedSet<MangaTag> {
        root.select("a")
            .iter()
            .filter_map(|a| {
                let href = a.attr("href");
                let key = last_path_segment(href);
                if self.def.config.universo {
                    return href.contains("/category/").then(|| self.base.tag(key, a.text()));
                }
                let title = a
                    .select_first(".tag-titulo")
                    .map_or_else(|| key.to_owned(), |e| e.text());
                Some(self.base.tag(key, title))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let chapter_url = doc
            .select_first_or_err("ul.post-fotos li a, ul.paginaPostBotoes a")?
            .attr_as_absolute_url("href")?;
        Ok(Manga {
            description: doc.select_first("div.post-texto").map(|e| e.html()),
            tags: doc
                .select_first(".post-itens li:contains(Tags), .paginaPostInfo li:contains(Categorias)")
                .map(|e| self.parse_tags(&e))
                .unwrap_or_default(),
            authors: doc
                .select_first(".post-itens li:contains(Autor) a, .paginaPostInfo li:contains(Artista) a")
                .map(|e| e.text())
                .into_iter()
                .collect(),
            chapters: Some(vec![MangaChapter {
                id: manga.id,
                ..self.base.chapter(&chapter_url, Some(manga.title.clone()), 1.0)
            }]),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, chapter: &MangaChapter, doc: &Document) -> Result<Vec<MangaPage>> {
        if self.def.config.universo {
            return doc
                .select_first_or_err("#galeria")?
                .select(".galeria-foto img")
                .into_iter()
                .map(|img| Ok(self.base.page(img.require_src()?)))
                .collect();
        }
        // "(Página 1 - 24)"
        let total: i32 = doc
            .select_last("div.galeria-paginacao span")
            .and_then(|e| {
                substring_before_last(substring_after_last(&e.text(), "- "), ")")
                    .parse()
                    .ok()
            })
            .ok_or_else(|| Error::parse("Number of pages not found", &chapter.url))?;
        let base = substring_before_last(&chapter.url, "=");
        Ok((1..=total)
            .map(|i| self.base.page(format!("{base}={i}")))
            .collect())
    }
}

#[async_trait]
impl MangaParser for Gattsu {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Updated]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        // UniversoHentai declares multiple tags upstream, but its list only accepts one.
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
        _order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let list = self.parse_list(&self.base.get_doc(&self.list_url(page, filter)?).await?)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(chapter, &self.base.get_doc(&chapter.url).await?)
    }

    async fn get_page_url(&self, page: &MangaPage) -> Result<String> {
        if self.def.config.universo {
            return Ok(self.base.absolute_url(&page.url));
        }
        self.base
            .get_doc(&page.url)
            .await?
            .select_first_or_err("div.galeria-foto img")?
            .require_src()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let tags = if self.def.config.universo {
            let doc = self.base.get_doc("/tags/").await?;
            self.parse_tags(&doc.select_first_or_err("#menu-topo")?)
        } else {
            let doc = self
                .base
                .get_doc(&format!("/{}/", self.def.config.tag_url))
                .await?;
            let root = doc
                .select_last(".meio-conteudo p, div.lista-tags ul")
                .ok_or_else(|| Error::parse("Tag list not found", doc.url().as_str()))?;
            self.parse_tags(&root)
        };
        Ok(FilterOptions {
            available_tags: tags,
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::doc;

    #[test]
    fn list_details_and_pages() {
        let p: Gattsu = super::super::testing::from_pack(HAND_PACK, "HENTAITOKYO");
        let list = p
            .parse_list(&doc(
                r#"<div class="lista"><ul><li><a href="https://hentaitokyo.net/a/"><img src="/a.jpg"><span class="thumb-titulo">A</span></a></li>
                <li><a href="https://ads.test/">Ad</a></li></ul></div>"#,
            ))
            .unwrap();
        assert_eq!(list.len(), 1);
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<ul class="post-fotos"><li><a href="https://hentaitokyo.net/a/?foto=1"></a></li></ul>
                <ul class="post-itens"><li>Tags: <a href="/tag/x/"><span class="tag-titulo">X</span></a></li></ul>"#),
            )
            .unwrap();
        assert_eq!((m.tags[0].key.as_str(), m.tags[0].title.as_str()), ("x", "X"));
        let c = &m.chapters.unwrap()[0];
        assert_eq!(c.id, list[0].id);
        let pages = p
            .parse_pages(
                c,
                &doc(r#"<div class="galeria-paginacao"><span>(Foto 1 - 3)</span></div>"#),
            )
            .unwrap();
        assert_eq!(pages[2].url, "https://hentaitokyo.net/a/?foto=3");
    }
}
