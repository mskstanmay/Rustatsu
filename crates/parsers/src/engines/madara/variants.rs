//! Madara subclasses that override functions, not only values. Ported by hand from
//! `site/madara/`: `all/Manhwa18Cc.kt`, `all/Manga18Fx.kt`, `en/MangaDna.kt`,
//! `en/MangaDass.kt`, `en/Manhwaden.kt`, `en/Manhuaplus.kt`, `en/Mangagg.kt`,
//! `th/ManhwaBreakup.kt`, `all/Ero18x.kt`, `all/ManhwaRaw.kt`, `es/ManhwaEs.kt`,
//! `es/ManhwaLatino.kt`, `vi/HentaiCube.kt` and `fr/ToonFr.kt`.

use super::*;
use crate::util::last_path_segment;

/// Annotation, domain and value overrides copied from the Kotlin files.
///
/// `ManhwaBreakup.getPages` also has a branch for scrambled images behind a packed
/// script, but its regex was mangled upstream (it contains `KATEX_INLINE_OPEN`) and
/// never matches, so upstream only ever returns the plain images. Same here.
pub const HAND_PACK: &str = r#"
[[source]]
name = "MANHWA18CC"
title = "Manhwa18.cc"
content_type = "HENTAI"
domains = ["manhwa18.cc"]
variant = "manhwa18_cc"
page_size = 24
first_page = 1
source_locale = "en"
date_pattern = "dd MMM yyyy"
list_url = "webtoons/"
tag_prefix = "webtoon-genre/"
without_ajax = true
select_test_async = "ul.row-content-chapter"
select_date = "span.chapter-time"
select_chapter = "li.a-h"
select_body_page = "div.read-content"
direct_images = "img"
absolute_pages = true
origin = "madara/all/Manhwa18Cc.kt"

[[source]]
name = "MANGA18FX"
title = "Manga18Fx"
content_type = "HENTAI"
domains = ["manga18fx.com"]
variant = "manga18_fx"
first_page = 1
source_locale = "en"
date_pattern = "dd MMM yy"
sort_orders = ["UPDATED"]
list_url = ""
select_test_async = "ul.row-content-chapter"
select_date = "span.chapter-time"
select_chapter = "li.a-h"
select_body_page = "div.read-content"
origin = "madara/all/Manga18Fx.kt"

[[source]]
name = "MANGADNA"
title = "MangaDna"
locale = "en"
content_type = "HENTAI"
domains = ["mangadna.com"]
variant = "manga_dna"
page_size = 20
date_pattern = "dd MMM yyyy"
without_ajax = true
select_desc = "div.dsct"
select_chapter = "li.a-h"
select_body_page = "div.read-manga div.read-content"
direct_images = "img"
origin = "madara/en/MangaDna.kt"

[[source]]
name = "MANGADASS"
title = "MangaDass"
locale = "en"
content_type = "HENTAI"
domains = ["mangadass.com"]
variant = "manga_dass"
page_size = 20
first_page = 1
date_pattern = "dd MMM yyyy"
without_ajax = true
select_desc = "div.ss-manga"
select_chapter = "li.a-h"
select_body_page = "div.read-manga div.read-content"
direct_images = "img"
origin = "madara/en/MangaDass.kt"

[[source]]
name = "MANHWADEN"
title = "ManhwaDen"
locale = "en"
content_type = "HENTAI"
domains = ["www.manhwaden.com"]
page_size = 10
direct_images = "p img[src]"
origin = "madara/en/Manhwaden.kt"

[[source]]
name = "MANHUAPLUS"
title = "ManhuaPlus"
locale = "en"
domains = ["manhuaplus.com"]
without_ajax = true
direct_images = "img"
origin = "madara/en/Manhuaplus.kt"

[[source]]
name = "MANHWABREAKUP"
title = "ManhwaBreakup"
locale = "th"
domains = ["www.manhwabreakup.com"]
date_pattern = "MMMM dd, yyyy"
without_ajax = true
select_body_page = ".reading-content"
direct_images = "img"
origin = "madara/th/ManhwaBreakup.kt"

[[source]]
name = "MANGAGG"
title = "MangaGg"
locale = "en"
domains = ["mangagg.com"]
variant = "manga_gg"
tag_prefix = "genre/"
date_pattern = "MM/dd/yyyy"
origin = "madara/en/Mangagg.kt"

