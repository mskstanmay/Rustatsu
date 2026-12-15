//! Shared state and helpers for parsers. Port of `AbstractMangaParser`.

use rustatsu_model::{ContentRating, Manga, OrderedSet, RATING_UNKNOWN, SourceInfo, generate_uid};
use rustatsu_net::header::{HeaderMap, HeaderValue, USER_AGENT};
use rustatsu_net::{RequestDefaults, WebClient};

use crate::config::{ConfigKey, SourceConfig};
use crate::context::ParserContext;
use crate::util::url::to_absolute_url;

/// Everything a parser needs from its environment.
pub struct ParserBase {
    pub ctx: ParserContext,
    pub source: &'static SourceInfo,
    pub domain_key: ConfigKey,
    pub user_agent_key: ConfigKey,
}

impl ParserBase {
    pub fn new(ctx: ParserContext, source: &'static SourceInfo, domains: &'static [&'static str]) -> Self {
        let user_agent_key = ConfigKey::UserAgent(ctx.default_user_agent.clone());
        Self {
            ctx,
            source,
            domain_key: ConfigKey::Domain(domains),
            user_agent_key,
        }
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

    /// Port of `AbstractMangaParser.getRequestHeaders`: just the User-Agent.
    pub fn request_headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(ua) = self.config().get(&self.user_agent_key)
            && let Ok(v) = HeaderValue::from_str(&ua)
        {
            headers.insert(USER_AGENT, v);
        }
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
}
