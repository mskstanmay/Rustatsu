//! Helpers mirroring kotatsu-parsers' `util` package.

pub mod chapters;
pub mod crypto;
pub mod date;
pub mod html;
pub mod json;
pub mod locale;
pub mod selector;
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

/// Port of Kotlin's `substringBeforeLast(delimiter)`: the whole string if not found.
pub fn substring_before_last<'a>(s: &'a str, delimiter: &str) -> &'a str {
    s.rfind(delimiter).map_or(s, |i| &s[..i])
}

/// Port of `String.nullIfEmpty()`.
pub fn non_empty(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.is_empty())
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
