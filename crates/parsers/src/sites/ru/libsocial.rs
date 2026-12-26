//! MangaLib and SlashLib. Port of `site/ru/rulib/LibSocialParser.kt` and its subclasses
//! (`HentaiLib` is marked broken upstream).
//!
//! Two things changed on the API since upstream stopped: descriptions are structured
//! documents instead of text, and `/genres` and `/tags` refuse apps, but the same lists are
//! part of `/constants`, where the image servers already came from.
//!
//! The login is a token in the website's local storage. It is only sent to the API: upstream
//! adds it to image requests too, but the website cannot do that, so they do not need it.

use futures::lock::Mutex;
use rustatsu_net::NetError;
use rustatsu_net::header::{AUTHORIZATION, HeaderMap, HeaderValue};

use crate::parser::AuthProvider;
use crate::sites::prelude::*;
use crate::util::chapters::ChaptersBuilder;

pub static MANGALIB: SourceInfo = SourceInfo::new("MANGALIB", "MangaLib", "ru");
pub static YAOILIB: SourceInfo = SourceInfo::new("YAOILIB", "SlashLib", "ru");

const API: &str = "https://api.cdnlibs.org/api";

const STATES: &[(MangaState, i32)] = &[
    (MangaState::Ongoing, 1),
    (MangaState::Finished, 2),
    (MangaState::Upcoming, 3),
    (MangaState::Paused, 4),
    (MangaState::Abandoned, 5),
];

const SPLIT_TRANSLATIONS: ConfigKey = ConfigKey::SplitByTranslations(true);
const PREFERRED_SERVER: ConfigKey = ConfigKey::PreferredImageServer {
    presets: &[
        (None, "Auto"),
        (Some("main"), "Первый"),
        (Some("secondary"), "Второй"),
        (Some("compress"), "Сжатия"),
        (Some("download"), "Загрузки"),
        (Some("crop"), "Обрезки"),
    ],
    default: None,
};

/// `(id, address)` of the image servers of one site.
type Servers = Vec<(String, String)>;

pub struct LibSocial {
    base: ParserBase,
    paged: PagedState,
    date_format: DateFormat,
    site_id: i32,
    servers: Mutex<Option<Servers>>,
}

impl LibSocial {
    pub fn mangalib(ctx: ParserContext) -> Self {
        Self::new(ctx, &MANGALIB, 1, &["mangalib.org", "mangalib.me"])
    }

    pub fn slashlib(ctx: ParserContext) -> Self {
        Self::new(ctx, &YAOILIB, 2, &["v2.slashlib.me"])
    }

