//! FuryoSociety (HTML, one page of titles). Port of `site/fr/FuryoSociety.kt`.

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("FURYOSOCIETY", "FuryoSociety", "fr");

const DOMAINS: &[&str] = &["furyosociety.com"];

const UNITS: &[(&[&str], Unit)] = &[
    (&["seconde"], Unit::Second),
    (&["minute"], Unit::Minute),
    (&["heure"], Unit::Hour),
    (&["jour"], Unit::Day),
    (&["mois"], Unit::Month),
    (&["an"], Unit::Year),
];

pub struct FuryoSociety {
    base: ParserBase,
    date_format: DateFormat,
}

impl FuryoSociety {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS)
                .with_user_agent(rustatsu_net::user_agents::CHROME_DESKTOP),
            date_format: DateFormat::new("dd/MM/yyyy", SOURCE.locale),
        }
    }

    fn parse_list(&self, doc: &Document) -> Result<Vec<Manga>> {
        let mut items = doc.select("div.fs-card-container div.grid-item-container");
        if items.is_empty() {
            items = doc.select("div.container-tight.latest table tr");
        }
        items
            .into_iter()
            .map(|div| {
                let a = div.select_first_or_err("a")?;
                let href = a.attr_as_relative_url("href")?;
                Ok(Manga {
                    public_url: to_absolute_url(&href, div.host().unwrap_or(&self.domain())),
                    ..self.base.manga(
                        &href,
                        div.select_first("div.media-body").unwrap_or(a).text(),
                        div.select_first("img").and_then(|i| i.src()),
                    )
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        let chapters = map_chapters(
            &doc.select("div.list.fs-chapter-list div.element"),
            true,
            |i, div| {
                let href = div
                    .select_first_or_err("div.title a")?
                    .attr_as_relative_url("href")?;
                let text = |css: &str| div.select_first(css).map(|e| e.text()).unwrap_or_default();
                let date = text("div.meta_r").replace("Hier", "1 jour");
                Ok(Some(MangaChapter {
                    upload_date: self.parse_date(&date),
                    ..self.base.chapter(
                        &href,
                        Some(format!("{} : {}", text("div.title"), text("div.name"))),
                        i as f32 + 1.0,
                    )
                }))
            },
        )?;
        Ok(Manga {
            description: Some(
                doc.select_first("div.fs-comic-description")
                    .map(|e| e.html())
                    .unwrap_or_default(),
            ),
            chapters: Some(chapters),
            content_rating: Some(if doc.select_first(".adult-text").is_some() {
                ContentRating::Adult
            } else {
                ContentRating::Safe
            }),
            ..manga.clone()
        })
    }

    fn parse_date(&self, date: &str) -> i64 {
        let d = date.to_lowercase();
        const ENDINGS: &[&str] = &[
            " an",
            " mois",
            " jour",
            " jours",
            " heure",
            " heures",
            " minute",
            " minutes",
            " seconde",
            " secondes",
        ];
        if d.starts_with("il y a") || ENDINGS.iter().any(|e| d.ends_with(e)) {
            relative_date(&d, UNITS)
        } else {
            self.date_format.parse_safe(Some(date))
        }
    }
}

#[async_trait]
impl MangaParser for FuryoSociety {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Alphabetical, SortOrder::Updated]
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
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        if offset > 0 {
            return Ok(Vec::new());
        }
        if filter.query().is_some() {
            return Err(Error::Unsupported(
                "search is not supported by this source".into(),
            ));
        }
        let path = if order == SortOrder::Alphabetical {
            "/mangas"
        } else {
            "/"
        };
        self.parse_list(&self.base.get_doc(path).await?)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let domain = self.domain();
        self.base
            .get_doc(&chapter.url)
            .await?
            .select("div.main-img img")
            .into_iter()
            .map(|img| Ok(self.base.page(to_relative_url(&img.require_src()?, &domain))))
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn list_and_details() {
        let p = FuryoSociety::new(ctx());
        let list = p
            .parse_list(&doc(
                r#"<div class="fs-card-container"><div class="grid-item-container"><a href="/series/a"><img src="/a.jpg"></a>
                <div class="media-body">A title</div></div></div>"#,
            ))
            .unwrap();
        assert_eq!(list[0].title, "A title");
        let m = p
            .parse_details(
                &list[0],
                &doc(r#"<div class="list fs-chapter-list"><div class="element"><div class="title"><a href="/read/2">Chapitre 2</a></div>
                <div class="name">Deux</div><div class="meta_r">Hier</div></div><div class="element"><div class="title"><a href="/read/1">Chapitre 1</a></div>
                <div class="meta_r">05/03/2024</div></div></div>"#),
            )
            .unwrap();
        assert_eq!(m.content_rating, Some(ContentRating::Safe));
        let c = m.chapters.unwrap();
        assert_eq!(c[1].title.as_deref(), Some("Chapitre 2 : Deux"));
        assert!(c[0].upload_date > 0 && c[1].upload_date > c[0].upload_date);
    }
}
