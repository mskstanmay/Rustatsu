//! Helpers mirroring kotatsu-parsers' `util` package.

pub mod bitmap;
pub mod chapters;
pub mod crypto;
pub mod date;
pub mod html;
pub mod js;
pub mod json;
pub mod locale;
pub mod lzstring;
pub mod selector;
pub mod throttle;
pub mod url;

/// Port of `String.toTitleCase()`: uppercases only the first character.
pub fn to_title_case(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Port of `String.toTitleCase(locale)`. Only Turkic dotted/dotless `i` differs from
/// the locale-independent version.
pub fn to_title_case_locale(s: &str, locale: &str) -> String {
    let lang = locale.split(['-', '_']).next().unwrap_or("");
    if matches!(lang, "tr" | "az")
        && let Some(rest) = s.strip_prefix('i')
    {
        return format!("İ{rest}");
    }
    to_title_case(s)
}

/// Port of Kotlin's `substringAfter(delimiter)`: the whole string if not found.
pub fn substring_after<'a>(s: &'a str, delimiter: &str) -> &'a str {
    s.find(delimiter).map_or(s, |i| &s[i + delimiter.len()..])
}

/// Port of Kotlin's `substringBefore(delimiter)`: the whole string if not found.
pub fn substring_before<'a>(s: &'a str, delimiter: &str) -> &'a str {
    s.find(delimiter).map_or(s, |i| &s[..i])
}

/// Port of Kotlin's `substringAfterLast(delimiter)`: the whole string if not found.
pub fn substring_after_last<'a>(s: &'a str, delimiter: &str) -> &'a str {
    s.rfind(delimiter).map_or(s, |i| &s[i + delimiter.len()..])
}

/// Port of Kotlin's `substringBeforeLast(delimiter)`: the whole string if not found.
pub fn substring_before_last<'a>(s: &'a str, delimiter: &str) -> &'a str {
    s.rfind(delimiter).map_or(s, |i| &s[..i])
}

/// Port of `String.nullIfEmpty()`.
pub fn non_empty(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.is_empty())
}

/// Port of `oneOrThrowIfMany()`.
pub fn one_or_err<T>(set: &rustatsu_model::OrderedSet<T>) -> crate::Result<Option<&T>> {
    if set.len() > 1 {
        return Err(crate::Error::Unsupported(
            "multiple values are not supported by this source".into(),
        ));
    }
    Ok(set.first())
}

/// Port of `String.cssUrl()`: the argument of the first `url(...)`.
pub fn css_url(s: &str) -> Option<&str> {
    let rest = &s[s.find("url(")? + 4..];
    Some(rest[..rest.find(')')?].trim())
}

/// Kotlin `substringAfterLast(delimiter, "")`: empty when the delimiter is missing.
pub fn substring_after_last_or_empty<'a>(s: &'a str, delimiter: &str) -> &'a str {
    s.rfind(delimiter).map_or("", |i| &s[i + delimiter.len()..])
}

/// `href.removeSuffix("/").substringAfterLast('/')`, the usual tag key.
pub fn last_path_segment(href: &str) -> &str {
    let trimmed = href.strip_suffix('/').unwrap_or(href);
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// Java `String.hashCode()`, which a few parsers use for ids.
pub fn java_hash_code(s: &str) -> i32 {
    s.encode_utf16()
        .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// Kotlin `url.toHttpUrl().pathSegments[index]`.
pub fn path_segment(url: &str, index: usize) -> Option<String> {
    ::url::Url::parse(url)
        .ok()?
        .path_segments()?
        .nth(index)
        .map(str::to_owned)
}

/// First capture group of the first match.
pub fn find_group(re: &regex::Regex, s: &str) -> Option<String> {
    re.captures(s)?.get(1).map(|m| m.as_str().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kotlin_string_helpers() {
        assert_eq!(to_title_case("action"), "Action");
        assert_eq!(to_title_case(""), "");
        assert_eq!(substring_after("Chapter 12", "Chapter "), "12");
        assert_eq!(substring_after("Prologue", "Chapter "), "Prologue");
        assert_eq!(substring_before("en_US", "_"), "en");
    }
}
