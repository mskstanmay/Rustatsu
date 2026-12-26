//! Shared state and helpers for parsers. Port of `AbstractMangaParser`.

use rustatsu_model::{
    ContentRating, Manga, MangaChapter, MangaPage, MangaTag, OrderedSet, RATING_UNKNOWN, SourceInfo,
    generate_uid, generate_uid_from_id,
};
use rustatsu_net::header::{HeaderMap, HeaderValue, USER_AGENT};
use rustatsu_net::{RequestDefaults, WebClient};

use crate::Result;
use crate::config::{ConfigKey, SourceConfig};
use crate::context::ParserContext;
use crate::util::html::Document;
use crate::util::url::to_absolute_url;

/// Internal setting: User-Agent of the browser window in which the user passed a check.
pub const SESSION_USER_AGENT: &str = "session_user_agent";
/// Internal setting: the login a website keeps in its local storage instead of a cookie
/// (see [`AuthProvider::storage_key`](crate::parser::AuthProvider::storage_key)).
pub const SESSION_STORAGE: &str = "session_storage";

/// Everything a parser needs from its environment.
pub struct ParserBase {
    pub ctx: ParserContext,
    pub source: &'static SourceInfo,
    pub domain_key: ConfigKey,
    pub user_agent_key: ConfigKey,
    /// Extra default headers, for parsers that override `getRequestHeaders`.
    pub extra_headers: HeaderMap,
}

impl ParserBase {
    pub fn new(ctx: ParserContext, source: &'static SourceInfo, domains: &'static [&'static str]) -> Self {
        let user_agent_key = ConfigKey::UserAgent(ctx.default_user_agent.clone());
        Self {
            ctx,
            source,
            domain_key: ConfigKey::Domain(domains),
            user_agent_key,
            extra_headers: HeaderMap::new(),
        }
    }

    /// Port of `override val userAgentKey = ConfigKey.UserAgent(ua)`.
    pub fn with_user_agent(mut self, ua: &str) -> Self {
        self.user_agent_key = ConfigKey::UserAgent(ua.to_owned());
        self
    }

    /// Headers a parser adds in its `getRequestHeaders` override.
    pub fn with_headers(mut self, headers: HeaderMap) -> Self {
        self.extra_headers = headers;
        self
    }

    pub fn config(&self) -> SourceConfig<'_> {
        SourceConfig {
            store: self.ctx.config.as_ref(),
            source: self.source.name,
        }
    }

    pub fn domain(&self) -> String {
        self.config().get(&self.domain_key).unwrap_or_default()
    }

    /// The User-Agent for this source. A session the user opened in the app's browser window
    /// belongs to that browser, so its requests keep the browser's own name, unless the
    /// user typed another one in the source settings.
    fn user_agent(&self) -> Option<String> {
        let stored = |key| {
            self.ctx
                .config
                .get(self.source.name, key)
                .filter(|v| !v.is_empty())
        };
        stored(self.user_agent_key.key())
            .or_else(|| stored(SESSION_USER_AGENT))
            .or_else(|| self.user_agent_key.default_value())
    }

    /// The login taken over from the website's local storage.
    pub fn session_storage(&self) -> Option<String> {
        self.ctx.config.get(self.source.name, SESSION_STORAGE)
    }

    /// Port of `AbstractMangaParser.getRequestHeaders`: just the User-Agent.
    pub fn request_headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(ua) = self.user_agent()
            && let Ok(v) = HeaderValue::from_str(&ua)
        {
            headers.insert(USER_AGENT, v);
        }
        headers.extend(self.extra_headers.clone());
        headers
    }

    /// A web client with this source's headers and `Referer: https://<domain>/`.
    pub fn web(&self) -> WebClient {
        self.ctx.http.web_client(RequestDefaults {
            headers: self.request_headers(),
            fallback_user_agent: Some(self.ctx.default_user_agent.clone()),
            referer_domain: Some(self.domain()),
        })
    }

    /// Port of `generateUid(url)`.
    pub fn uid(&self, url: &str) -> i64 {
        generate_uid(self.source.name, url)
    }

    /// Port of `generateUid(id: Long)`.
    pub fn uid_from_id(&self, id: i64) -> i64 {
        generate_uid_from_id(self.source.name, id)
    }

    pub fn absolute_url(&self, url: &str) -> String {
        to_absolute_url(url, &self.domain())
    }

    /// Port of `sourceContentRating`.
    pub fn source_content_rating(&self) -> Option<ContentRating> {
        self.source.is_nsfw().then_some(ContentRating::Adult)
    }

    /// A minimal [`Manga`] for a source-relative URL, e.g. to open a title by link.
    pub fn manga_stub(&self, url: &str) -> Manga {
        Manga {
            id: self.uid(url),
            title: String::new(),
            alt_titles: OrderedSet::new(),
            url: url.to_owned(),
            public_url: self.absolute_url(url),
            rating: RATING_UNKNOWN,
            content_rating: self.source_content_rating(),
            cover_url: None,
            tags: OrderedSet::new(),
            state: None,
            authors: OrderedSet::new(),
            large_cover_url: None,
            description: None,
            chapters: None,
            source: self.source.name.to_owned(),
        }
    }

    /// GETs a page (absolute or source-relative URL) and parses it. The document must
    /// not live across a later `.await` (it is not `Send`).
    pub async fn get_doc(&self, url: &str) -> Result<Document> {
        let response = self.web().get(&self.absolute_url(url)).await?;
        Ok(Document::from_response(&response))
    }

    pub async fn get_json(&self, url: &str) -> Result<serde_json::Value> {
        Ok(self.web().get(&self.absolute_url(url)).await?.json()?)
    }

    /// A list entry: [`Self::manga_stub`] with a title and cover.
    pub fn manga(&self, url: &str, title: impl Into<String>, cover_url: Option<String>) -> Manga {
        Manga {
            title: title.into(),
            cover_url,
            ..self.manga_stub(url)
        }
    }

    /// A chapter whose id is derived from its URL.
    pub fn chapter(&self, url: &str, title: Option<String>, number: f32) -> MangaChapter {
        MangaChapter {
            id: self.uid(url),
            title,
            number,
            volume: 0,
            url: url.to_owned(),
            scanlator: None,
            upload_date: 0,
            branch: None,
            source: self.source.name.to_owned(),
        }
    }

    /// A page whose id is derived from its URL.
    pub fn page(&self, url: impl Into<String>) -> MangaPage {
        let url = url.into();
        MangaPage {
            id: self.uid(&url),
            url,
            preview: None,
            source: self.source.name.to_owned(),
        }
    }

    pub fn tag(&self, key: impl Into<String>, title: impl Into<String>) -> MangaTag {
        MangaTag {
            title: title.into(),
            key: key.into(),
            source: self.source.name.to_owned(),
        }
    }
}
