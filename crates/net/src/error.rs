use reqwest::StatusCode;

/// Network-level failures.
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("request failed: {0}")]
    Request(#[from] reqwest::Error),

    #[error("invalid url {url:?}: {reason}")]
    InvalidUrl { url: String, reason: String },

    /// The network settings cannot work as they are.
    #[error("{0}")]
    Settings(&'static str),

    #[error("HTTP {status} at {url}")]
    Http { status: StatusCode, url: String },

    #[error("not found: {url}")]
    NotFound { url: String },

    #[error("too many requests at {url}")]
    TooManyRequests {
        url: String,
        retry_after_secs: Option<u64>,
    },

    /// A Cloudflare challenge that a browser could solve (Kotatsu shows its webview).
    #[error("Cloudflare challenge at {url}")]
    CloudflareChallenge { url: String },

    /// Cloudflare refused the request outright.
    #[error("blocked by Cloudflare at {url}")]
    CloudflareBlocked { url: String },

    #[error("GraphQL error at {url}: {errors:?}")]
    GraphQl {
        url: String,
        errors: Vec<serde_json::Value>,
    },

    #[error("invalid JSON from {url}: {source}")]
    Json { url: String, source: serde_json::Error },

    /// Expected JSON, got an HTML page (typically an anti-bot challenge or login
    /// page). Needs the browser flow planned for the desktop app.
    #[error("expected JSON but got an HTML page at {url} (likely a browser challenge)")]
    UnexpectedHtml { url: String },
}
