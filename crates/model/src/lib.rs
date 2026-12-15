//! Core data model for Rustatsu.
//!
//! This is a port of `org.koitharu.kotatsu.parsers.model`. Field names serialize in
//! camelCase and enums in SCREAMING_SNAKE_CASE so JSON produced here lines up with
//! JSON produced from the original Kotlin types (see the `oracle/` harness).

mod enums;
mod filter;
mod manga;
mod source;
mod uid;

pub use enums::{ContentRating, ContentType, Demographic, MangaState, SortOrder};
pub use filter::{FilterCapabilities, FilterOptions, Locale, MangaListFilter, YEAR_UNKNOWN};
pub use manga::{Manga, MangaChapter, MangaPage, MangaTag, RATING_UNKNOWN};
pub use source::SourceInfo;
pub use uid::{generate_uid, generate_uid_from_id, long_hash_code};

/// Insertion-ordered set, matching Kotlin's default `LinkedHashSet` semantics.
pub type OrderedSet<T> = indexmap::IndexSet<T>;
