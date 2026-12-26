//! Adult gallery engine. Port of `site/galleryadults/GalleryAdultsParser.kt`.

use std::sync::Arc;

use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::sites::prelude::*;
use crate::util::html::try_selector;
use crate::util::locale::english_language_name;

/// The upstream subclasses that still answered in December 2026.
pub const HAND_PACK: &str = r##"
[[source]]
name = "ASMHENTAI"
title = "AsmHentai"
content_type = "HENTAI"
domains = ["asmhentai.com"]
variant = "asm"
gallery = ".preview_item"
gallery_link = ".image a"
gallery_img = ".image img"
path_tag_url = "/tags/?page="
tags = ".tags_page ul.tags"
author = "div.tags:contains(Artists:) .tag_list a span.tag"
image = "#fimg"
locales = ["en", "ja", "zh", "tr"]
origin = "galleryadults/all/AsmHentai.kt"

[[source]]
name = "HENTAIFORCE"
title = "HentaiForce"
content_type = "HENTAI"
domains = ["hentaiforce.net"]
variant = "force"
page_size = 30
gallery = ".gallery"
gallery_link = "a.gallery-thumb"
path_tag_url = "/tags/popular/"
tags = ".tag-listing"
url_chapter = "#gallery-main-cover a"
tag = "div.tag-container:contains(Tags:)"
author = "div.tag-container:contains(Artists:) a"
language = "div.tag-container:contains(Languages:) a"
image = ".gallery-reader-img-wrapper img"
locales = ["en", "fr", "ja", "zh", "es", "ru", "ko", "de", "id", "it", "pt", "th", "vi"]
origin = "galleryadults/all/HentaiForce.kt"

[[source]]
name = "HENTAIERA"
title = "HentaiEra"
content_type = "HENTAI"
domains = ["hentaiera.com"]
variant = "era"
page_size = 25
tags = ".tags_section"
tag = ".galleries_info li:contains(Tags) div.info_tags"
author = ".galleries_info li:contains(Artists) span.item_name"
language = ".galleries_info li:contains(Languages) div.info_tags .item_name"
locales = ["en", "fr", "ja", "es", "ru", "ko", "de"]
origin = "galleryadults/all/HentaiEra.kt"

[[source]]
name = "NHENTAI_XXX"
title = "NHentai.xxx"
content_type = "HENTAI"
domains = ["nhentai.xxx"]
variant = "nxxx"
page_size = 25
gallery = "div.galleries_box .gallery_item, #related-container .gallery_item"
gallery_link = "a"
gallery_title = ".caption"
path_tag_url = "/tags/popular?page="
title_selector = "h1"
tags = "div.tags_items"
tag = ".tags:contains(Tags)"
author = ".tags:contains(Artists) span.tag_name"
language = ".tags:contains(Languages) a:not([href=\"/language/translated/\"]) span.tag_name"
image = "#fimg"
locales = ["en", "ja", "zh"]
origin = "galleryadults/all/NHentaiXxxParser.kt"

[[source]]
name = "HENTAIFOX"
title = "HentaiFox"
content_type = "HENTAI"
domains = ["hentaifox.com"]
variant = "fox"
gallery = ".lc_galleries .thumb, .related_galleries .thumb"
path_tag_url = "/tags/popular/pag/"
tags = ".list_tags"
tag = "ul.tags"
language = "ul.languages a.tag_btn"
origin = "galleryadults/all/HentaiFox.kt"

# `url_chapter` is `#main-cover a` upstream; the site made it a class of the link.
[[source]]
name = "HENTAI3"
title = "3Hentai"
content_type = "HENTAI"
domains = ["3hentai.net"]
variant = "hentai3"
page_size = 30
gallery = ".doujin"
gallery_link = "a"
gallery_title = ".title"
path_tag_url = "/tags-popular/"
tags = "div.tag-listing-container"
tag = "div.tag-container:contains(Tags)"
author = "div.tag-container:contains(Artists) .filter-elem a"
language = "div.tag-container:contains(Languages) a"
url_chapter = "a.main-cover"
image = ".js-main-img"
locales = ["en", "fr", "ja", "es", "ru", "it", "pt"]
origin = "galleryadults/all/Hentai3.kt"
"##;

