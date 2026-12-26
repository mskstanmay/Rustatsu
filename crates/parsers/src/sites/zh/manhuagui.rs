//! Manhuagui (HTML, page lists packed with lz-string). Port of
//! `site/zh/ManhuaguiParser.kt`.

use std::collections::HashMap;

use crate::sites::prelude::*;
use crate::util::lzstring::decompress_from_base64;

pub static SOURCE: SourceInfo = SourceInfo::new("MANHUAGUI", "Manhuagui", "zh");

const DOMAINS: &[&str] = &["www.manhuagui.com"];
const IMG_SERVER: ConfigKey = ConfigKey::PreferredImageServer {
    presets: &[
        (Some("us"), "us"),
        (Some("us2"), "us2"),
        (Some("us3"), "us3"),
        (Some("eu"), "eu"),
        (Some("eu2"), "eu2"),
        (Some("eu3"), "eu3"),
    ],
    default: Some("us"),
};

pub struct Manhuagui {
    base: ParserBase,
    paged: PagedState,
}

impl Manhuagui {
    pub fn new(ctx: ParserContext) -> Self {
        Self {
            base: ParserBase::new(ctx, &SOURCE, DOMAINS)
                .with_user_agent(rustatsu_net::user_agents::CHROME_DESKTOP),
            paged: PagedState::new(42),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let root = format!("https://{}", self.domain());
        // Upstream searches whenever a query is set; an empty one finds nothing.
        if let Some(q) = filter.query() {
            let sort = match order {
                SortOrder::Popularity => "_o1",
                SortOrder::Newest => "_o2",
                SortOrder::Rating => "_o3",
                _ => "",
            };
            return Ok(format!("{root}/s/{q}{sort}_p{page}.html"));
        }
        let locale = filter
            .locale
            .as_ref()
            .and_then(|l| match l.tag() {
                "ja-JP" => Some("japan"),
                "zh-TW" => Some("hongkong"),
                "" => Some("other"),
                "en-US" => Some("europe"),
                "zh-CN" => Some("china"),
                "ko-KR" => Some("korea"),
                _ => None,
            })
            .map(str::to_owned);
        let demographic = one_or_err(&filter.demographics)?
            .and_then(|d| match d {
                Demographic::Shoujo => Some("shaonv"),
                Demographic::Shounen => Some("shaonian"),
                Demographic::Seinen => Some("qingnian"),
                Demographic::Kodomo => Some("ertong"),
                Demographic::None => Some("tongyong"),
                Demographic::Josei => None,
            })
            .map(str::to_owned);
        let year = match filter.year {
            0 => None,
            // Upstream stops at 2025.
            y if y >= 2010 => Some(y.to_string()),
            y if y >= 2000 => Some("200x".into()),
            y if y >= 1990 => Some("199x".into()),
            y if y >= 1980 => Some("198x".into()),
            _ => Some("197x".into()),
        };
        let state = one_or_err(&filter.states)?
            .and_then(|s| match s {
                MangaState::Ongoing => Some("lianzai"),
                MangaState::Finished => Some("wanjie"),
                _ => None,
            })
            .map(str::to_owned);
        let tag = one_or_err(&filter.tags)?.map(|t| t.key.clone());
        let path: Vec<String> = [locale, tag, demographic, year, state]
            .into_iter()
            .flatten()
            .collect();
        let sort = match order {
            SortOrder::Updated => "update",
            SortOrder::Popularity => "view",
            SortOrder::Rating => "rate",
            _ => "index",
        };
        Ok(format!("{root}/list/{}/{sort}_p{page}.html", path.join("_")))
    }

    fn parse_list(&self, doc: &Document, is_search: bool) -> Result<Vec<Manga>> {
        let (items, score) = if is_search {
            (
                "div.book-result > ul > li",
                "div.book-score > p:first-child > strong",
            )
        } else {
            ("div.book-list > ul#contList > li", "span.updateon > em")
        };
        doc.select(items)
            .into_iter()
            .map(|li| {
                let a = li.select_first_or_err("a")?;
                let href = a
                    .attr_or_null("href")
                    .ok_or_else(|| Error::parse("Missing href", doc.url().as_str()))?;
                Ok(Manga {
                    rating: li
                        .select_first(score)
                        .and_then(|e| e.text().parse::<f32>().ok())
                        .map_or(RATING_UNKNOWN, |r| r / 10.0),
                    ..self.base.manga(
                        &href,
                        a.attr("title"),
                        a.select_first("img").and_then(|i| i.src()),
                    )
                })
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, doc: &Document) -> Result<Manga> {
        // Adult titles hide their chapter list in this field.
        let view_state = doc.element_by_id("__VIEWSTATE");
        let chapters = match view_state {
            Some(input) => {
                let html = decompress_from_base64(input.attr("value"))
                    .ok_or_else(|| Error::parse("Cannot decompress __VIEWSTATE", doc.url().as_str()))?;
                self.parse_chapters(&Document::parse(&html, doc.url().clone()), "h4 span")
            }
            None => self.parse_chapters(doc, ".chapter h4 span"),
        }?;
        Ok(Manga {
            alt_titles: texts(&doc.select(".book-title h2")),
            content_rating: Some(if view_state.is_some() {
                ContentRating::Adult
            } else {
                ContentRating::Safe
            }),
            tags: doc
                .select("ul.detail-list > li:nth-child(2) > span:first-child > a")
                .iter()
                .map(|a| self.tag_from(a))
                .collect(),
            state: match doc
                .select_first("li.status > span > span")
                .map(|e| e.attr("class"))
            {
                Some("red") => Some(MangaState::Ongoing),
                Some("dgreen") => Some(MangaState::Finished),
                _ => None,
            },
            authors: texts(&doc.select("a[href^=\"/author\"]")),
            description: doc
                .select_first("div.book-intro > #intro-all > p")
                .map(|e| e.text()),
            chapters: Some(chapters),
            ..manga.clone()
        })
    }

    fn tag_from(&self, a: &Element<'_>) -> MangaTag {
        let path = a.attr("href");
        let key = path.strip_prefix("/list").unwrap_or(path).trim_matches('/');
        self.base.tag(key, a.text())
    }

    /// Each section (single chapters, volumes, extras) becomes a branch.
    fn parse_chapters(&self, doc: &Document, titles: &str) -> Result<Vec<MangaChapter>> {
        let mut out = Vec::new();
        for (index, (title, section)) in doc
            .select(titles)
            .iter()
            .zip(doc.select(".chapter-list"))
            .enumerate()
        {
            let links: Vec<Element<'_>> = section
                .select("ul")
                .iter()
                .flat_map(|ul| ul.select("li a").into_iter().rev())
                .collect();
            out.extend(map_chapters(&links, false, |i, a| {
                let attr = |name: &str| {
                    a.attr_or_null(name)
                        .ok_or_else(|| Error::parse(format!("Missing {name}"), doc.url().as_str()))
                };
                Ok(Some(MangaChapter {
                    volume: index as i32 + 1,
                    branch: Some(title.text()),
                    ..self
                        .base
                        .chapter(&attr("href")?, Some(attr("title")?), i as f32 + 1.0)
                }))
            })?);
        }
        Ok(out)
    }

    fn parse_pages(&self, html: &str, url: &str) -> Result<Vec<MangaPage>> {
        static PACKED: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?m)^.*\}\('(.*)',(\d*),(\d*),'([\w+/=]*)'.*$").expect("regex"));
        let captures = PACKED
            .captures(html)
            .ok_or_else(|| Error::parse("Cannot find chapter metadata", url))?;
        let symbols = decompress_from_base64(&captures[4])
            .ok_or_else(|| Error::parse("Cannot decompress chapter metadata", url))?;
        let json = unpack(&captures[1], &symbols.split('|').collect::<Vec<_>>())
            .ok_or_else(|| Error::parse("JSON payload not found after unpacking.", url))?;
        let server = self.base.config().get(&IMG_SERVER).unwrap_or_else(|| "us".into());
        let path = to_absolute_url(
            &json.str_or_null("path").unwrap_or_default(),
            &format!("{server}.hamreus.com"),
        );
        let signature: Vec<(&String, String)> = json
            .obj("sl")
            .into_iter()
            .flatten()
            .map(|(k, v)| (k, v.as_str().map_or_else(|| v.to_string(), str::to_owned)))
            .collect();
        json.arr("files")
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|file| {
                let mut full = url::Url::parse(&format!("{path}{file}"))
                    .map_err(|e| Error::parse(format!("invalid image URL: {e}"), url))?;
                full.query_pairs_mut()
                    .extend_pairs(signature.iter().map(|(k, v)| (k.as_str(), v.as_str())));
                Ok(MangaPage {
                    preview: Some(full.to_string()),
                    ..self.base.page(full.to_string())
                })
            })
            .collect()
    }
}

/// Undoes the `eval(function(p,a,c,k,e,d){...})` packer (base 62) and returns the
/// object passed to the reader.
fn unpack(source: &str, symbols: &[&str]) -> Option<Value> {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?-u:\b\w+\b)").expect("regex"));
    static JSON: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\((\{.+\})\)").expect("regex"));
    let words: HashMap<String, &str> = symbols
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.is_empty())
        .map(|(i, s)| (base62(i), *s))
        .collect();
    let text = WORD.replace_all(source, |c: &regex::Captures<'_>| {
        words
            .get(&c[0])
            .map_or_else(|| c[0].to_owned(), |s| (*s).to_owned())
    });
    serde_json::from_str(&find_group(&JSON, &text)?).ok()
}

