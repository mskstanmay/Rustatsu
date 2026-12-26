//! InManga (HTML + JSON). Port of `site/es/InMangaParser.kt`.

use crate::sites::prelude::*;
use crate::util::java_hash_code;

pub static SOURCE: SourceInfo = SourceInfo::new("INMANGA", "InManga", "es");

const DOMAINS: &[&str] = &["inmanga.com"];
const IMAGE_CDN: &str = "https://pack-yak.intomanga.com/";
const PAGE_SIZE: usize = 10;

pub struct InManga {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
}

impl InManga {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS),
            paged: PagedState::new(PAGE_SIZE),
            date_format: DateFormat::new("yyyy-MM-dd", SOURCE.locale),
        }
    }

    fn parse_list(&self, doc: &Document) -> Vec<Manga> {
        doc.select("body > a")
            .into_iter()
            .map(|a| {
                let url = a.attr("href");
                Manga {
                    id: i64::from(java_hash_code(url)),
                    ..self.base.manga(
                        url,
                        elements_text(&a.select("h4.m0")),
                        a.select("img[data-src]")
                            .first()
                            .and_then(|i| i.attr_as_absolute_url_or_null("data-src")),
                    )
                }
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Manga {
        let text = |css: &str| elements_text(&doc.select(css));
        let status = text("div.col-md-3 div.panel.widget a.list-group-item:contains(estado) span");
        Manga {
            cover_url: doc
                .select_first("div.col-md-3 div.panel.widget img[src]")
                .and_then(|i| i.attr_as_absolute_url_or_null("src")),
            title: text("div.col-md-9 h1"),
            description: Some(text("div.col-md-9 div.panel-body")),
            state: if status.contains("En emisión") {
                Some(MangaState::Ongoing)
            } else if status.contains("Finalizado") {
                Some(MangaState::Finished)
            } else {
                None
            },
            ..manga.clone()
        }
    }

    /// The response holds a JSON document as a string in `data`.
    fn parse_chapters(&self, response: &Value) -> Vec<MangaChapter> {
        let Some(data) = response
            .str_or_null("data")
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .filter(|d| d.bool_or("success", false))
        else {
            return Vec::new();
        };
        let mut chapters: Vec<_> = data
            .arr("result")
            .into_iter()
            .flatten()
            .map(|jo| {
                let id = jo.str_or_null("Identification").unwrap_or_default();
                MangaChapter {
                    id: i64::from(java_hash_code(&id)),
                    upload_date: self
                        .date_format
                        .parse_safe(jo.str_or_null("RegistrationDate").as_deref()),
                    ..self.base.chapter(
                        &format!("/chapter/chapterIndexControls?identification={id}"),
                        Some(format!(
                            "Chapter {}",
                            jo.str_or_null("FriendlyChapterNumber").unwrap_or_default()
                        )),
                        jo.float_or("Number", 0.0),
                    )
                }
            })
            .collect();
        chapters.sort_by(|a, b| a.number.total_cmp(&b.number));
        chapters
    }

    fn parse_pages(&self, doc: &Document) -> Vec<MangaPage> {
        let value = |id: &str| {
            doc.select_first(&format!("[id=\"{id}\"]"))
                .map_or("", |e| e.attr("value"))
        };
        let chapter = value("FriendlyChapterNumberUrl");
        let title = value("FriendlyMangaName");
        doc.select("img.ImageContainer")
            .into_iter()
            .enumerate()
            .map(|(i, img)| MangaPage {
                id: i as i64,
                ..self.base.page(format!(
                    "{IMAGE_CDN}/images/manga/{title}/chapter/{chapter}/page/{}/{}",
                    i + 1,
                    img.attr("id")
                ))
            })
            .collect()
    }
}

#[async_trait]
impl MangaParser for InManga {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Alphabetical,
            SortOrder::Relevance,
            SortOrder::Popularity,
            SortOrder::Newest,
            SortOrder::Updated,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            ..FilterCapabilities::default()
        }
    }

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let skip = ((page - 1) * PAGE_SIZE as i32).to_string();
        let sort = match order {
            SortOrder::Alphabetical => "5",
            SortOrder::Relevance => "2",
            SortOrder::Popularity => "1",
            SortOrder::Newest => "4",
            _ => "3",
        };
        let mut form: Vec<(String, &str)> = vec![
            (
                "filter[queryString]".into(),
                filter.query.as_deref().unwrap_or(""),
            ),
            ("filter[skip]".into(), &skip),
            ("filter[take]".into(), "10"),
            ("filter[sortby]".into(), sort),
            ("filter[broadcastStatus]".into(), "0"),
            ("filter[onlyFavorites]".into(), "false"),
            ("d".into(), ""),
        ];
        if filter.tags.is_empty() {
            form.push(("filter[generes][]".into(), "-1"));
        }
        for (i, tag) in filter.tags.iter().enumerate() {
            form.push((format!("filter[generes][{i}]"), &tag.key));
        }
        let form: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let response = self
            .base
            .web()
            .post_form_encoded(
                &format!("https://{}/manga/getMangasConsultResult", self.domain()),
                &form,
                Some(&rustatsu_net::headers([("X-Requested-With", "XMLHttpRequest")])),
            )
            .await?;
        let list = self.parse_list(&Document::from_response(&response));
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let details = {
            let doc = self.base.get_doc(&manga.public_url).await?;
            self.parse_details(manga, &doc)
        };
        let id = substring_after_last(&manga.url, "/");
        let json = self
            .base
            .get_json(&format!("/chapter/getall?mangaIdentification={id}"))
            .await?;
        Ok(Manga {
            chapters: Some(self.parse_chapters(&json)),
            ..details
        })
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        Ok(self.parse_pages(&self.base.get_doc(&chapter.url).await?))
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        Ok(FilterOptions {
            available_content_types: [ContentType::Manga].into(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn chapters_and_pages() {
        let p = InManga::new(ctx());
        let inner = r#"{"success":true,"result":[{"Identification":"b","FriendlyChapterNumber":"2","Number":2.0,"RegistrationDate":"2024-01-02T00:00:00"},
            {"Identification":"a","FriendlyChapterNumber":"1","Number":1.0}]}"#;
        let c = p.parse_chapters(&serde_json::json!({ "data": inner }));
        assert_eq!(c[0].id, 97); // "a".hashCode()
        assert_eq!(c[1].title.as_deref(), Some("Chapter 2"));
        assert!(c[1].upload_date > 0);
        let pages = p.parse_pages(&doc(
            r#"<input id="FriendlyChapterNumberUrl" value="1"><input id="FriendlyMangaName" value="One-Piece">
            <img class="ImageContainer" id="img-id">"#,
        ));
        assert_eq!(
            pages[0].url,
            "https://pack-yak.intomanga.com//images/manga/One-Piece/chapter/1/page/1/img-id"
        );
    }
}
