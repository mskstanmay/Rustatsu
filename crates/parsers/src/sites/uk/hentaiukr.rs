//! HentaiUkr (one JSON file with every title). Port of `site/uk/HentaiUkrParser.kt`.

use std::sync::Arc;

use futures::lock::Mutex;

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo =
    SourceInfo::new("HENTAIUKR", "HentaiUkr", "uk").content_type(ContentType::Hentai);

const DOMAINS: &[&str] = &["hentaiukr.com"];
const PAGE_SIZE: usize = 60;

pub struct HentaiUkr {
    base: ParserBase,
    date_format: DateFormat,
    all: Mutex<Option<Arc<Vec<Value>>>>,
}

impl HentaiUkr {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            date_format: DateFormat::new("yyyy-MM-dd", "en"),
            all: Mutex::new(None),
        }
    }

    async fn all_manga(&self) -> Result<Arc<Vec<Value>>> {
        let mut cache = self.all.lock().await;
        if let Some(all) = &*cache {
            return Ok(all.clone());
        }
        let mut result = Err(Error::parse("Title list not found", self.domain()));
        for name in ["objects", "objects2", "objects69"] {
            result = self.base.get_json(&format!("/search/{name}.json")).await;
            if result.is_ok() {
                break;
            }
        }
        let Value::Array(items) = result?["manga"].take() else {
            return Err(Error::parse("Title list not found", self.domain()));
        };
        let all = Arc::new(items);
        *cache = Some(all.clone());
        Ok(all)
    }

    fn tags(&self, jo: &Value) -> Vec<MangaTag> {
        jo.arr("tags")
            .into_iter()
            .flatten()
            .filter_map(|t| Some(self.base.tag(t.str_or_null("id")?, t.str_or_null("name")?)))
            .collect()
    }

    fn parse_list(&self, all: &[Value], offset: usize, filter: &MangaListFilter) -> Vec<Manga> {
        let query = filter.query().map(str::to_lowercase);
        all.iter()
            .filter(|jo| {
                query.as_ref().is_none_or(|q| {
                    ["name", "eng_name", "orig_name", "author", "team"]
                        .iter()
                        .filter_map(|key| jo.str_or_null(key))
                        .any(|v| v.to_lowercase().contains(q))
                })
            })
            .filter(|jo| {
                filter.tags.is_empty()
                    || self
                        .tags(jo)
                        .iter()
                        .any(|t| filter.tags.iter().any(|f| f.key == t.key))
            })
            .skip(offset)
            .take(PAGE_SIZE)
            .filter_map(|jo| {
                Some(Manga {
                    id: self.base.uid_from_id(jo.long_or("id", 0)),
                    alt_titles: jo.str_or_null("eng_name").into_iter().collect(),
                    authors: jo.str_or_null("author").into_iter().collect(),
                    tags: self.tags(jo).into_iter().collect(),
                    ..self.base.manga(
                        &jo.str_or_null("url")?,
                        jo.str_or_null("name")?,
                        jo.str_or_null("thumb").map(|t| self.base.absolute_url(&t)),
                    )
                })
            })
            .collect()
    }
}

#[async_trait]
impl MangaParser for HentaiUkr {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[SortOrder::Newest]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
            is_search_supported: true,
            is_search_with_filters_supported: true,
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
        Ok(self.parse_list(&self.all_manga().await?, offset, filter))
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let all = self.all_manga().await?;
        let added = all
            .iter()
            .find(|jo| jo.str_or_null("url").as_ref() == Some(&manga.url))
            .and_then(|jo| jo.str_or_null("add_date"));
        let doc = self.base.get_doc(&manga.url).await?;
        Ok(Manga {
            description: Some(doc.select_first_or_err("#about")?.text()),
            chapters: Some(vec![MangaChapter {
                id: self.base.uid_from_id(manga.id),
                upload_date: self.date_format.parse_safe(added.as_deref()),
                ..self.base.chapter(&manga.url, Some(manga.title.clone()), 1.0)
            }]),
            ..manga.clone()
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let doc = self
            .base
            .get_doc(&format!("{}vertical_reader.html", chapter.url))
            .await?;
        // Upstream glues the domain and `src` together, but the sources are relative to
        // the page now ("pages/01.webp").
        doc.select("img.image")
            .iter()
            .enumerate()
            .map(|(i, img)| {
                Ok(MangaPage {
                    id: self.base.uid(&i.to_string()),
                    ..self.base.page(img.attr_as_absolute_url("src")?)
                })
            })
            .collect()
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let all = self.all_manga().await?;
        Ok(FilterOptions {
            available_tags: all.iter().flat_map(|jo| self.tags(jo)).collect(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::ctx;
    use serde_json::json;

    #[test]
    fn list_is_filtered_locally() {
        let p = HentaiUkr::new(ctx());
        let all = [
            json!({ "id": "5", "name": "Перша", "eng_name": "First", "url": "/manga/a/", "thumb": "/a.jpg", "tags": [{ "id": 3, "name": "x" }] }),
            json!({ "id": 6, "name": "Друга", "url": "/manga/b/", "thumb": "/b.jpg", "tags": [] }),
        ];
        assert_eq!(p.parse_list(&all, 0, &MangaListFilter::default()).len(), 2);
        let found = p.parse_list(&all, 0, &MangaListFilter::search("FIRST"));
        assert_eq!((found.len(), found[0].id), (1, p.base.uid_from_id(5)));
        let filter = MangaListFilter {
            tags: [p.base.tag("3", "x")].into(),
            ..MangaListFilter::default()
        };
        assert_eq!(p.parse_list(&all, 0, &filter)[0].url, "/manga/a/");
    }
}
