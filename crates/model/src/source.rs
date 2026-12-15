use serde::Serialize;

use crate::ContentType;

/// Static description of a manga source.
///
/// Port of the `@MangaSourceParser` annotation plus the generated `MangaParserSource`
/// enum entry. `name` is the stable identifier and must equal the Kotlin enum name
/// (e.g. `"MANGADEX"`), because it feeds [`crate::generate_uid`] and is stored in
/// Kotatsu databases and backups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    pub name: &'static str,
    pub title: &'static str,
    /// Language code, or empty for multi-language sources.
    pub locale: &'static str,
    pub content_type: ContentType,
    /// Marked `@Broken` upstream.
    pub is_broken: bool,
}

impl SourceInfo {
    pub const fn new(name: &'static str, title: &'static str, locale: &'static str) -> Self {
        Self {
            name,
            title,
            locale,
            content_type: ContentType::Manga,
            is_broken: false,
        }
    }

    pub const fn content_type(mut self, content_type: ContentType) -> Self {
        self.content_type = content_type;
        self
    }

    pub const fn broken(mut self) -> Self {
        self.is_broken = true;
        self
    }

    /// Port of `AbstractMangaParser.isNsfwSource`.
    pub fn is_nsfw(&self) -> bool {
        self.content_type == ContentType::Hentai
    }
}