fn base62(n: usize) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let digit = char::from(DIGITS[n % 62]);
    if n >= 62 {
        format!("{}{digit}", base62(n / 62))
    } else {
        digit.to_string()
    }
}

fn texts(elements: &[Element<'_>]) -> OrderedSet<String> {
    elements.iter().filter_map(Element::text_or_null).collect()
}

#[async_trait]
impl MangaParser for Manhuagui {
    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Newest,
            SortOrder::Updated,
            SortOrder::Popularity,
            SortOrder::Rating,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_search_supported: true,
            is_year_supported: true,
            is_original_locale_supported: true,
            ..FilterCapabilities::default()
        }
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![
            self.base.domain_key.clone(),
            self.base.user_agent_key.clone(),
            IMG_SERVER,
        ]
    }

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let is_search = filter.query().is_some();
        let paginator = self.paged.for_query(is_search);
        let page = paginator.page_for(offset);
        let doc = self.base.get_doc(&self.list_url(page, order, filter)?).await?;
        let list = self.parse_list(&doc, is_search)?;
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        self.parse_details(manga, &self.base.get_doc(&manga.public_url).await?)
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let url = self.base.absolute_url(&chapter.url);
        let response = self.base.web().get(&url).await?;
        self.parse_pages(&response.text(), &url)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let doc = self.base.get_doc("/list").await?;
        Ok(FilterOptions {
            available_tags: doc
                .root()
                .select_or_err("div.filter-nav > .filter.genre > ul > li > a")?
                .iter()
                .skip(1)
                .map(|a| self.tag_from(a))
                .collect(),
            available_states: [MangaState::Ongoing, MangaState::Finished].into(),
            available_demographics: [
                Demographic::Shounen,
                Demographic::Shoujo,
                Demographic::Seinen,
                Demographic::Kodomo,
                Demographic::None,
            ]
            .into(),
            available_locales: ["ja-JP", "zh-TW", "", "en-US", "zh-CN", "ko-KR"]
                .map(Locale::new)
                .into(),
            ..FilterOptions::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::testing::{ctx, doc};

    #[test]
    fn unpacks_the_page_list() {
        let json = unpack(
            r#"0.1({"2":["3.4.5"],"6":"/7/"}).8();"#,
            &["SMH", "imgData", "files", "a", "jpg", "webp", "path", "ps1"],
        )
        .unwrap();
        assert_eq!(json["files"][0], "a.jpg.webp");
        assert_eq!(json["path"], "/ps1/");
        assert_eq!((base62(61), base62(62)), ("Z".into(), "10".into()));
    }

    #[test]
    fn list_urls_and_chapters() {
        let p = Manhuagui::new(ctx());
        let mut f = MangaListFilter {
            year: 1995,
            ..MangaListFilter::default()
        };
        f.tags.insert(p.base.tag("rexue", "热血"));
        f.states.insert(MangaState::Ongoing);
        assert_eq!(
            p.list_url(2, SortOrder::Updated, &f).unwrap(),
            "https://www.manhuagui.com/list/rexue_199x_lianzai/update_p2.html"
        );
        let m = p
            .parse_details(
                &p.base.manga_stub("/comic/1/"),
                &doc(r#"<div class="chapter"><h4><span>单话</span></h4><div class="chapter-list"><ul><li><a href="/comic/1/2.html" title="第2话"></a></li>
                <li><a href="/comic/1/1.html" title="第1话"></a></li></ul></div></div>"#),
            )
            .unwrap();
        let c = m.chapters.unwrap();
        assert_eq!(
            (c[0].url.as_str(), c[0].branch.as_deref()),
            ("/comic/1/1.html", Some("单话"))
        );
        assert_eq!(c[1].number, 2.0);
    }
}
