//! URL helpers. Port of `Parse.kt` / `String.kt` URL functions.

use std::sync::LazyLock;

use regex::Regex;

static SCHEME_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\w{2,6}://").expect("valid regex"));

/// Port of `String.toAbsoluteUrl(domain)`.
pub fn to_absolute_url(url: &str, domain: &str) -> String {
    if let Some(rest) = url.strip_prefix("//") {
        format!("https://{rest}")
    } else if url.starts_with('/') {
        format!("https://{domain}{url}")
    } else if SCHEME_PREFIX.is_match(url) {
        url.to_owned()
    } else {
        format!("https://{domain}/{url}")
    }
}

/// Port of `String.toRelativeUrl(domain)`.
pub fn to_relative_url(url: &str, domain: &str) -> String {
    if url.is_empty() || url.starts_with('/') {
        return url.to_owned();
    }
    // Same pattern as Kotlin, including its `+` quirk on the last domain character.
    let pattern = format!("(?i)^[^/]{{2,6}}://{}+/", regex::escape(domain));
    match Regex::new(&pattern) {
        Ok(re) => re.replace(url, "/").into_owned(),
        Err(_) => url.to_owned(),
    }
}

/// Port of `String.urlEncoded()` (Java `URLEncoder`, UTF-8: space becomes `+`).
pub fn url_encoded(s: &str) -> String {
    form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// Port of `String.urlDecode()` (Java `URLDecoder`, UTF-8: `+` becomes a space).
pub fn url_decoded(s: &str) -> String {
    let raw = format!("v={}", s.replace('&', "%26"));
    form_urlencoded::parse(raw.as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_urls() {
        assert_eq!(to_absolute_url("//cdn.x/a.jpg", "d.org"), "https://cdn.x/a.jpg");
        assert_eq!(to_absolute_url("/manga/1", "d.org"), "https://d.org/manga/1");
        assert_eq!(to_absolute_url("http://e.org/x", "d.org"), "http://e.org/x");
        assert_eq!(to_absolute_url("manga/1", "d.org"), "https://d.org/manga/1");
    }

    #[test]
    fn relative_urls() {
        assert_eq!(to_relative_url("https://d.org/manga/1", "d.org"), "/manga/1");
        assert_eq!(to_relative_url("HTTPS://D.ORG/x", "d.org"), "/x");
        assert_eq!(
            to_relative_url("https://other.org/x", "d.org"),
            "https://other.org/x"
        );
        assert_eq!(to_relative_url("/already", "d.org"), "/already");
    }

    #[test]
    fn encodes_like_java_url_encoder() {
        assert_eq!(url_encoded("one piece & co*"), "one+piece+%26+co*");
        assert_eq!(url_encoded("ä~"), "%C3%A4%7E");
    }
}