    fn new(
        ctx: ParserContext,
        source: &'static SourceInfo,
        site_id: i32,
        domains: &'static [&'static str],
    ) -> Self {
        let mut headers = HeaderMap::new();
        headers.insert("Site-Id", HeaderValue::from(site_id));
        Self {
            base: ParserBase::new(ctx, source, domains)
                .with_user_agent(rustatsu_net::user_agents::CHROME_MOBILE)
                .with_headers(headers),
            paged: PagedState::new(60),
            date_format: DateFormat::new("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", "en"),
            site_id,
            servers: Mutex::new(None),
        }
    }

    /// What the website stored about the login: `token` and `auth` (the user).
    fn auth_data(&self) -> Option<Value> {
        serde_json::from_str(&self.base.session_storage()?).ok()
    }

    fn access_token(&self) -> Option<String> {
        self.storage_token(&self.base.session_storage()?)
    }

    fn login_required(&self) -> Error {
        Error::AuthRequired {
            source_name: self.base.source.title.to_owned(),
        }
    }

    /// GETs from the API, as the logged-in user if there is one.
    async fn api(&self, url: &str) -> Result<Value> {
        let mut headers = HeaderMap::new();
        if let Some(token) = self.access_token()
            && let Ok(mut value) = HeaderValue::from_str(&format!("Bearer {token}"))
        {
            value.set_sensitive(true);
            headers.insert(AUTHORIZATION, value);
        }
        match self.base.web().get_with_headers(url, Some(&headers)).await {
            // The login ran out. Upstream shows the bare error.
            Err(NetError::Http { status, .. }) if status.as_u16() == 401 => Err(self.login_required()),
            response => Ok(response?.json()?),
        }
    }

    fn list_url(&self, page: i32, order: SortOrder, filter: &MangaListFilter) -> Result<String> {
        let mut url = format!(
            "{API}/manga?site_id%5B%5D={}&fields%5B%5D=rate&fields%5B%5D=rate_avg&page={page}",
            self.site_id
        );
        for state in &filter.states {
            let (_, id) = STATES
                .iter()
                .find(|(s, _)| s == state)
                .ok_or_else(|| Error::Unsupported(format!("status {state:?}")))?;
            url += &format!("&status%5B%5D={id}");
        }
        for (tags, suffix) in [(&filter.tags, ""), (&filter.tags_exclude, "_exclude")] {
            for tag in tags {
                let (kind, id) = match (tag.key.strip_prefix('g'), tag.key.strip_prefix('t')) {
                    (Some(id), _) => ("genres", id),
                    (_, Some(id)) => ("tags", id),
                    _ => return Err(Error::Unsupported(format!("tag {}", tag.key))),
                };
                url += &format!("&{kind}{suffix}%5B%5D={id}");
            }
        }
        if let Some(query) = filter.query() {
            url += &format!("&q={}", url_encoded(query));
        }
        let (sort_by, direction) = match order {
            SortOrder::Popularity => ("views", "desc"),
            SortOrder::Rating => ("rate_avg", "desc"),
            SortOrder::Newest => ("created_at", "desc"),
            SortOrder::Alphabetical => ("rus_name", "asc"),
            SortOrder::AlphabeticalDesc => ("rus_name", "desc"),
            _ => ("last_chapter_at", "desc"),
        };
        url += &format!("&sort_by={sort_by}&sort_type={direction}");
        Ok(url)
    }

    fn parse_manga(&self, jo: &Value) -> Option<Manga> {
        let url = jo.str_or_null("slug_url")?;
        let name = jo.str_or_null("name");
        Some(Manga {
            id: self.base.uid_from_id(jo.long_or("id", 0)),
            public_url: format!("https://{}/ru/manga/{url}", self.domain()),
            rating: match jo["rating"].float_or("average", -1.0) {
                r if r < 0.0 => RATING_UNKNOWN,
                r => r / 10.0,
            },
            state: STATES
                .iter()
                .find(|(_, id)| *id == jo["status"].int_or("id", -1))
                .map(|(s, _)| *s),
            large_cover_url: jo["cover"].str_or_null("default"),
            alt_titles: name.iter().cloned().collect(),
            ..self.base.manga(
                &url,
                jo.str_or_null("rus_name").or(name)?,
                jo["cover"].str_or_null("thumbnail"),
            )
        })
    }

    /// Genres (`g`) and tags (`t`) without repeated names.
    fn parse_tags(&self, json: &Value, keep: impl Fn(&Value) -> bool) -> OrderedSet<MangaTag> {
        let mut names = std::collections::HashSet::new();
        [("genres", 'g'), ("tags", 't')]
            .iter()
            .flat_map(|(field, prefix)| json.arr(field).into_iter().flatten().map(move |jo| (prefix, jo)))
            .filter(|(_, jo)| keep(jo))
            .filter_map(|(prefix, jo)| {
                let name = jo.str_or_null("name")?;
                names
                    .insert(name.clone())
                    .then(|| self.base.tag(format!("{prefix}{}", jo.int_or("id", 0)), name))
            })
            .collect()
    }

    fn parse_details(&self, manga: &Manga, json: &Value, chapters: Vec<MangaChapter>) -> Manga {
        let is_restricted = json.int_or("close_view", 0) > 0;
        // A title that was opened by address has no data from the list yet.
        let known = self.parse_manga(json);
        let base = match known {
            Some(fresh) if manga.title.is_empty() => Manga {
                id: manga.id,
                ..fresh
            },
            _ => manga.clone(),
        };
        Manga {
            title: json.str_or_null("rus_name").unwrap_or_else(|| base.title.clone()),
            alt_titles: json.str_or_null("name").into_iter().collect(),
            tags: self.parse_tags(json, |_| true),
            state: if chapters.is_empty() && is_restricted {
                Some(MangaState::Restricted)
            } else {
                base.state
            },
            authors: json
                .arr("authors")
                .into_iter()
                .flatten()
                .filter_map(|jo| jo.str_or_null("name"))
                .collect(),
            content_rating: if json["ageRestriction"].int_or("id", -1) >= 4 {
                Some(ContentRating::Suggestive)
            } else {
                base.content_rating
            },
            description: description(&json["summary"]),
            chapters: Some(chapters),
            ..base
        }
    }

    fn parse_chapters(&self, manga_url: &str, json: &Value) -> Vec<MangaChapter> {
        let split = self.base.config().get_bool(&SPLIT_TRANSLATIONS);
        let mut builder = ChaptersBuilder::default();
        for jo in json.arr("data").into_iter().flatten() {
            let volume = jo.int_or("volume", 0);
            let number = jo.float_or("number", 0.0);
            for branch in jo.arr("branches").into_iter().flatten() {
                if !branch["restricted_view"].bool_or("is_open", true) {
                    continue;
                }
                let mut url = format!("{manga_url}/chapter?number={number}&volume={volume}");
                let branch_id = branch.long_or("branch_id", 0);
                if branch_id != 0 {
                    url += &format!("&branch_id={branch_id}");
                }
                let team = branch
                    .arr("teams")
                    .and_then(|teams| teams.first()?.str_or_null("name"));
                builder.add(Some(MangaChapter {
                    id: self.base.uid_from_id(branch.long_or("id", 0)),
                    volume,
                    upload_date: self
                        .date_format
                        .parse_safe(branch.str_or_null("created_at").as_deref()),
                    branch: team.clone().filter(|_| split),
                    scanlator: team,
                    ..self.base.chapter(&url, jo.str_or_null("name"), number)
                }));
            }
        }
        builder.into_vec()
    }

    fn is_for_site(&self, jo: &Value) -> bool {
        jo.arr("site_ids")
            .is_some_and(|ids| ids.iter().any(|id| id.as_i64() == Some(self.site_id.into())))
    }

    fn parse_servers(&self, json: &Value) -> Servers {
        json["data"]
            .arr("imageServers")
            .into_iter()
            .flatten()
            .filter(|jo| self.is_for_site(jo))
            // SlashLib's "crop" server has no address.
            .filter_map(|jo| Some((jo.str_or_null("id")?, jo.str_or_null("url")?)))
            .collect()
    }

    async fn servers(&self) -> Result<Servers> {
        let mut cache = self.servers.lock().await;
        if let Some(servers) = &*cache {
            return Ok(servers.clone());
        }
        let url = format!("{API}/constants?fields%5B%5D=imageServers");
        let servers = self.parse_servers(&self.api(&url).await?);
        Ok(cache.insert(servers).clone())
    }

    fn parse_pages(&self, json: &Value, servers: &Servers) -> Result<Vec<MangaPage>> {
        let server = |id: &str| servers.iter().find(|(s, _)| s == id).map(|(_, url)| url);
        let preferred = self.base.config().get(&PREFERRED_SERVER);
        let primary = preferred
            .and_then(|id| server(&id))
            .or_else(|| server("main"))
            .or_else(|| server("download"))
            .or_else(|| server("secondary"))
            .ok_or_else(|| Error::parse("No available images servers", API))?;
        let preview = server("compress");
        Ok(json["data"]
            .arr("pages")
            .into_iter()
            .flatten()
            .filter_map(|jo| {
                let url = jo.str_or_null("url")?;
                Some(MangaPage {
                    id: self.base.uid_from_id(jo.long_or("id", 0)),
                    preview: preview.map(|host| concat_url(host, &url)),
                    ..self.base.page(concat_url(primary, &url))
                })
            })
            .collect())
    }
}

