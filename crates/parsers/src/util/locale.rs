//! Locale display names.
//!
//! Kotatsu names chapter branches with `Locale.getDisplayName(locale)` (the language's
//! own name, title-cased). Rust has no CLDR in std, so this table was generated on a
//! JVM (Java 21) to reproduce those strings exactly, quirks included: Java reads
//! `es-la` / `ja-ro` region subtags as Laos / Romania.

const NATIVE_NAMES: &[(&str, &str)] = &[
    ("af", "Afrikaans"),
    ("ar", "العربية"),
    ("az", "Azərbaycan"),
    ("be", "Беларуская"),
    ("bg", "Български"),
    ("bn", "বাংলা"),
    ("ca", "Català"),
    ("ca-ad", "Català (Andorra)"),
    ("cs", "Čeština"),
    ("cv", "Чӑваш"),
    ("da", "Dansk"),
    ("de", "Deutsch"),
    ("el", "Ελληνικά"),
    ("en", "English"),
    ("eo", "Esperanto"),
    ("es", "Español"),
    ("es-la", "Español (Laos)"),
    ("et", "Eesti"),
    ("eu", "Euskara"),
    ("fa", "فارسی"),
    ("fi", "Suomi"),
    ("fil", "Filipino"),
    ("fr", "Français"),
    ("ga", "Gaeilge"),
    ("he", "עברית"),
    ("hi", "हिन्दी"),
    ("hr", "Hrvatski"),
    ("hu", "Magyar"),
    ("hy", "Հայերեն"),
    ("id", "Indonesia"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("ja-ro", "日本語 (ルーマニア)"),
    ("jv", "Jawa"),
    ("ka", "Ქართული"),
    ("kk", "Қазақ тілі"),
    ("km", "ខ្មែរ"),
    ("ko", "한국어"),
    ("ko-ro", "한국어 (루마니아)"),
    ("la", "Latin"),
    ("lt", "Lietuvių"),
    ("lv", "Latviešu"),
    ("mn", "Монгол"),
    ("ms", "Melayu"),
    ("my", "မြန်မာ"),
    ("ne", "नेपाली"),
    ("nl", "Nederlands"),
    ("no", "Norsk"),
    ("pl", "Polski"),
    ("pt", "Português"),
    ("pt-br", "Português (Brasil)"),
    ("ro", "Română"),
    ("ru", "Русский"),
    ("sk", "Slovenčina"),
    ("sl", "Slovenščina"),
    ("sq", "Shqip"),
    ("sr", "Српски"),
    ("sv", "Svenska"),
    ("ta", "தமிழ்"),
    ("te", "తెలుగు"),
    ("th", "ไทย"),
    ("ti", "ትግርኛ"),
    ("tl", "Tagalog"),
    ("tr", "Türkçe"),
    ("uk", "Українська"),
    ("ur", "اردو"),
    ("uz", "O‘zbek"),
    ("vi", "Tiếng Việt"),
    ("zh", "中文"),
    ("zh-hk", "中文 (中國香港特別行政區)"),
    ("zh-ro", "中文 (罗马尼亚)"),
];

/// The title-cased native display name of a language tag, as Kotatsu shows it.
/// Unknown tags fall back to the tag itself.
pub fn native_display_name(tag: &str) -> String {
    let lower = tag.to_ascii_lowercase().replace('_', "-");
    NATIVE_NAMES
        .iter()
        .find(|(code, _)| *code == lower)
        .map_or_else(|| tag.to_owned(), |(_, name)| (*name).to_owned())
}

/// `Locale.getDisplayLanguage(ENGLISH).lowercase()`, which gallery sites use in URLs.
pub fn english_language_name(language: &str) -> Option<&'static str> {
    Some(match language {
        "ar" => "arabic",
        "ca" => "catalan",
        "ceb" => "cebuano",
        "cs" => "czech",
        "da" => "danish",
        "de" => "german",
        "en" => "english",
        "eo" => "esperanto",
        "es" => "spanish",
        "et" => "estonian",
        "fr" => "french",
        "hi" => "hindi",
        "hu" => "hungarian",
        "id" => "indonesian",
        "it" => "italian",
        "ja" => "japanese",
        "jv" => "javanese",
        "ko" => "korean",
        "pl" => "polish",
        "pt" => "portuguese",
        "ru" => "russian",
        "th" => "thai",
        "tr" => "turkish",
        "uk" => "ukrainian",
        "vi" => "vietnamese",
        "zh" => "chinese",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_and_unknown_tags() {
        assert_eq!(native_display_name("pt-br"), "Português (Brasil)");
        assert_eq!(native_display_name("EN"), "English");
        assert_eq!(native_display_name("xx-yy"), "xx-yy");
    }
}