[[source]]
name = "ERO18X"
title = "Ero18x"
content_type = "HENTAI"
domains = ["ero18x.com"]
page_size = 10
source_locale = "en"
date_pattern = "MM/dd"
new_chapter_label = "Newly Published!"
origin = "madara/all/Ero18x.kt"

[[source]]
name = "MANHWARAW"
title = "ManhwaRaw"
content_type = "HENTAI"
domains = ["manhwa-raw.com"]
page_size = 10
date_pattern = "MM/dd"
select_chapter_name = "a h4"
new_chapter_label = "Newly Published!"
origin = "madara/all/ManhwaRaw.kt"

[[source]]
name = "MANHWA_ES"
title = "Manhwa-Es"
locale = "es"
domains = ["manhwa-es.com"]
page_size = 10
date_pattern = "MM/dd"
select_chapter_name = ".mini-letters a"
new_chapter_label = "¡Recién publicado!"
origin = "madara/es/ManhwaEs.kt"

[[source]]
name = "MANHWALATINO"
title = "ManhwaLatino"
locale = "es"
domains = ["manhwa-latino.com"]
variant = "manhwa_latino"
page_size = 10
date_pattern = "MM/dd"
select_page = "div.page-break img.wp-manga-chapter-img"
select_chapter_name = "a:contains(Capitulo)"
new_chapter_label = "¡Recién publicado!"
origin = "madara/es/ManhwaLatino.kt"

[[source]]
name = "HENTAICUBE"
title = "CBHentai"
locale = "vi"
content_type = "HENTAI"
domains = ["hentaicube.xyz"]
variant = "hentai_cube"
date_pattern = "dd/MM/yyyy"
post_req = true
author_search_supported = true
post_data_req = "action=manga_views&manga="
direct_images = "img"
origin = "madara/vi/HentaiCube.kt"

[[source]]
name = "TOONFR"
title = "ToonFr"
locale = "fr"
content_type = "HENTAI"
domains = ["toonfr.com"]
variant = "toon_fr"
tag_prefix = "webtoon-genre/"
list_url = "webtoon/"
date_pattern = "MMM d"
origin = "madara/fr/ToonFr.kt"
"#;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Variant {
    #[default]
    Base,
    #[serde(rename = "manhwa18_cc")]
    Manhwa18Cc,
    #[serde(rename = "manga18_fx")]
    Manga18Fx,
    MangaDna,
    MangaDass,
    /// `Mangagg.loadChapters`: the chapter list is split into pages.
    MangaGg,
    /// `ManhwaLatino.getChapters`: the chapter list is split into `?t=N` pages.
    ManhwaLatino,
    /// Own list address, genres from their own page, every image is a page.
    HentaiCube,
    /// `ToonFr.loadChapters`: French month names without dots.
    ToonFr,
}

impl Variant {
    /// Subclasses that replace `getListPage` with plain `?orderby=` pages.
    pub fn has_plain_list(self) -> bool {
        !matches!(
            self,
            Self::Base | Self::MangaGg | Self::ManhwaLatino | Self::ToonFr
        )
    }
}

