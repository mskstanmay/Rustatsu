//! Hentalk (a SvelteKit site read through its `__data.json`). Port of `site/en/Hentalk.kt`.
//!
//! The image server setting ("compressed quality") is not ported: pages always use the
//! original quality, which is upstream's default.

use rustatsu_net::NetError;

use crate::sites::prelude::*;

pub static SOURCE: SourceInfo = SourceInfo::new("HENTALK", "Hentalk", "en").content_type(ContentType::Hentai);

const DOMAINS: &[&str] = &["hentalk.pw", "fakku.cc"];

/// SvelteKit's flat array: objects hold indices of their values.
struct Data<'a>(&'a [Value]);

impl<'a> Data<'a> {
    fn new(json: &'a Value) -> Self {
        Self(
            json["nodes"][2]["data"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default(),
        )
    }

    /// The value that `object[key]` points to.
    fn get(&self, object: &Value, key: &str) -> Option<&'a Value> {
        self.0.get(usize::try_from(object.get(key)?.as_u64()?).ok()?)
    }

    fn string(&self, object: &Value, key: &str) -> Option<String> {
        match self.get(object, key)? {
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }

    /// Objects that have all of `keys`.
    fn with_keys(&self, keys: &'static [&'static str]) -> impl Iterator<Item = &'a Value> {
        self.0
            .iter()
            .filter(move |v| keys.iter().all(|key| v.get(key).is_some()))
    }
}

pub struct Hentalk {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl Hentalk {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(24),
            date_format: DateFormat::new("yyyy-MM-dd HH:mm:ss", "en"),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> String {
        let mut url = format!(
            "https://{}/__data.json?x-sveltekit-trailing-slash=1&x-sveltekit-invalidated=001",
            self.domain()
        );
        let author = filter.author.as_deref().filter(|a| !a.is_empty());
        let mut terms: Vec<String> = author
            .map(|a| format!("artist:\"{a}\""))
            .into_iter()
            .chain(filter.tags.iter().map(|t| format!("tag:\"{}\"", t.key)))
            .collect();
        terms.extend(filter.query().map(str::to_owned));
        if !terms.is_empty() {
            url += &format!("&q={}", url_encoded(&terms.join(" ")));
        }
        url += match order {
            SortOrder::Newest => "&sort=created_at&order=desc",
            SortOrder::NewestAsc => "&sort=created_at&order=asc",
            SortOrder::Alphabetical => "&sort=title&order=asc",
            SortOrder::AlphabeticalDesc => "&sort=title&order=desc",
            _ => "&sort=released_at",
        };
        if page > 1 {
            url += &format!("&page={page}");
        }
        url
    }

    fn parse_list(&self, json: &Value) -> Vec<Manga> {
        let data = Data::new(json);
        let domain = self.domain();
        data.with_keys(&["id", "hash", "title", "thumbnail", "tags"])
            .filter_map(|item| {
                let id = data.get(item, "id")?.as_i64()?;
                let mut author = None;
                let mut tags = OrderedSet::new();
                for index in data.get(item, "tags")?.as_array()? {
                    let Some(tag) = index.as_u64().and_then(|i| data.0.get(i as usize)) else {
                        continue;
                    };
                    match data.string(tag, "namespace").as_deref() {
                        Some("artist") => author = data.string(tag, "name"),
                        Some("tag") => {
                            tags.extend(data.string(tag, "name").map(|n| self.base.tag(n.clone(), n)));
                        }
                        _ => {}
                    }
                }
                let cover = format!(
                    "https://{domain}/image/{}/{}?type=cover",
                    data.string(item, "hash")?,
                    data.string(item, "thumbnail")?
                );
                Some(Manga {
                    id: self.base.uid_from_id(id),
                    public_url: format!("https://{domain}/g/{id}"),
                    authors: author.into_iter().collect(),
                    tags,
                    ..self.base.manga(
                        &format!("/g/{id}/__data.json?x-sveltekit-invalidated=001"),
                        data.string(item, "title")?,
                        Some(cover),
                    )
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, json: &Value) -> Manga {
        let data = Data::new(json);
        let id = substring_before(substring_after(&manga.url, "/g/"), "/");
        let created = data
            .with_keys(&["createdAt"])
            .find_map(|item| data.string(item, "createdAt"));
        Manga {
            chapters: Some(vec![MangaChapter {
                id: self.base.uid(&format!("/g/{id}/read/1")),
                upload_date: self.date_format.parse_safe(created.as_deref()),
                ..self.base.chapter(
                    &format!("/g/{id}/read/1/__data.json?x-sveltekit-invalidated=011"),
                    Some("Oneshot".to_owned()),
                    0.0,
                )
            }]),
            ..manga.clone()
        }
    }

    fn parse_pages(&self, json: &Value) -> Vec<MangaPage> {
        let data = Data::new(json);
        let hash = data
            .with_keys(&["hash", "id"])
            .find_map(|item| data.string(item, "hash"))
            .or_else(|| {
                data.with_keys(&["gallery"])
                    .find_map(|item| data.string(data.get(item, "gallery")?, "hash"))
            })
            .unwrap_or_default();
        data.with_keys(&["filename"])
            .filter_map(|item| data.string(item, "filename"))
            .map(|file| {
                self.base
                    .page(format!("https://{}/image/{hash}/{file}", self.domain()))
            })
            .collect()
    }
}

#[async_trait]
impl MangaParser for Hentalk {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Newest,
            SortOrder::NewestAsc,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_multiple_tags_supported: true,
            is_search_with_filters_supported: true,
            is_author_search_supported: true,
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
        let list = match self.base.get_json(&self.list_url(page, order, filter)).await {
            Ok(json) => self.parse_list(&json),
            // The site answers 500 when nothing is found.
            Err(Error::Net(NetError::Http { status, .. })) if status.as_u16() == 500 => Vec::new(),
            Err(e) => return Err(e),
        };
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        let mut path = link.path_segments()?;
        let id = path.next().filter(|s| *s == "g").and(path.next())?;
        Some(format!("/g/{id}/__data.json?x-sveltekit-invalidated=001"))
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        Ok(self.parse_details(manga, &self.base.get_json(&manga.url).await?))
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        Ok(self.parse_pages(&self.base.get_json(&chapter.url).await?))
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::ctx;
    use serde_json::json;

    #[test]
    fn flat_data_is_resolved() {
        let p = Hentalk::new(ctx());
        let json = json!({ "nodes": [null, null, { "data": [
            { "id": 1, "hash": 2, "title": 3, "thumbnail": 4, "tags": 5, "createdAt": 10 },
            77, "abcd1234", "Name", 1, [6], { "namespace": 7, "name": 8 }, "artist", "Ann",
            { "filename": 11 }, "2024-01-05 00:00:00", "01.png"] }] });
        let list = p.parse_list(&json);
        assert_eq!(
            (list[0].id, list[0].authors[0].as_str()),
            (p.base.uid_from_id(77), "Ann")
        );
        assert_eq!(
            list[0].cover_url.as_deref(),
            Some("https://hentalk.pw/image/abcd1234/1?type=cover")
        );
        let c = &p.parse_details(&list[0], &json).chapters.unwrap()[0];
        assert_eq!(
            (c.id, c.upload_date),
            (p.base.uid("/g/77/read/1"), 1_704_412_800_000)
        );
        assert_eq!(
            p.parse_pages(&json)[0].url,
            "https://hentalk.pw/image/abcd1234/01.png"
        );
    }
}
