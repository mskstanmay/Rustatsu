//! MangaMoins. Port of `site/fr/MangaMoins.kt`: five fixed series, whose chapters are found by
//! asking for their thumbnails.

use futures::{StreamExt, TryStreamExt};
use rustatsu_net::NetError;

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("MANGAMOINS", "MangaMoins", "fr");

const DOMAINS: &[&str] = &["mangamoins.com"];

/// Chapter numbers asked for at the same time. Upstream asks one after the other, which takes
/// minutes for One Piece.
const PARALLEL: usize = 6;
/// A gap of this many missing chapters ends the search.
const MAX_MISSES: usize = 4;

struct Series {
    prefix: &'static str,
    title: &'static str,
    cover: &'static str,
    authors: &'static [&'static str],
}

const SERIES: &[Series] = &[
    Series {
        prefix: "OP",
        title: "One Piece",
        cover: "https://mangamoins.com/files/scans/OP1161/thumbnail.png",
        authors: &["Eiichiro Oda"],
    },
    Series {
        prefix: "LCDL",
        title: "Les Carnets de l'Apothicaire",
        cover: "https://mangamoins.com/files/scans/LCDL76.2/thumbnail.png",
        authors: &["Itsuki Nanao", "Nekokurage"],
    },
    Series {
        prefix: "JKM",
        title: "Jujutsu Kaisen Modulo",
        cover: "https://mangamoins.com/files/scans/JKM1/thumbnail.png",
        authors: &["Gege Akutami", "Yuji Iwasaki"],
    },
    Series {
        prefix: "OPC",
        title: "One Piece Colo",
        cover: "https://mangamoins.com/files/scans/OPC1160/thumbnail.png",
        authors: &["Eiichiro Oda"],
    },
    Series {
        prefix: "LDS",
        title: "L'Atelier des Sorciers",
        cover: "https://sceneario.com/wp-content/uploads/2023/05/9782811641344-1.jpg",
        authors: &["Kamome Shirahama"],
    },
];

pub struct MangaMoins {
    base: ParserBase,
}

impl MangaMoins {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
        }
    }

    fn series(&self) -> Vec<Manga> {
        SERIES
            .iter()
            .map(|s| Manga {
                public_url: "https://mangamoins.com/".into(),
                state: Some(MangaState::Ongoing),
                authors: s.authors.iter().map(|a| (*a).to_owned()).collect(),
                ..self.base.manga(s.prefix, s.title, Some(s.cover.into()))
            })
            .collect()
    }

    /// All chapters of one whole number: "12" and, for the one series that has them, "12.2",
    /// "12.3", ... (".1" never exists).
    async fn chapters_of(&self, prefix: &str, number: i32) -> Result<Vec<MangaChapter>> {
        let mut found = Vec::new();
        found.extend(self.check(prefix, &number.to_string(), number as f32).await?);
        if prefix == "LCDL" {
            for part in 2..=9 {
                let text = format!("{number}.{part}");
                let value = number as f32 + part as f32 / 10.0;
                let Some(chapter) = self.check(prefix, &text, value).await? else {
                    break;
                };
                found.push(chapter);
            }
        }
        Ok(found)
    }

    async fn check(&self, prefix: &str, text: &str, number: f32) -> Result<Option<MangaChapter>> {
        let thumbnail = format!("https://mangamoins.com/files/scans/{prefix}{text}/thumbnail.png");
        match self.base.web().head(&thumbnail).await {
            Ok(_) => Ok(Some(self.base.chapter(
                &format!("https://mangamoins.com/?scan={prefix}{text}"),
                None,
                number,
            ))),
            Err(NetError::NotFound { .. } | NetError::Http { .. }) => Ok(None),
            // Upstream reads every failure as "no such chapter", so a lost connection or a
            // block would silently drop chapters.
            Err(e) => Err(e.into()),
        }
    }
}

