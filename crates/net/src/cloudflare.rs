//! Port of kotatsu-parsers' `CloudFlareHelper.checkResponseForProtection`.

use reqwest::StatusCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protection {
    None,
    /// A challenge page a browser can pass (`challenge-error-title`/`-text`).
    Captcha,
    /// An explicit block page (`blocked_why_headline`).
    Blocked,
}

/// Only 403 and 503 responses are inspected, as in Kotatsu.
pub fn detect(status: StatusCode, body: &[u8]) -> Protection {
    if status != StatusCode::FORBIDDEN && status != StatusCode::SERVICE_UNAVAILABLE {
        return Protection::None;
    }
    let body = String::from_utf8_lossy(body);
    if body.contains("data-translate=\"blocked_why_headline\"") {
        Protection::Blocked
    } else if body.contains("id=\"challenge-error-title\"") || body.contains("id=\"challenge-error-text\"") {
        Protection::Captcha
    } else {
        Protection::None
    }
}

/// Port of `CloudFlareHelper.isCloudFlareCookie`.
pub fn is_cloudflare_cookie(name: &str) -> bool {
    name.starts_with("cf_") || name.starts_with("_cf") || name.starts_with("__cf") || name == "csrftoken"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_challenge_and_block_pages() {
        let challenge = br#"<html><h1 id="challenge-error-title">Verify you are human</h1></html>"#;
        let blocked = br#"<h2 data-translate="blocked_why_headline">Why have I been blocked?</h2>"#;
        assert_eq!(detect(StatusCode::FORBIDDEN, challenge), Protection::Captcha);
        assert_eq!(
            detect(StatusCode::SERVICE_UNAVAILABLE, blocked),
            Protection::Blocked
        );
        assert_eq!(detect(StatusCode::OK, challenge), Protection::None);
        assert_eq!(detect(StatusCode::FORBIDDEN, b"nope"), Protection::None);
        assert!(is_cloudflare_cookie("cf_clearance"));
        assert!(!is_cloudflare_cookie("session"));
    }
}