/// Subclasses that override functions, not only values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Variant {
    #[default]
    Default,
    Asm,
    Force,
    Era,
    Nxxx,
    Fox,
    Hentai3,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GalleryAdultsConfig {
    pub variant: Variant,
    pub page_size: usize,
    pub gallery: String,
    pub gallery_link: String,
    pub gallery_img: String,
    pub gallery_title: String,
    pub path_tag_url: String,
    pub tags: String,
    /// `selectTitle` (`title` is the source's own name in a pack).
    pub title_selector: String,
    pub tag: String,
    pub author: String,
    pub language: String,
    pub url_chapter: String,
    pub total_page: String,
    /// `idImg`, as a selector.
    pub image: String,
    pub locales: Vec<String>,
    pub origin: Option<String>,
}

impl Default for GalleryAdultsConfig {
    fn default() -> Self {
        Self {
            variant: Variant::Default,
            page_size: 20,
            gallery: ".thumb".into(),
            gallery_link: ".inner_thumb a".into(),
            gallery_img: "img".into(),
            gallery_title: "h2".into(),
            path_tag_url: "/tags/popular/?page=".into(),
            tags: ".tags_page ul.tags li".into(),
            title_selector: "h1.title".into(),
            tag: "div.tags:contains(Tags:) .tag_list".into(),
            author: "ul.artists a.tag_btn".into(),
            language: "div.tags:contains(Languages:) .tag_list a span.tag".into(),
            url_chapter: "#cover a, .cover a, .left_cover a, .g_thumb a, .gallery_left a, .gt_left a".into(),
            total_page: ".total_pages, .num-pages, .tp".into(),
            image: "#gimg".into(),
            locales: [
                "en", "fr", "ja", "zh", "es", "ru", "ko", "de", "id", "it", "pt", "tr", "th", "vi",
            ]
            .map(str::to_owned)
            .to_vec(),
            origin: None,
        }
    }
}

pub struct GalleryAdults {
    base: ParserBase,
    def: Arc<SourceDef<GalleryAdultsConfig>>,
    paged: PagedState,
}

impl Engine for GalleryAdults {
    type Config = GalleryAdultsConfig;

    fn validate(def: &SourceDef<GalleryAdultsConfig>) -> Result<(), String> {
        let c = &def.config;
        [
            &c.gallery,
            &c.gallery_link,
            &c.gallery_img,
            &c.gallery_title,
            &c.tags,
            &c.title_selector,
            &c.tag,
            &c.author,
            &c.language,
            &c.url_chapter,
            &c.total_page,
            &c.image,
        ]
        .into_iter()
        .try_for_each(|css| try_selector(css).map(|_| ()))
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<GalleryAdultsConfig>>,
    ) -> Self {
        Self {
            base: ParserBase::new(ctx, source, domains),
            paged: PagedState::new(def.config.page_size),
            def,
        }
    }
}

fn both_unsupported() -> Error {
    Error::Unsupported("Filtering by both genres and locale is not supported by this source".into())
}

fn language_path(locale: &Locale) -> Result<&'static str> {
    english_language_name(locale.language())
        .ok_or_else(|| Error::Unsupported(format!("Unsupported locale: {locale}")))
}

/// Kotlin `html().substringBefore("<")`: the text before the first child element.
fn leading_text(el: &Element<'_>) -> String {
    substring_before(&el.html(), "<").to_owned()
}

impl GalleryAdults {
    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let root = format!("https://{}", self.domain());
        let variant = self.def.config.variant;
        let popular = order == SortOrder::Popularity;
        let language = filter.locale.as_ref().map(language_path).transpose()?;
        let query = filter.query().map(url_encoded);

        if variant == Variant::Nxxx {
            let mut url = match language {
                Some(_) if !filter.tags.is_empty() => return Err(both_unsupported()),
                Some(lang) => format!("{root}/language/{lang}/?"),
                None => {
                    let terms: Vec<String> =
                        filter.tags.iter().map(|t| t.title.clone()).chain(query).collect();
                    format!("{root}/search/?key={}", terms.join("+"))
                }
            };
            if popular {
                url += "&sort=popular";
            }
            if page > 1 {
                url += &format!("&page={page}");
            }
            return Ok(url);
        }