/// The newest chapter of a series among the links on the front page.
fn latest_number(doc: &Document, prefix: &str) -> Option<f32> {
    let start = format!("?scan={prefix}");
    doc.select("div.sortie a")
        .iter()
        .filter_map(|a| a.attr("href").strip_prefix(&start)?.parse::<f32>().ok())
        .max_by(f32::total_cmp)
}

/// Joins the answers, newest first, until the gap that ends a series.
fn until_gap(groups: Vec<Vec<MangaChapter>>, misses: &mut usize, out: &mut Vec<MangaChapter>) -> bool {
    for group in groups {
        if group.is_empty() {
            *misses += 1;
            if *misses == MAX_MISSES {
                return false;
            }
        } else {
            *misses = 0;
            out.extend(group);
        }
    }
    true
}

#[async_trait]
impl MangaParser for MangaMoins {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Updated]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities::default()
    }

    async fn get_list(
        &self,
        offset: usize,
        _order: SortOrder,
        _filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        Ok(if offset == 0 { self.series() } else { Vec::new() })
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let prefix = manga.url.as_str();
        let latest = latest_number(&self.base.get_doc("/").await?, prefix);
        let Some(latest) = latest else {
            return Ok(manga.clone());
        };
        let mut chapters = manga.chapters.clone().unwrap_or_default();
        let known = chapters.iter().map(|c| c.number).max_by(f32::total_cmp);
        if known.is_none_or(|known| latest > known) {
            // Only what is newer than the chapters we already have.
            let oldest = known.map_or(1, |k| k as i32 + 1);
            let numbers: Vec<i32> = (oldest..=latest as i32).rev().collect();
            let mut misses = 0;
            for part in numbers.chunks(PARALLEL) {
                let groups: Vec<_> = futures::stream::iter(part.to_vec())
                    .map(|n| self.chapters_of(prefix, n))
                    .buffered(PARALLEL)
                    .try_collect()
                    .await?;
                // Upstream only looks for the end of the series in a full search.
                if !until_gap(groups, &mut misses, &mut chapters) && known.is_none() {
                    break;
                }
            }
        }
        chapters.sort_by(|a, b| a.number.total_cmp(&b.number));
        chapters.dedup_by(|a, b| a.number == b.number);
        Ok(Manga {
            chapters: Some(chapters),
            ..manga.clone()
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        Ok(self
            .base
            .get_doc(&chapter.url)
            .await?
            .select("link[rel=preload][as=image]")
            .iter()
            .map(|link| self.base.page(self.base.absolute_url(link.attr("href"))))
            .collect())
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
    fn series_and_latest_chapter() {
        let p = MangaMoins::new(ctx());
        let list = p.series();
        assert_eq!((list.len(), list[0].id), (5, p.base.uid("OP")));
        let front = doc(
            r#"<div class="sortie"><a href="?scan=OP1160"></a><a href="?scan=OP1161"></a><a href="?scan=OPC1200"></a><a href="?scan=LCDL76.2"></a></div>"#,
        );
        assert_eq!(latest_number(&front, "OP"), Some(1161.0));
        assert_eq!(latest_number(&front, "LCDL"), Some(76.2));
        assert_eq!(latest_number(&front, "LDS"), None);
    }

    #[test]
    fn a_long_gap_ends_the_search() {
        let p = MangaMoins::new(ctx());
        let chapter = |n: i32| vec![p.base.chapter(&n.to_string(), None, n as f32)];
        let (mut misses, mut out) = (0, Vec::new());
        assert!(until_gap(
            vec![chapter(9), vec![], vec![], vec![], chapter(5), vec![]],
            &mut misses,
            &mut out
        ));
        assert_eq!((misses, out.len()), (1, 2));
        assert!(!until_gap(
            vec![vec![], vec![], vec![], chapter(1)],
            &mut misses,
            &mut out
        ));
        assert_eq!(out.len(), 2);
    }
}
