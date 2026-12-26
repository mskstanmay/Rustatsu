//! Guya engine (JSON API, one page of titles). Port of `site/guya/GuyaParser.kt`.

use std::sync::Arc;

use serde::Deserialize;

use super::{Engine, SourceDef};
use crate::sites::prelude::*;

/// The upstream subclasses that still answered in December 2026.
pub const HAND_PACK: &str = r#"
[[source]]
name = "DANKE"
title = "DankeFursLesen"
locale = "en"
domains = ["danke.moe"]
origin = "guya/en/Danke.kt"

[[source]]
name = "MAHOUSHOUJOBU"
title = "MahouShoujobu"
domains = ["mahoushoujobu.com"]
origin = "guya/all/MahouShoujobu.kt"

[[source]]
name = "GUYACUBARI"
title = "GuyaCubari"
locale = "en"
domains = ["guya.cubari.moe"]
origin = "guya/en/GuyaCubari.kt"

[[source]]
name = "HACHIRUMI"
title = "Hachirumi"
locale = "en"
content_type = "HENTAI"
domains = ["hachirumi.com"]
origin = "guya/en/Hachirumi.kt"
"#;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GuyaConfig {
    pub origin: Option<String>,
}

pub struct Guya {
    base: ParserBase,
}

impl Engine for Guya {
    type Config = GuyaConfig;

    fn validate(_def: &SourceDef<GuyaConfig>) -> Result<(), String> {
        Ok(())
    }

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        _def: Arc<SourceDef<GuyaConfig>>,
    ) -> Self {
        Self {
            base: ParserBase::new(ctx, source, domains),
        }
    }
}

impl Guya {
    fn parse_list(&self, json: &Value, query: &str) -> Vec<Manga> {
        let domain = self.domain();
        json.as_object()
            .into_iter()
            .flatten()
            .filter(|(name, j)| j.is_object() && name.to_lowercase().contains(&query.to_lowercase()))
            .filter_map(|(name, j)| {
                let slug = j.str_or_null("slug")?;
                Some(Manga {
                    public_url: format!("https://{domain}/read/manga/{slug}"),
                    description: j.str_or_null("description"),
                    authors: j.str_or_null("author").into_iter().collect(),
                    ..self.base.manga(
                        &format!("https://{domain}/api/series/{slug}"),
                        name.as_str(),
                        j.str_or_null("cover").map(|c| to_absolute_url(&c, &domain)),
                    )
                })
            })
            .collect()
    }

    /// Deviation: chapters are sorted by their number. Upstream numbers them in the
    /// iteration order of a hash map, which is random for these keys.
    fn parse_chapters(&self, manga: &Manga, json: &Value) -> Vec<MangaChapter> {
        let slug = last_path_segment(&manga.url);
        let mut chapters: Vec<MangaChapter> = json
            .obj("chapters")
            .into_iter()
            .flatten()
            .map(|(key, chapter)| {
                self.base.chapter(
                    &format!("https://{}/api/series/{slug}/{key}", self.domain()),
                    Some(chapter.str_or_null("title").unwrap_or_default()),
                    key.parse().unwrap_or(0.0),
                )
            })
            .collect();
        chapters.sort_by(|a, b| a.number.total_cmp(&b.number));
        chapters
    }

    fn parse_pages(&self, chapter: &MangaChapter, json: &Value) -> Result<Vec<MangaPage>> {
        let series = substring_before_last(&chapter.url, "/");
        let slug = substring_after_last(series, "/");
        let missing = || Error::parse("Chapter not found in the series", &chapter.url);
        let data = json
            .obj("chapters")
            .and_then(|c| c.get(substring_after_last(&chapter.url, "/")))
            .ok_or_else(missing)?;
        let folder = data.str_or_null("folder").ok_or_else(missing)?;
        // One entry per scanlation group; upstream takes the first.
        let (group, files) = data
            .obj("groups")
            .and_then(|g| g.iter().next())
            .ok_or_else(missing)?;
        Ok(files
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|file| {
                self.base.page(format!(
                    "https://{}/media/manga/{slug}/chapters/{folder}/{group}/{file}",
                    self.domain()
                ))
            })
            .collect())
    }
}

#[async_trait]
impl MangaParser for Guya {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Alphabetical]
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
        _order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        if offset > 0 {
            return Ok(Vec::new());
        }
        let json = self.base.get_json("/api/get_all_series/").await?;
        Ok(self.parse_list(&json, filter.query().unwrap_or("")))
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        let mut path = link.path_segments()?.skip_while(|s| *s != "manga");
        let slug = path.nth(1).filter(|s| !s.is_empty())?;
        Some(format!("https://{}/api/series/{slug}", self.domain()))
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let json = self.base.get_json(&manga.url).await?;
        Ok(Manga {
            chapters: Some(self.parse_chapters(manga, &json)),
            ..manga.clone()
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let json = self
            .base
            .get_json(substring_before_last(&chapter.url, "/"))
            .await?;
        self.parse_pages(chapter, &json)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn list_chapters_and_pages() {
        let p: Guya = super::super::testing::from_pack(HAND_PACK, "DANKE");
        let list = p.parse_list(
            &json!({ "Kaguya": { "slug": "Kaguya", "author": "A", "cover": "/c.png", "description": "D" }, "x": 1 }),
            "kag",
        );
        assert_eq!(list[0].url, "https://danke.moe/api/series/Kaguya");
        assert_eq!(list[0].cover_url.as_deref(), Some("https://danke.moe/c.png"));
        let series = json!({ "chapters": { "10": { "title": "Ten", "folder": "0010", "groups": { "3": ["01.png"] } },
            "2": { "title": "Two", "folder": "0002", "groups": {} } } });
        let c = p.parse_chapters(&list[0], &series);
        assert_eq!((c[0].number, c[1].number), (2.0, 10.0));
        assert_eq!(
            p.parse_pages(&c[1], &series).unwrap()[0].url,
            "https://danke.moe/media/manga/Kaguya/chapters/0010/3/01.png"
        );
    }
}
