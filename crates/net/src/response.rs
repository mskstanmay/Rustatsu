use reqwest::StatusCode;
use reqwest::header::{HeaderMap, RETRY_AFTER};
use url::Url;

use crate::cloudflare::{self, Protection};
use crate::{NetError, Result};

/// A fully buffered HTTP response.
///
/// Buffering keeps parsers simple (they parse whole documents anyway) and lets the
/// status/Cloudflare checks inspect the body before the parser sees it.
#[derive(Debug, Clone)]
pub struct Response {
    /// Final URL after redirects (Jsoup's `baseUri` for relative links).
    pub url: Url,
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Response {
    pub(crate) async fn read(resp: reqwest::Response) -> Result<Self> {
        let url = resp.url().clone();
        let status = resp.status();
        let headers = resp.headers().clone();
        let body = resp.bytes().await?.to_vec();
        Ok(Self {
            url,
            status,
            headers,
            body,
        })
    }

    /// Port of `Response.ensureSuccess()` plus the Cloudflare interceptor.
    pub(crate) fn ensure_success(self) -> Result<Self> {
        let url = self.url.to_string();
        match cloudflare::detect(self.status, &self.body) {
            Protection::Captcha => return Err(NetError::CloudflareChallenge { url }),
            Protection::Blocked => return Err(NetError::CloudflareBlocked { url }),
            Protection::None => {}
        }
        match self.status {
            s if s.is_success() || s.is_redirection() => Ok(self),
            StatusCode::NOT_FOUND => Err(NetError::NotFound { url }),
            StatusCode::TOO_MANY_REQUESTS => {
                let retry_after_secs = self
                    .headers
                    .get(RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse().ok());
                Err(NetError::TooManyRequests {
                    url,
                    retry_after_secs,
                })
            }
            status => Err(NetError::Http { status, url }),
        }
    }

    /// Body decoded as UTF-8 (lossy), like Jsoup's default charset handling.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.body).map_err(|source| {
            let url = self.url.to_string();
            // An HTML page where JSON was expected is almost always a bot-check or
            // login page the request was redirected to; say so instead of
            // reporting a syntax error.
            if self.content_type().is_some_and(|c| c.contains("html")) {
                NetError::UnexpectedHtml { url }
            } else {
                NetError::Json { url, source }
            }
        })
    }

    pub fn content_type(&self) -> Option<&str> {
        self.headers
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
    }
}
