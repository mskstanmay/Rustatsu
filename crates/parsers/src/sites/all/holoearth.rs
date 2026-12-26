//! HoloEarth (HTML). Port of `site/all/HoloEarthParser.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("HOLOEARTH", "HoloEarth", "");

const DOMAINS: &[&str] = &["holoearth.com"];

pub struct HoloEarth {
    base: ParserBase,
    date_format: DateFormat,
}

impl HoloEarth {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            date_format: DateFormat::new("yyyy.MM.dd", "en"),
        }
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        Ok(doc
            .select_first_or_err(".manga__list")?
            .select("li .manga__item-inner")
            .into_iter()
            .map(|li| {
                let attr = |css: &str, name: &str| {
                    li.select_first(css)
                        .map_or(String::new(), |e| e.attr(name).to_owned())
                };
                let text = |css: &str| elements_text(&li.select(css));
                Manga {
                    alt_titles: [text(".manga__copy")].into(),
                    description: Some(text(".manga__caption")),
                    ..self.base.manga(
                        &attr("a[href]", "href"),
                        text(".manga__title"),
                        Some(attr("img[src]", "src")),
                    )
                }
            })
            .collect())
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let root = doc.select_first_or_err(".manga-detail__wrapper")?;
        let scanlator = root.select_first(".manga-detail__person").map(|e| e.text());
        let chapters = root
            .select(".manga-detail__list-item")
            .into_iter()
            .enumerate()
            .map(|(i, li)| {
                let date = li.select_first_or_err(".manga-detail__list-date")?.text();
                Ok(MangaChapter {
                    scanlator: scanlator.clone(),
                    upload_date: self.date_format.parse_safe(Some(&date)),
                    ..self.base.chapter(
                        li.select_first_or_err(".manga-detail__list-link")?.attr("href"),
                        Some(li.select_first_or_err(".manga-detail__list-title")?.text()),
                        i as f32 + 1.0,
                    )
                })
            })
            .collect::<Result<_>>()?;
        Ok(Manga {
            cover_url: Some(
                root.select_first_or_err(".manga-detail__thumb img")?
                    .attr("src")
                    .to_owned(),
            ),
            chapters: Some(chapters),
            ..manga.clone()
        })
    }

    fn parse_pages(&self, doc: &Document) -> Result<Vec<MangaPage>> {
        // Slides are in right-to-left order.
        Ok(doc
            .select_first_or_err(".manga-detail__swiper-wrapper")?
            .select(".manga-detail__swiper-slide")
            .iter()
            .rev()
            .filter_map(|slide| slide.select_first("img"))
            .map(|img| MangaPage {
                preview: Some(img.attr("src").to_owned()),
                ..self.base.page(img.attr("src"))
            })
            .collect())
    }
}

#[async_trait]
impl MangaParser for HoloEarth {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Newest]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities::default()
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
        // Deviation: the site has one page; upstream returns it again for every offset.
        if offset > 0 {
            return Ok(Vec::new());
        }
        let prefix = match filter.locale.as_ref().map(Locale::language) {
            Some("en") => "/en",
            Some("id") => "/id",
            _ => "",
        };
        self.parse_list(
            &self
                .base
                .get_doc(&format!("{prefix}/alt/holonometria/manga"))
                .await?,
        )
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        Some(link.to_string())
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        self.parse_pages(&self.base.get_doc(&chapter.url).await?)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_locales: ["en", "ja", "id"].map(Locale::new).into(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn details_and_pages() {
        let p = HoloEarth::new(ctx());
        let m = p
            .parse_details(
                &p.base.manga_stub("https://holoearth.com/a"),
                &doc(r#"<div class="manga-detail__wrapper"><div class="manga-detail__thumb"><img src="c.jpg"></div>
                <p class="manga-detail__person">Studio</p><li class="manga-detail__list-item"><a class="manga-detail__list-link" href="https://holoearth.com/a/1"></a>
                <p class="manga-detail__list-title">Ep 1</p><p class="manga-detail__list-date">2024.01.02</p></li></div>"#),
            )
            .unwrap();
        let c = m.chapters.unwrap();
        assert_eq!(c[0].scanlator.as_deref(), Some("Studio"));
        assert!(c[0].upload_date > 0);
        let slide = |n: u8| format!(r#"<div class="manga-detail__swiper-slide"><img src="{n}.jpg"></div>"#);
        let html = format!(
            r#"<div class="manga-detail__swiper-wrapper">{}{}</div>"#,
            slide(2),
            slide(1)
        );
        assert_eq!(p.parse_pages(&doc(&html)).unwrap()[0].url, "1.jpg");
    }
}