impl Madara {
    /// The list URL of the subclasses that override `getListPage`, else `None`.
    pub(super) fn variant_list_url(
        &self,
        page: i32,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Option<String>> {
        let c = self.cfg();
        if !c.variant.has_plain_list() {
            return Ok(None);
        }
        if c.variant == Variant::HentaiCube {
            return self.cube_list_url(page, order, filter).map(Some);
        }
        let mut url = format!("https://{}", self.domain());
        if let Some(q) = filter.query() {
            url += &format!("/search?q={}&page={page}", url_encoded(q));
            return Ok(Some(url));
        }
        let tag = crate::util::one_or_err(&filter.tags)?;
        let base = match tag {
            Some(tag) => format!("/{}{}", c.tag_prefix, tag.key),
            None => format!("/{}", c.list_url),
        };
        match c.variant {
            Variant::Manhwa18Cc => {
                url += &base;
                if page > 1 {
                    url += &page.to_string();
                }
            }
            Variant::Manga18Fx => {
                match (tag, page > 1) {
                    (Some(_), true) => url += &format!("{base}/{page}"),
                    (Some(_), false) => url += &base,
                    (None, true) => url += &format!("/page/{page}"),
                    (None, false) => {}
                }
                return Ok(Some(url));
            }
            // `listUrl` ends with a slash, so upstream asks for "/manga//page/1" and
            // "/manga//1"; the sites accept that.
            Variant::MangaDna if tag.is_none() => url += &format!("{base}/page/{page}"),
            _ => url += &format!("{base}/{page}"),
        }
        url += "?orderby=";
        url += match order {
            SortOrder::Popularity if c.variant == Variant::MangaDass => "views",
            SortOrder::Popularity => "trending",
            SortOrder::Newest if c.variant == Variant::MangaDass => "new-manga",
            SortOrder::Alphabetical => "alphabet",
            SortOrder::Rating => "rating",
            _ => "latest",
        };
        Ok(Some(url))
    }

    pub(super) fn parse_variant_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        let (items, rating) = match self.cfg().variant {
            Variant::Manhwa18Cc => ("div.manga-lists div.manga-item", ".item-rate span"),
            Variant::Manga18Fx => ("div.listupd div.page-item", "div.item-rate span"),
            Variant::MangaDna => ("div.home-item", "div.hitem-rate span"),
            // The base list markup.
            _ => return self.parse_manga_list(doc),
        };
        doc.select(items)
            .into_iter()
            .map(|div| {
                let href = div.select_first_or_err("a")?.attr_as_relative_url("href")?;
                let mut manga = self.base.manga(
                    &href,
                    div.select_first("h3")
                        .or_else(|| div.select_first("h4"))
                        .map(|e| e.text())
                        .unwrap_or_default(),
                    div.select_first("img").and_then(|i| i.src()),
                );
                manga.public_url = to_absolute_url(&href, div.host().unwrap_or(&self.domain()));
                manga.rating = div
                    .select_first(rating)
                    .and_then(|e| e.own_text().trim().parse::<f32>().ok())
                    .map_or(RATING_UNKNOWN, |r| r / 5.0);
                Ok(manga)
            })
            .collect()
    }

