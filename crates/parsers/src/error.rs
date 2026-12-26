use rustatsu_net::NetError;

/// Errors a parser can produce. Mirrors kotatsu-parsers' exception types.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Net(#[from] NetError),

    /// Port of `ParseException`: the page did not have the expected shape.
    #[error("{message} at {url}")]
    Parse { message: String, url: String },

    /// Port of `AuthRequiredException`.
    #[error("authorization required for {source_name}")]
    AuthRequired { source_name: String },

    /// Port of `ContentUnavailableException` (e.g. licensed/removed titles).
    #[error("content unavailable: {0}")]
    ContentUnavailable(String),

    /// The source needs a capability this host does not provide (JS engine, browser).
    #[error("unsupported: {0}")]
    Unsupported(String),

    #[error("unknown source: {0}")]
    UnknownSource(String),

    #[error("the image could not be read: {0}")]
    Image(String),

    #[error("a script of the website failed: {0}")]
    Script(String),

    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
}

impl Error {
    /// The page to open in a browser when the website wants to see one first: a challenge,
    /// or a plain refusal that is often the start of one. Port of what Kotatsu's
    /// `CloudFlareProtectedException.url` is used for.
    pub fn browser_url(&self) -> Option<String> {
        let url = match self {
            Self::Net(NetError::CloudflareChallenge { url } | NetError::UnexpectedHtml { url }) => url,
            Self::Net(NetError::Http { status, url }) if matches!(status.as_u16(), 401 | 403 | 503) => url,
            _ => return None,
        };
        let parsed = url::Url::parse(url).ok()?;
        // Endpoints for scripts show nothing useful; the site's front page passes the same check.
        let path = parsed.path();
        if path.ends_with(".php") || path.contains("/ajax") {
            return Some(parsed.join("/").ok()?.into());
        }
        Some(parsed.into())
    }

    pub fn parse(message: impl Into<String>, url: impl Into<String>) -> Self {
        Self::Parse {
            message: message.into(),
            url: url.into(),
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