/// Port of `concatUrl`.
fn concat_url(host: &str, path: &str) -> String {
    match (host.ends_with('/'), path.starts_with('/')) {
        (true, true) => format!("{host}{}", &path[1..]),
        (false, false) => format!("{host}/{path}"),
        _ => format!("{host}{path}"),
    }
}

/// The description as HTML: plain text as upstream expects it, or the document tree
/// (`paragraph`, `text` with `marks`, `hardBreak`, lists) the API sends now.
fn description(summary: &Value) -> Option<String> {
    let html = match summary {
        Value::String(text) => text.replace('\n', "<br>"),
        node => {
            let mut html = String::new();
            write_node(node, &mut html);
            html
        }
    };
    non_empty(Some(html))
}

fn write_node(node: &Value, out: &mut String) {
    let tag = match node["type"].as_str().unwrap_or_default() {
        "text" => {
            let marks: Vec<&str> = node
                .arr("marks")
                .into_iter()
                .flatten()
                .filter_map(|mark| match mark["type"].as_str()? {
                    "bold" => Some("b"),
                    "italic" => Some("i"),
                    _ => None,
                })
                .collect();
            let text = node.str_or_null("text").unwrap_or_default();
            out.extend(marks.iter().map(|m| format!("<{m}>")));
            *out += &text
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('\n', "<br>");
            out.extend(marks.iter().rev().map(|m| format!("</{m}>")));
            return;
        }
        "hardBreak" => {
            *out += "<br>";
            return;
        }
        "paragraph" | "heading" => Some("p"),
        "bulletList" => Some("ul"),
        "orderedList" => Some("ol"),
        "listItem" => Some("li"),
        _ => None,
    };
    if let Some(tag) = tag {
        *out += &format!("<{tag}>");
    }
    for child in node.arr("content").into_iter().flatten() {
        write_node(child, out);
    }
    if let Some(tag) = tag {
        *out += &format!("</{tag}>");
    }
}