    /// `MangaDna.getDetails` / `MangaDass.getDetails` (identical).
    pub(super) fn parse_dna_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let body = doc.body();
        let state = body
            .select_first("div.post-content_item:contains(Status)")
            .and_then(|e| e.select_last("div.summary-content"))
            .and_then(|e| {
                // Upstream does not lowercase the text here.
                let t = e.text();
                [(ONGOING, MangaState::Ongoing), (FINISHED, MangaState::Finished)]
                    .into_iter()
                    .find(|(set, _)| set.contains(&t.as_str()))
                    .map(|(_, s)| s)
            });
        let alt = match body
            .select_first(".post-content_item:contains(Alt) .summary-content")
            .or_else(|| {
                body.select_first(".post-content_item:contains(Nomes alternativos: ) .summary-content")
            }) {
            Some(e) => table_value(&e)?.text_or_null(),
            None => None,
        };
        let root = doc.select_first_or_err("div.panel-manga-chapter")?;
        Ok(Manga {
            tags: body
                .select(&self.cfg().select_genre)
                .into_iter()
                .map(|a| {
                    self.base
                        .tag(last_path_segment(a.attr("href")), to_title_case(&a.text()))
                })
                .collect(),
            description: Some(elements_html(&body.select(&self.cfg().select_desc))),
            alt_titles: alt.into_iter().collect(),
            state,
            chapters: Some(self.parse_chapters(&root)?),
            ..manga.clone()
        })
    }

    pub(super) fn parse_direct_pages(&self, doc: &Document, images: &str) -> Result<Vec<MangaPage>> {
        let domain = self.domain();
        doc.select_first_or_err(&self.cfg().select_body_page)?
            .select(images)
            .into_iter()
            .map(|img| {
                let src = img.require_src()?;
                Ok(self.base.page(if self.cfg().absolute_pages {
                    src
                } else {
                    to_relative_url(&src, &domain)
                }))
            })
            .collect()
    }

    /// `Mangagg.loadChapters`: `/ajax/chapters/?t=N` until a page is empty.
    pub(super) async fn load_paged_chapters(&self, manga_url: &str) -> Result<Vec<MangaChapter>> {
        // Rustatsu-only guard: upstream loops until the site returns an empty page.
        const MAX_PAGES: usize = 500;
        let base = self.base.absolute_url(manga_url);
        let base = base.strip_suffix('/').unwrap_or(&base);
        let mut newest_first: Vec<MangaChapter> = Vec::new();
        for page in 1..=MAX_PAGES {
            let response = self
                .base
                .web()
                .post_form_encoded(&format!("{base}/ajax/chapters/?t={page}"), &[], None)
                .await?;
            let mut chapters = self.parse_chapters(&Document::from_response(&response).root())?;
            if chapters.is_empty() {
                break;
            }
            chapters.reverse();
            newest_first.extend(chapters);
        }
        Ok(numbered_oldest_first(newest_first))
    }

    /// `HentaiCube.getListPage`: author pages, else the plain search page.
    fn cube_list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let Some(author) = filter.author.as_deref().filter(|a| !a.is_empty()) else {
            return self.search_url(page, order, filter);
        };
        let mut url = format!(
            "https://{}/tacgia/{}",
            self.domain(),
            author.to_lowercase().replace(' ', "-")
        );
        if page > 0 {
            url += &format!("/page/{}", page + 1);
        }
        url += "/?m_orderby=";
        url += match order {
            SortOrder::Popularity => "views",
            SortOrder::Newest => "new-manga",
            SortOrder::Rating => "trending",
            SortOrder::Alphabetical | SortOrder::Relevance => "",
            _ => "latest",
        };
        Ok(url)
    }

    fn parse_cube_tags(&self, doc: &Document) -> OrderedSet<MangaTag> {
        doc.select("ul.list-unstyled li a")
            .iter()
            .map(|a| {
                let key = substring_after(a.attr("href"), "/theloai/");
                self.base
                    .tag(key.strip_suffix('/').unwrap_or(key), without_count(&a.text()))
            })
            .collect()
    }

    pub(super) async fn cube_tags(&self) -> Result<OrderedSet<MangaTag>> {
        let mut cache = self.tags.lock().await;
        if let Some(tags) = cache.as_ref() {
            return Ok(tags.clone());
        }
        let tags = self.parse_cube_tags(&self.base.get_doc("/the-loai-genres").await?);
        *cache = Some(tags.clone());
        Ok(tags)
    }

    /// `HentaiCube.createMangaTag`: the site links one genre under several addresses, so a
    /// title's genres are looked up by name in the genre list.
    pub(super) async fn known_tags(&self, tags: &OrderedSet<MangaTag>) -> OrderedSet<MangaTag> {
        let known = self.cube_tags().await.unwrap_or_default();
        match_tags(tags, &known)
    }

    /// `ManhwaLatino.getChapters`: the title page plus `/?t=2`, `/?t=3`, ...
    ///
    /// Deviation: upstream numbers every page from 1 and newest first, so numbers repeat and
    /// run backwards; here chapter 1 is the oldest one.
    pub(super) async fn load_latino_chapters(
        &self,
        manga_url: &str,
        first: rustatsu_net::Response,
    ) -> Result<Vec<MangaChapter>> {
        let (mut newest_first, last_page) = {
            let doc = Document::from_response(&first);
            (self.parse_latino_page(&doc)?, latino_last_page(&doc))
        };
        let url = self.base.absolute_url(manga_url);
        let rest = futures::future::try_join_all((2..=last_page).map(|page| {
            let url = format!("{}/?t={page}", url.trim_end_matches('/'));
            async move { self.parse_latino_page(&self.base.get_doc(&url).await?) }
        }))
        .await?;
        newest_first.extend(rest.into_iter().flatten());
        Ok(numbered_oldest_first(newest_first))
    }

    fn parse_latino_page(&self, doc: &Document) -> Result<Vec<MangaChapter>> {
        let mut chapters = self.parse_chapters(&doc.select_first_or_err("div.content-area")?)?;
        chapters.reverse();
        Ok(chapters)
    }

    pub(super) async fn load_toon_fr_chapters(&self, manga_url: &str) -> Result<Vec<MangaChapter>> {
        let url = format!(
            "{}/ajax/chapters/",
            self.base.absolute_url(manga_url).trim_end_matches('/')
        );
        let response = self.base.web().post_form_encoded(&url, &[], None).await?;
        self.parse_toon_fr_chapters(&Document::from_response(&response))
    }

    fn parse_toon_fr_chapters(&self, doc: &Document) -> Result<Vec<MangaChapter>> {
        crate::util::chapters::map_chapters(&doc.select("li.wp-manga-chapter"), true, |i, li| {
            let a = li.select_first_or_err("a")?;
            // Unlike the base class, the id is made from the address with its parameter.
            let href = a.attr_as_relative_url("href")? + "?style=list";
            let date = li
                .select_first("span.chapter-release-date i")
                .map(|e| french_months(&e.text()));
            Ok(Some(MangaChapter {
                upload_date: parse_chapter_date(&self.date_format, date.as_deref()),
                ..self.base.chapter(&href, Some(a.text()), i as f32 + 1.0)
            }))
        })
    }

    pub(super) fn parse_variant_tags(&self, doc: &Document) -> Result<OrderedSet<MangaTag>> {
        let menu = match self.cfg().variant {
            Variant::Manhwa18Cc => "div.sub-menu",
            Variant::Manga18Fx => "div.genre-menu",
            _ => return self.parse_tags(doc),
        };
        Ok(doc
            .select_first_or_err(menu)?
            .select("ul li")
            .into_iter()
            .filter_map(|li| {
                let a = li.select_first("a")?;
                let href = a.attr("href");
                let key = crate::util::substring_after_last_or_empty(
                    href.strip_suffix('/').unwrap_or(href),
                    &self.cfg().tag_prefix,
                );
                let title = crate::util::non_empty(Some(a.own_text()))
                    .or_else(|| a.select_first(".menu-image-title").map(|e| e.text()))?;
                (!key.is_empty()).then(|| self.base.tag(key, to_title_case(&title)))
            })
            .collect())
    }
}

