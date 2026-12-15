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

    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
}

impl Error {
    pub fn parse(message: impl Into<String>, url: impl Into<String>) -> Self {
        Self::Parse {
            message: message.into(),
            url: url.into(),
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
