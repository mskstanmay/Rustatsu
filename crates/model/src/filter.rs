use serde::{Deserialize, Serialize};

use crate::{ContentRating, ContentType, Demographic, MangaState, MangaTag, OrderedSet};

/// Port of `YEAR_UNKNOWN`.
pub const YEAR_UNKNOWN: i32 = 0;

/// A BCP-47 language tag such as `en`, `pt-BR` or `zh-Hant`.
///
/// Stand-in for `java.util.Locale`; parsers only ever use the language/region parts.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Locale(pub String);

impl Locale {
    pub fn new(tag: impl Into<String>) -> Self {
        Self(tag.into().replace('_', "-"))
    }

    /// The language subtag, e.g. `pt` for `pt-BR` (Java `Locale.getLanguage()`).
    pub fn language(&self) -> &str {
        self.0.split('-').next().unwrap_or("")
    }

    /// The full tag (Java `Locale.toLanguageTag()`).
    pub fn tag(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Locale {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Port of `MangaListFilter`: everything a user can filter a source listing by.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MangaListFilter {
    pub query: Option<String>,
    pub tags: OrderedSet<MangaTag>,
    pub tags_exclude: OrderedSet<MangaTag>,
    pub locale: Option<Locale>,
    pub original_locale: Option<Locale>,
    pub states: OrderedSet<MangaState>,
    pub content_rating: OrderedSet<ContentRating>,
    pub types: OrderedSet<ContentType>,
    pub demographics: OrderedSet<Demographic>,
    pub year: i32,
    pub year_from: i32,
    pub year_to: i32,
    pub author: Option<String>,
}

impl MangaListFilter {
    /// A filter with only a search query.
    pub fn search(query: impl Into<String>) -> Self {
        Self {
            query: Some(query.into()),
            ..Self::default()
        }
    }

    /// The query if it is non-empty (Kotlin: `!query.isNullOrEmpty()`).
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref().filter(|q| !q.is_empty())
    }

    fn is_non_search_options_empty(&self) -> bool {
        self.tags.is_empty()
            && self.tags_exclude.is_empty()
            && self.locale.is_none()
            && self.original_locale.is_none()
            && self.states.is_empty()
            && self.content_rating.is_empty()
            && self.year == YEAR_UNKNOWN
            && self.year_from == YEAR_UNKNOWN
            && self.year_to == YEAR_UNKNOWN
            && self.types.is_empty()
            && self.demographics.is_empty()
            && self.author.as_deref().is_none_or(str::is_empty)
    }

    pub fn is_empty(&self) -> bool {
        self.is_non_search_options_empty() && self.query().is_none()
    }

    pub fn has_non_search_options(&self) -> bool {
        !self.is_non_search_options_empty()
    }
}

/// Port of `MangaListFilterCapabilities`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterCapabilities {
    pub is_multiple_tags_supported: bool,
    pub is_tags_exclusion_supported: bool,
    pub is_search_supported: bool,
    pub is_search_with_filters_supported: bool,
    pub is_year_supported: bool,
    pub is_year_range_supported: bool,
    pub is_original_locale_supported: bool,
    pub is_author_search_supported: bool,
}

/// Port of `MangaListFilterOptions`: the values a source offers for each filter.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FilterOptions {
    pub available_tags: OrderedSet<MangaTag>,
    pub available_states: OrderedSet<MangaState>,
    pub available_content_rating: OrderedSet<ContentRating>,
    pub available_content_types: OrderedSet<ContentType>,
    pub available_demographics: OrderedSet<Demographic>,
    pub available_locales: OrderedSet<Locale>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_filter_semantics() {
        assert!(MangaListFilter::default().is_empty());
        assert!(
            MangaListFilter {
                query: Some(String::new()),
                ..Default::default()
            }
            .is_empty()
        );
        let f = MangaListFilter::search("one piece");
        assert!(!f.is_empty());
        assert!(!f.has_non_search_options());
    }

    #[test]
    fn locale_parts() {
        let l = Locale::new("pt_BR");
        assert_eq!(l.tag(), "pt-BR");
        assert_eq!(l.language(), "pt");
    }
}