fn numbered_oldest_first(newest_first: Vec<MangaChapter>) -> Vec<MangaChapter> {
    newest_first
        .into_iter()
        .rev()
        .enumerate()
        .map(|(i, c)| MangaChapter {
            number: i as f32 + 1.0,
            ..c
        })
        .collect()
}

/// The last `?t=N` page. Upstream asks for a fourth page when it sees three ("fix some
/// mangas").
fn latino_last_page(doc: &Document) -> i32 {
    let last = doc
        .select("div.pagination .page a")
        .iter()
        .filter_map(|a| {
            crate::util::substring_after_last(a.attr("href"), "=")
                .parse()
                .ok()
        })
        .fold(1, i32::max);
    if last == 3 { 4 } else { last }
}

/// "Drama (12)" -> "Drama".
fn without_count(title: &str) -> String {
    static COUNT: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"\(\d+\)").expect("regex"));
    COUNT.replace_all(title, "").trim().to_owned()
}

fn match_tags(tags: &OrderedSet<MangaTag>, known: &OrderedSet<MangaTag>) -> OrderedSet<MangaTag> {
    tags.iter()
        .filter_map(|tag| {
            let title = without_count(&tag.title).to_lowercase();
            known.iter().find(|k| k.title.to_lowercase() == title).cloned()
        })
        .collect()
}