        // `/tag/<key>` or `/language/<name>` when exactly one of them is chosen.
        let path = match (filter.tags.first(), language) {
            (Some(tag), None) if filter.tags.len() == 1 => Some(format!("{root}/tag/{}", tag.key)),
            (None, Some(lang)) => Some(format!("{root}/language/{lang}")),
            _ => None,
        };
        let sort = if popular { "popular/" } else { "" };
        let combined = path.is_none() && !filter.tags.is_empty();
        Ok(match variant {
            Variant::Default | Variant::Asm | Variant::Nxxx => match (query, path) {
                (Some(q), _) => format!("{root}/search/?q={q}&page={page}"),
                (None, Some(path)) => format!("{path}/?page={page}"),
                (None, None) if combined => return Err(both_unsupported()),
                (None, None) => format!("{root}/?page={page}"),
            },
            Variant::Force => match (query, path) {
                (Some(q), _) => format!("{root}/search?q={q}&page={page}"),
                (None, Some(path)) => format!("{path}/{sort}?{page}"),
                (None, None) if combined => {
                    let mut terms: Vec<String> =
                        filter.tags.iter().map(|t| format!("tag:\"{}\"", t.key)).collect();
                    terms.extend(language.map(|l| format!("language:\"{l}\"")));
                    let sort = if popular { "&sort=popular" } else { "" };
                    format!("{root}/search?q={}{sort}&page={page}", terms.join(" "))
                }
                (None, None) => format!("{root}/page/{page}"),
            },
            Variant::Era => match (query, path) {
                (Some(q), _) => format!("{root}/search/?key={q}&page={page}"),
                (None, Some(path)) => format!("{path}/{sort}?page={page}"),
                (None, None) if combined => {
                    let keys: Vec<&str> = filter.tags.iter().map(|t| t.key.as_str()).collect();
                    let mut url = format!(
                        "{root}/search/?key={} &search=&mg=1&dj=1&ws=1&is=1&ac=1&gc=1",
                        keys.join(" ")
                    );
                    for (param, name) in [
                        ("en", "english"),
                        ("jp", "japanese"),
                        ("es", "spanish"),
                        ("fr", "french"),
                        ("kr", "korean"),
                        ("de", "german"),
                        ("ru", "russian"),
                    ] {
                        let on = language.is_none_or(|l| l == name);
                        url += &format!("&{param}={}", i32::from(on));
                    }
                    url += if popular {
                        "&lt=0&dl=0&pp=1&tr=0"
                    } else {
                        "&lt=1&dl=0&pp=0&tr=0"
                    };
                    format!("{url}&page={page}")
                }
                (None, None) => format!("{root}/?page={page}"),
            },
            Variant::Hentai3 => {
                let sort = |sign| {
                    if popular {
                        format!("{sign}sort=popular")
                    } else {
                        String::new()
                    }
                };
                match (query, filter.tags.first(), language) {
                    (Some(q), ..) => format!("{root}/search?q={q}&page={page}"),
                    (None, Some(tag), None) if filter.tags.len() == 1 => {
                        format!("{root}/tags/{}/{page}{}", tag.key, sort('?'))
                    }
                    (None, None, Some(lang)) => format!("{root}/language/{lang}/{page}{}", sort('?')),
                    (None, None, None) => format!("{root}/{page}"),
                    (None, Some(_), _) => {
                        // Upstream sends the keys as they are in links, with dashes, and
                        // never finds anything.
                        let mut terms: Vec<String> = filter
                            .tags
                            .iter()
                            .map(|t| format!("tag:\"{}\"", t.key.replace('-', " ")))
                            .collect();
                        terms.extend(language.map(|l| format!("language:\"{l}\"")));
                        format!("{root}/search?q={}{}&page={page}", terms.join(" "), sort('&'))
                    }
                }
            }
            Variant::Fox => {
                let paged = |url: String, suffix: String| if page > 1 { url + &suffix } else { url };
                match (query, path) {
                    (Some(q), _) => paged(format!("{root}/search/?q={q}"), format!("&page={page}")),
                    (None, Some(path)) => paged(format!("{path}/{sort}"), format!("/pag/{page}/")),
                    (None, None) if combined => {
                        let mut terms: Vec<&str> = filter.tags.iter().map(|t| t.key.as_str()).collect();
                        terms.extend(language);
                        let url = paged(
                            format!("{root}/search/?q={}", terms.join(" ")),
                            format!("&page={page}"),
                        );
                        if popular { url + "&sort=popular" } else { url }
                    }
                    (None, None) if page == 2 => format!("{root}/page/2/"),
                    (None, None) => paged(root, format!("/pag/{page}/")),
                }
            }
        })
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        let c = &self.def.config;
        doc.select(&c.gallery)
            .into_iter()
            .map(|div| {
                Ok(self.base.manga(
                    &div.select_first_or_err(&c.gallery_link)?
                        .attr_as_relative_url("href")?,
                    cleanup_title(&elements_text(&div.select(&c.gallery_title))),
                    div.select_first(&c.gallery_img).and_then(|i| i.src()),
                ))
            })
            .collect()
    }

    fn parse_tags(&self, root: &Element<'_>) -> OrderedSet<MangaTag> {
        let variant = self.def.config.variant;
        let css = if variant == Variant::Era {
            "a.tag, .gallery_title a"
        } else {
            "a"
        };
        root.select(css)
            .iter()
            .map(|a| {
                let named = |css: &str| a.select_first(css);
                let title = match variant {
                    Variant::Default | Variant::Force | Variant::Hentai3 => to_title_case(&leading_text(a)),
                    Variant::Asm => named(".tag").map_or_else(|| leading_text(a), |t| leading_text(&t)),
                    Variant::Era => named(".item_name").map_or_else(|| a.text(), |t| t.text()),
                    Variant::Nxxx => {
                        to_title_case(&named(".tag_name").map_or_else(|| a.text(), |t| t.text()))
                    }
                    Variant::Fox => named(".list_tag").map_or_else(|| leading_text(a), |t| t.text()),
                };
                self.base.tag(last_path_segment(a.attr("href")), title)
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let c = &self.def.config;
        let era = c.variant == Variant::Era;
        let name = |el: &Element<'_>| if era { el.text() } else { leading_text(el) };
        let title = if era {
            None
        } else {
            doc.select_first(&c.title_selector)
                .and_then(|t| t.text_or_null())
                .map(|t| cleanup_title(&t))
        };
        let languages: Vec<String> = doc.select(&c.language).iter().map(name).collect();
        let chapter_url = doc.select_first_or_err(&c.url_chapter)?.attr("href");
        Ok(Manga {
            title: title.unwrap_or_else(|| manga.title.clone()),
            tags: doc
                .select_first(&c.tag)
                .map(|t| self.parse_tags(&t))
                .unwrap_or_default(),
            authors: doc.select_first(&c.author).iter().map(name).collect(),
            chapters: Some(vec![MangaChapter {
                id: manga.id,
                // Deviation: upstream passes an empty string when no language is listed.
                branch: non_empty(Some(languages.join(" / "))),
                ..self.base.chapter(chapter_url, Some(manga.title.clone()), 1.0)
            }]),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, chapter: &MangaChapter, doc: &Document) -> Result<Vec<MangaPage>> {
        let c = &self.def.config;
        let total: i32 = doc
            .select_first_or_err(&c.total_page)?
            .text()
            .trim()
            .parse()
            .map_err(|_| Error::parse("Number of pages not found", &chapter.url))?;
        if c.variant == Variant::Nxxx {
            let first = doc.select_first_or_err(&c.image)?.require_src()?;
            return Ok((1..=total)
                .map(|n| self.base.page(replace_page_number(&first, n)))
                .collect());
        }
        let url = chapter.url.strip_suffix('/').unwrap_or(&chapter.url);
        let root = substring_before_last(url, "/");
        Ok((1..=total)
            .map(|n| self.base.page(format!("{root}/{n}/")))
            .collect())
    }
}

fn cleanup_title(title: &str) -> String {
    static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]+\]|\([^)]+\)").expect("regex"));
    BRACKETS
        .replace_all(title, "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn replace_page_number(url: &str, n: i32) -> String {
    let (root, file) = url.rsplit_once('/').unwrap_or(("", url));
    match file.rsplit_once('.') {
        Some((_, extension)) => format!("{root}/{n}.{extension}"),
        None => format!("{root}/{n}"),
    }
}

#[async_trait]
impl MangaParser for GalleryAdults {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        match self.def.config.variant {
            Variant::Default | Variant::Asm => &[SortOrder::Updated],
            _ => &[SortOrder::Updated, SortOrder::Popularity],
        }
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        let variant = self.def.config.variant;
        FilterCapabilities {
            is_search_supported: true,
            is_multiple_tags_supported: !matches!(variant, Variant::Default | Variant::Asm),
            is_search_with_filters_supported: variant == Variant::Nxxx,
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

    async fn get_related(&self, seed: &Manga) -> Result<Vec<Manga>> {
        let doc = self.base.get_doc(&seed.url).await?;
        let mut list = self.parse_list(&doc)?;
        list.retain(|m| m.id != seed.id);
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(chapter, &self.base.get_doc(&chapter.url).await?)
    }

    async fn get_page_url(&self, page: &MangaPage) -> Result<String> {
        if self.def.config.variant != Variant::Nxxx {
            return self
                .base
                .get_doc(&page.url)
                .await?
                .select_first_or_err(&self.def.config.image)?
                .require_src();
        }
        // The pages of one gallery can have different formats; the reader page only
        // shows the first one.
        let web = self.base.web();
        if web.head(&page.url).await.is_ok() {
            return Ok(page.url.clone());
        }
        let stem = substring_before_last(&page.url, ".");
        for extension in ["jpg", "webp", "jpeg", "png", "bmp"] {
            let url = format!("{stem}.{extension}");
            if web.head(&url).await.is_ok() {
                return Ok(url);
            }
        }
        Ok(page.url.clone())
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let c = &self.def.config;
        // Only the most popular tags: there are too many of them.
        let pages = futures::future::try_join_all((1..=3).map(|page| async move {
            let doc = self.base.get_doc(&format!("{}{page}", c.path_tag_url)).await?;
            Ok::<_, Error>(self.parse_tags(&doc.select_first_or_err(&c.tags)?))
        }))
        .await?;
        Ok(FilterOptions {
            available_tags: pages.into_iter().flatten().collect(),
            available_locales: c.locales.iter().map(Locale::new).collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::doc;

    fn parser(name: &str) -> GalleryAdults {
        super::super::testing::from_pack(HAND_PACK, name)
    }

    #[test]
    fn list_details_and_pages() {
        let p = parser("HENTAIFOX");
        let list = p
            .parse_list(&doc(r#"<div class="lc_galleries"><div class="thumb"><div class="inner_thumb"><a href="/gallery/1/"><img data-src="https://c/1.jpg"></a></div><h2>[X] Name  (Y) two</h2></div></div>"#))
            .unwrap();
        assert_eq!(
            (list[0].title.as_str(), list[0].url.as_str()),
            ("Name two", "/gallery/1/")
        );
        let m = p
            .parse_details(
                &list[0],
                &doc(
                    r#"<h1 class="title">Full</h1><div class="cover"><a href="/g/1/1/"></a></div>
                <ul class="artists"><li><a class="tag_btn">ann <span>3</span></a></li></ul>
                <ul class="tags"><li><a href="/tag/x/">x y <span>1</span></a></li></ul>
                <ul class="languages"><a class="tag_btn">english <span>1</span></a></ul>"#,
                ),
            )
            .unwrap();
        assert_eq!((m.title.as_str(), m.tags[0].key.as_str()), ("Full", "x"));
        let c = &m.chapters.unwrap()[0];
        assert_eq!((c.url.as_str(), c.id), ("/g/1/1/", list[0].id));
        let pages = p
            .parse_pages(c, &doc(r#"<span class="total_pages">12</span>"#))
            .unwrap();
        assert_eq!((pages.len(), pages[11].url.as_str()), (12, "/g/1/12/"));
    }

    #[test]
    fn variants() {
        let nxxx = parser("NHENTAI_XXX");
        let html = r#"<span class="tp">2</span><img id="fimg" data-src="https://c/9/1.jpg">"#;
        let pages = nxxx
            .parse_pages(&nxxx.base.chapter("/g/9/1", None, 1.0), &doc(html))
            .unwrap();
        assert_eq!(pages[1].url, "https://c/9/2.jpg");
        let mut filter = MangaListFilter {
            locale: Some(Locale::new("ja")),
            ..MangaListFilter::default()
        };
        let url = |name: &str, page, filter: &MangaListFilter| {
            parser(name)
                .list_url(page, SortOrder::Popularity, filter)
                .unwrap()
        };
        assert_eq!(
            url("HENTAIFORCE", 2, &filter),
            "https://hentaiforce.net/language/japanese/popular/?2"
        );
        filter.tags = [nxxx.base.tag("x", "X")].into();
        assert!(url("HENTAIERA", 1, &filter).contains("&en=0&jp=1&es=0"));
        assert_eq!(
            url("HENTAIFOX", 3, &filter),
            "https://hentaifox.com/search/?q=x japanese&page=3&sort=popular"
        );
        assert_eq!(
            url("HENTAIFOX", 2, &MangaListFilter::default()),
            "https://hentaifox.com/page/2/"
        );
        assert_eq!(
            url("HENTAI3", 3, &filter),
            "https://3hentai.net/search?q=tag:\"x\" language:\"japanese\"&sort=popular&page=3"
        );
        filter.locale = None;
        assert_eq!(
            url("HENTAI3", 3, &filter),
            "https://3hentai.net/tags/x/3?sort=popular"
        );
    }
}
