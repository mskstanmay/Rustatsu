use serde::{Deserialize, Serialize};

use crate::{ContentRating, MangaState, OrderedSet};

/// Port of `RATING_UNKNOWN`.
pub const RATING_UNKNOWN: f32 = -1.0;

/// A manga/comic title. Port of `org.koitharu.kotatsu.parsers.model.Manga`.
///
/// `url` is source-relative where possible (e.g. `/manga/123`); `public_url` is the
/// absolute URL a user would open in a browser. `source` is the source name, e.g.
/// `"MANGADEX"`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manga {
    pub id: i64,
    pub title: String,
    pub alt_titles: OrderedSet<String>,
    pub url: String,
    pub public_url: String,
    /// Normalized to `0.0..=1.0`, or [`RATING_UNKNOWN`].
    pub rating: f32,
    pub content_rating: Option<ContentRating>,
    pub cover_url: Option<String>,
    pub tags: OrderedSet<MangaTag>,
    pub state: Option<MangaState>,
    pub authors: OrderedSet<String>,
    #[serde(default)]
    pub large_cover_url: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// `None` until details are loaded.
    #[serde(default)]
    pub chapters: Option<Vec<MangaChapter>>,
    pub source: String,
}

impl Manga {
    /// Port of `Manga.hasRating`.
    pub fn has_rating(&self) -> bool {
        self.rating > 0.0 && self.rating <= 1.0
    }

    /// Chapters of one translation branch (port of `getChapters(branch)`).
    pub fn chapters_in_branch(&self, branch: Option<&str>) -> Vec<&MangaChapter> {
        self.chapters
            .iter()
            .flatten()
            .filter(|c| c.branch.as_deref() == branch)
            .collect()
    }

    /// Branch name to chapter count, in first-seen order (port of `getBranches()`).
    pub fn branches(&self) -> indexmap::IndexMap<Option<String>, usize> {
        let mut out = indexmap::IndexMap::new();
        for c in self.chapters.iter().flatten() {
            *out.entry(c.branch.clone()).or_insert(0) += 1;
        }
        out
    }

    pub fn find_chapter(&self, id: i64) -> Option<&MangaChapter> {
        self.chapters.iter().flatten().find(|c| c.id == id)
    }
}

/// Port of `MangaChapter`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MangaChapter {
    pub id: i64,
    pub title: Option<String>,
    /// Chapter number, `0.0` if unknown.
    pub number: f32,
    /// Volume number, `0` if unknown.
    pub volume: i32,
    pub url: String,
    pub scanlator: Option<String>,
    /// Upload time in epoch milliseconds, `0` if unknown.
    pub upload_date: i64,
    /// Translation/team branch; `None` for sources without branches.
    pub branch: Option<String>,
    pub source: String,
}

impl MangaChapter {
    /// Port of the (deprecated but widely used) `MangaChapter.name` fallback title.
    pub fn display_name(&self) -> String {
        if let Some(t) = self.title.as_deref().filter(|t| !t.is_empty()) {
            return t.to_owned();
        }
        let mut s = String::new();
        if self.volume > 0 {
            s.push_str(&format!("Vol {} ", self.volume));
        }
        if self.number > 0.0 {
            s.push_str(&format!("Chapter {}", format_simple(self.number)));
        } else {
            s.push_str("Unnamed");
        }
        s
    }
}

/// Port of `Float.formatSimple()`: drops a trailing `.0`.
pub fn format_simple(n: f32) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// Port of `MangaPage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MangaPage {
    pub id: i64,
    pub url: String,
    pub preview: Option<String>,
    pub source: String,
}

/// Port of `MangaTag`. `key` is the source-specific identifier, `title` is for display.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MangaTag {
    pub title: String,
    pub key: String,
    pub source: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(number: f32, volume: i32, title: Option<&str>) -> MangaChapter {
        MangaChapter {
            id: 1,
            title: title.map(str::to_owned),
            number,
            volume,
            url: "/c".into(),
            scanlator: None,
            upload_date: 0,
            branch: None,
            source: "TEST".into(),
        }
    }

    #[test]
    fn display_name_fallbacks() {
        assert_eq!(chapter(12.5, 2, None).display_name(), "Vol 2 Chapter 12.5");
        assert_eq!(chapter(3.0, 0, Some("")).display_name(), "Chapter 3");
        assert_eq!(chapter(0.0, 0, None).display_name(), "Unnamed");
        assert_eq!(chapter(1.0, 0, Some("Prologue")).display_name(), "Prologue");
    }

    #[test]
    fn json_uses_kotlin_field_names() {
        let json = serde_json::to_value(chapter(1.0, 0, None)).unwrap();
        assert!(json.get("uploadDate").is_some());
        assert!(json.get("upload_date").is_none());
    }
}