/// `ToonFr.dateReplace`: the site writes "Jan 5", the date format expects "janv. 5".
fn french_months(date: &str) -> String {
    [
        ("jan", "janv."),
        ("fév", "févr."),
        ("mar", "mars"),
        ("avr", "avr."),
        ("juil", "juil."),
        ("sep", "sept."),
        ("nov", "nov."),
        ("oct", "oct."),
        ("déc", "déc."),
    ]
    .iter()
    .fold(date.to_lowercase(), |d, (from, to)| d.replace(from, to))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::{load_pack, validate_pack};

    fn variant(name: &str) -> Arc<dyn MangaParser> {
        let entry = load_pack::<Madara>(HAND_PACK)
            .unwrap()
            .into_iter()
            .find(|e| e.info.name == name)
            .unwrap();
        (entry.factory)(ParserContext::new(rustatsu_net::HttpClient::new().unwrap()))
    }

    fn madara(name: &str) -> Madara {
        let pack: super::super::super::Pack<MadaraConfig> = toml::from_str(HAND_PACK).unwrap();
        let def = pack.sources.into_iter().find(|d| d.name == name).unwrap();
        Madara::create(
            ParserContext::new(rustatsu_net::HttpClient::new().unwrap()),
            variant(name).source(),
            &["site.test"],
            Arc::new(def),
        )
    }

    fn doc(html: &str) -> Document {
        Document::parse(html, url::Url::parse("https://site.test/x").unwrap())
    }

    #[test]
    fn hand_pack_is_valid() {
        assert_eq!(validate_pack::<Madara>(HAND_PACK).unwrap(), []);
    }

    #[test]
    fn list_urls_match_the_kotlin_overrides() {
        let url = |name: &str, page, order| {
            madara(name)
                .variant_list_url(page, order, &MangaListFilter::default())
                .unwrap()
        };
        assert_eq!(
            url("MANHWA18CC", 1, SortOrder::Updated).unwrap(),
            "https://site.test/webtoons/?orderby=latest"
        );
        assert_eq!(
            url("MANHWA18CC", 2, SortOrder::Popularity).unwrap(),
            "https://site.test/webtoons/2?orderby=trending"
        );
        assert_eq!(
            url("MANGA18FX", 1, SortOrder::Updated).unwrap(),
            "https://site.test"
        );
        assert_eq!(
            url("MANGA18FX", 3, SortOrder::Updated).unwrap(),
            "https://site.test/page/3"
        );
        assert_eq!(
            url("MANGADNA", 1, SortOrder::Rating).unwrap(),
            "https://site.test/manga//page/1?orderby=rating"
        );
        assert_eq!(
            url("MANGADASS", 2, SortOrder::Newest).unwrap(),
            "https://site.test/manga//2?orderby=new-manga"
        );
        assert_eq!(url("MANGAGG", 0, SortOrder::Updated), None);
        assert_eq!(url("MANHUAPLUS", 0, SortOrder::Updated), None);
    }

    #[test]
    fn dna_details_and_pages() {
        let p = madara("MANGADNA");
        let list = p
            .parse_variant_list(&doc(
                r#"<div class="home-item"><a href="/manga/a"><img data-src="/c.jpg"></a>
                <div class="hcontent"><h3>Title A</h3></div><div class="hitem-rate"><span>4</span></div></div>"#,
            ))
            .unwrap();
        assert_eq!(list[0].title, "Title A");
        assert_eq!(list[0].rating, 0.8);
        let m = p
            .parse_dna_details(
                &list[0],
                &doc(r#"<div class="post-content_item"><h5>Status</h5><div class="summary-content">ongoing</div></div>
                <div class="genres-content"><a href="/manga-genre/drama/">drama</a></div><div class="dsct">Text</div>
                <div class="panel-manga-chapter"><li class="a-h"><a href="/manga/a/2">Chapter 2</a></li>
                <li class="a-h"><a href="/manga/a/1">Chapter 1</a></li></div>"#),
            )
            .unwrap();
        assert_eq!(m.state, Some(MangaState::Ongoing));
        assert_eq!(m.tags[0].key, "drama");
        let chapters = m.chapters.unwrap();
        assert_eq!(chapters[0].url, "/manga/a/1?style=list");
        assert_eq!(chapters[1].number, 2.0);
        let pages = p
            .parse_direct_pages(
                &doc(
                    r#"<div class="read-manga"><div class="read-content"><img src="https://cdn.test/1.jpg">
                    <img src="/2.jpg"></div></div>"#,
                ),
                "img",
            )
            .unwrap();
        assert_eq!(pages[0].url, "https://cdn.test/1.jpg");
        assert_eq!(pages[1].url, "/2.jpg");
    }

    #[test]
    fn new_chapter_labels_and_names() {
        let p = madara("MANHWARAW");
        let page = doc(
            r#"<ul><li class="wp-manga-chapter"><a href="/m/a/2/"><h4>Ch 2</h4> x</a><a class="c-new-tag" title="Newly Published!"></a></li>
            <li class="wp-manga-chapter"><a href="/m/a/1/">Ch 1</a><span class="chapter-release-date"><i>03/05</i></span></li></ul>"#,
        );
        let chapters = p.parse_chapters(&page.body()).unwrap();
        assert_eq!(chapters[0].title.as_deref(), Some("Ch 1"));
        assert_eq!(chapters[0].url, "/m/a/1/?style=list");
        assert_ne!(chapters[0].upload_date, 0);
        assert_eq!(chapters[1].title.as_deref(), Some("Ch 2"));
        assert_eq!(chapters[1].upload_date, start_of_day(0));
        // The label belongs to the other sites only.
        let other = madara("MANHWA_ES").parse_chapters(&page.body()).unwrap();
        assert_eq!(other[1].upload_date, 0);
    }

    #[test]
    fn latino_pages_are_joined() {
        let p = madara("MANHWALATINO");
        let page = |n: i32| {
            doc(&format!(
                r#"<li class="wp-manga-chapter"><a href="/other/">Not this one</a></li><div class="content-area">
                <li class="wp-manga-chapter"><a href="/m/a/{n}/"><img></a><a href="/m/a/{n}/">Capitulo {n}</a></li></div>
                <div class="pagination"><span class="page"><a href="/m/a/?t=2">2</a></span><span class="page"><a href="/m/a/?t=3">3</a></span></div>"#
            ))
        };
        let new = p
            .parse_chapters(
                &doc(r#"<li class="wp-manga-chapter"><a href="/m/a/3/">Capitulo 3</a><a class="c-new-tag" title="¡Recién publicado!"></a></li>"#)
                    .body(),
            )
            .unwrap();
        let age = chrono::Utc::now().timestamp_millis() - new[0].upload_date;
        assert!((60_000..70_000).contains(&age), "{age}");
        assert_eq!(latino_last_page(&page(2)), 4);
        assert_eq!(latino_last_page(&doc("")), 1);
        let mut all = p.parse_latino_page(&page(2)).unwrap();
        all.extend(p.parse_latino_page(&page(1)).unwrap());
        let all = numbered_oldest_first(all);
        let read: Vec<_> = all
            .iter()
            .map(|c| (c.title.as_deref().unwrap(), c.number))
            .collect();
        assert_eq!(read, [("Capitulo 1", 1.0), ("Capitulo 2", 2.0)]);
        // `select_page` matches the image itself here, not a box around it.
        let pages = p
            .parse_pages(
                &doc(r#"<div class="main-col-inner"><div class="reading-content"><div class="page-break"><img class="wp-manga-chapter-img" src="/1.jpg"><img src="/ad.jpg"></div></div></div>"#),
                "u",
            )
            .unwrap();
        assert_eq!(pages.len(), 1);
    }

    #[test]
    fn cube_lists_and_tags() {
        let p = madara("HENTAICUBE");
        let url =
            |page, order, filter: &MangaListFilter| p.variant_list_url(page, order, filter).unwrap().unwrap();
        let author = MangaListFilter {
            author: Some("Some One".into()),
            ..Default::default()
        };
        assert_eq!(
            url(1, SortOrder::Rating, &author),
            "https://site.test/tacgia/some-one/page/2/?m_orderby=trending"
        );
        assert_eq!(
            url(0, SortOrder::Updated, &MangaListFilter::search("a b")),
            "https://site.test/?s=a+b&post_type=wp-manga&m_orderby=latest"
        );
        let known = p.parse_cube_tags(&doc(
            r#"<ul class="list-unstyled"><li><a href="https://site.test/theloai/hoc-duong/">Học Đường (12)</a></li></ul>"#,
        ));
        assert_eq!(
            (known[0].key.as_str(), known[0].title.as_str()),
            ("hoc-duong", "Học Đường")
        );
        let of_title = [p.base.tag("x", "học đường (12)"), p.base.tag("y", "Unknown")].into();
        assert_eq!(match_tags(&of_title, &known), known);
    }

    #[test]
    fn toon_fr_dates() {
        let p = madara("TOONFR");
        let chapters = p
            .parse_toon_fr_chapters(&doc(
                r#"<li class="wp-manga-chapter"><a href="/webtoon/a/2/">Chapitre 2</a><span class="chapter-release-date"><i>Fév 3</i></span></li>
                <li class="wp-manga-chapter"><a href="/webtoon/a/1/">Chapitre 1</a></li>"#,
            ))
            .unwrap();
        assert_eq!(chapters[0].upload_date, 0);
        // 3 February 1970, as the site gives no year.
        assert_eq!(chapters[1].upload_date, 33 * 86_400_000);
        assert_eq!(chapters[1].id, p.base.uid("/webtoon/a/2/?style=list"));
    }
}