#[async_trait]
impl AuthProvider for LibSocial {
    fn auth_url(&self) -> String {
        format!("https://{}/ru/front/auth", self.domain())
    }

    fn is_authorized(&self) -> bool {
        self.access_token().is_some()
    }

    fn storage_key(&self) -> Option<&'static str> {
        Some("auth")
    }

    fn storage_token(&self, entry: &str) -> Option<String> {
        let data: Value = serde_json::from_str(entry).ok()?;
        non_empty(data["token"].str_or_null("access_token"))
    }

    async fn username(&self) -> Result<String> {
        self.auth_data()
            .and_then(|data| data["auth"].str_or_null("username"))
            .ok_or_else(|| self.login_required())
    }
}

#[async_trait]
impl MangaParser for LibSocial {
    fn auth(&self) -> Option<&dyn AuthProvider> {
        Some(self)
    }

    fn base(&self) -> &ParserBase {
        &self.base
    }

    fn available_sort_orders(&self) -> &'static [SortOrder] {
        &[
            SortOrder::Updated,
            SortOrder::Popularity,
            SortOrder::Rating,
            SortOrder::Newest,
            SortOrder::Alphabetical,
            SortOrder::AlphabeticalDesc,
        ]
    }

    fn filter_capabilities(&self) -> FilterCapabilities {
        FilterCapabilities {
            is_multiple_tags_supported: true,
            is_tags_exclusion_supported: true,
            is_search_supported: true,
            is_search_with_filters_supported: true,
            ..FilterCapabilities::default()
        }
    }

    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![self.base.domain_key.clone(), SPLIT_TRANSLATIONS, PREFERRED_SERVER]
    }

    async fn get_list(
        &self,
        offset: usize,
        order: SortOrder,
        filter: &MangaListFilter,
    ) -> Result<Vec<Manga>> {
        let paginator = self.paged.for_query(filter.query().is_some());
        let page = paginator.page_for(offset);
        let json = self.api(&self.list_url(page, order, filter)?).await?;
        let list: Vec<Manga> = json
            .arr("data")
            .into_iter()
            .flatten()
            .filter_map(|jo| self.parse_manga(jo))
            .collect();
        paginator.on_list_received(offset, page, list.len());
        Ok(list)
    }

    async fn get_related(&self, seed: &Manga) -> Result<Vec<Manga>> {
        let json = self.api(&format!("{API}/manga/{}/similar", seed.url)).await?;
        Ok(json
            .arr("data")
            .into_iter()
            .flatten()
            .filter_map(|jo| self.parse_manga(&jo["media"]))
            .collect())
    }

    fn link_url(&self, link: &url::Url) -> Option<String> {
        link.path_segments()?.rfind(|s| !s.is_empty()).map(str::to_owned)
    }

    async fn get_details(&self, manga: &Manga) -> Result<Manga> {
        let fields = ["summary", "genres", "tags", "authors", "close_view"]
            .map(|f| format!("fields%5B%5D={f}"))
            .join("&");
        let details = format!("{API}/manga/{}?{fields}", manga.url);
        let chapters = format!("{API}/manga/{}/chapters", manga.url);
        let (details, chapters) = futures::try_join!(self.api(&details), self.api(&chapters))?;
        let chapters = self.parse_chapters(&manga.url, &chapters);
        Ok(self.parse_details(manga, &details["data"], chapters))
    }

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>> {
        let url = concat_url(&format!("{API}/manga/"), &chapter.url);
        let json = match self.api(&url).await {
            // Chapters for members do not exist for guests. Upstream shows the bare error.
            Err(Error::Net(NetError::NotFound { .. })) if self.access_token().is_none() => {
                return Err(self.login_required());
            }
            result => result?,
        };
        self.parse_pages(&json, &self.servers().await?)
    }

    async fn get_filter_options(&self) -> Result<FilterOptions> {
        let url = format!("{API}/constants?fields%5B%5D=genres&fields%5B%5D=tags");
        let json = self.api(&url).await?;
        Ok(FilterOptions {
            available_tags: self.parse_tags(&json["data"], |jo| self.is_for_site(jo)),
            available_states: STATES.iter().map(|(s, _)| *s).collect(),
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
    fn details_from_the_list_and_api() {
        let p = LibSocial::mangalib(ctx());
        let manga = p
            .parse_manga(&json!({ "id": 206, "name": "One Piece", "rus_name": "Ван Пис", "slug_url": "206--one-piece",
                "cover": { "thumbnail": "t", "default": "d" }, "rating": { "average": "9.71" }, "status": { "id": 1 } }))
            .unwrap();
        assert_eq!(
            (manga.title.as_str(), manga.state),
            ("Ван Пис", Some(MangaState::Ongoing))
        );
        assert!((manga.rating - 0.971).abs() < 1e-6);
        let chapters = p.parse_chapters(
            &manga.url,
            &json!({ "data": [{ "volume": "2", "number": "10.5", "name": "N", "branches": [
                { "id": 1, "branch_id": 7, "created_at": "2024-01-02T03:04:05.000000Z", "teams": [{ "name": "T" }] },
                { "id": 2, "branch_id": null, "teams": [], "restricted_view": { "is_open": false } }] }] }),
        );
        assert_eq!(chapters.len(), 1);
        assert_eq!(
            chapters[0].url,
            "206--one-piece/chapter?number=10.5&volume=2&branch_id=7"
        );
        assert_eq!(
            (chapters[0].branch.as_deref(), chapters[0].upload_date),
            (Some("T"), 1_704_164_645_000)
        );
        let summary = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
            { "type": "text", "text": "a\n<b>" }, { "type": "hardBreak" },
            { "type": "text", "marks": [{ "type": "bold" }], "text": "c" }] }] });
        let m = p.parse_details(
            &manga,
            &json!({ "rus_name": "Ван Пис", "name": "One Piece", "summary": summary, "ageRestriction": { "id": 4 },
                "genres": [{ "id": 34, "name": "Боевик" }], "tags": [{ "id": 5, "name": "Боевик" }, { "id": 6, "name": "Пираты" }],
                "authors": [{ "name": "Eiichiro Oda" }] }),
            chapters,
        );
        assert_eq!(
            m.description.as_deref(),
            Some("<p>a<br>&lt;b&gt;<br><b>c</b></p>")
        );
        assert_eq!(
            m.tags.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(),
            ["g34", "t6"]
        );
        assert_eq!(m.content_rating, Some(ContentRating::Suggestive));
        assert_eq!(description(&json!("a\nb")).as_deref(), Some("a<br>b"));
    }

    #[tokio::test]
    async fn the_login_comes_from_the_websites_storage() {
        let p = LibSocial::mangalib(ctx());
        let store = |value: &str| {
            p.base
                .ctx
                .config
                .set("MANGALIB", crate::base::SESSION_STORAGE, Some(value.into()));
        };
        assert!(!p.is_authorized());
        assert!(matches!(p.username().await, Err(Error::AuthRequired { .. })));
        // A guest's entry, and damaged ones.
        for guest in [
            r#"{"prevUrl":"/","timestamp":1}"#,
            r#"{"token":null,"auth":null}"#,
            "null",
            "x",
            r#"{"token":{"access_token":""}}"#,
        ] {
            store(guest);
            assert!(!p.is_authorized(), "{guest}");
        }
        store(
            r#"{"token":{"token_type":"Bearer","access_token":"abc"},"auth":{"id":1,"username":"Reader"}}"#,
        );
        assert_eq!(p.access_token().as_deref(), Some("abc"));
        assert_eq!(p.username().await.unwrap(), "Reader");
    }

    #[test]
    fn pages_use_the_sites_own_server() {
        let p = LibSocial::slashlib(ctx());
        let servers = p.parse_servers(&json!({ "data": { "imageServers": [
            { "id": "main", "url": "https://a.test", "site_ids": [1, 3] },
            { "id": "main", "url": "https://b.test", "site_ids": [2] },
            { "id": "crop", "url": "", "site_ids": [2] }] } }));
        let pages = p
            .parse_pages(
                &json!({ "data": { "pages": [{ "id": 1, "url": "//manga/x/1.jpg" }] } }),
                &servers,
            )
            .unwrap();
        assert_eq!(pages[0].url, "https://b.test//manga/x/1.jpg");
        let filter = MangaListFilter {
            tags: [p.base.tag("g34", "")].into_iter().collect(),
            tags_exclude: [p.base.tag("t6", "")].into_iter().collect(),
            ..MangaListFilter::default()
        };
        let url = p.list_url(1, SortOrder::Rating, &filter).unwrap();
        assert!(
            url.ends_with("&page=1&genres%5B%5D=34&tags_exclude%5B%5D=6&sort_by=rate_avg&sort_type=desc")
        );
    }
}
