//! Pure library logic: translation branches, new-chapter comparison and moving
//! reading progress between sources. Ported from `getPreferredBranch`,
//! `CheckNewChaptersUseCase.compare` and `MigrateUseCase.makeNewHistory`.

use rustatsu_model::{Manga, MangaChapter};
use rustatsu_storage::HistoryEntry;

/// Port of `Manga.getPreferredBranch`: the branch being read, else the largest one.
/// Deviation: upstream first looks for a branch named after the device language.
pub fn preferred_branch(manga: &Manga, current_chapter: Option<i64>) -> Option<String> {
    if let Some(chapter) = current_chapter.and_then(|id| manga.find_chapter(id)) {
        return chapter.branch.clone();
    }
    let mut best: Option<(Option<String>, usize)> = None;
    for (branch, count) in manga.branches() {
        // Kotlin's `maxBy` keeps the first of equal groups.
        if best.as_ref().is_none_or(|(_, n)| count > *n) {
            best = Some((branch, count));
        }
    }
    best.and_then(|(branch, _)| branch)
}

/// Result of comparing a title with its last tracked chapter.
#[derive(Debug, PartialEq)]
pub struct NewChapters {
    pub chapters: Vec<MangaChapter>,
    /// False when the tracked chapter is unknown, which restarts the counter.
    pub is_valid: bool,
}

/// Port of `CheckNewChaptersUseCase.compare`.
pub fn compare(last_chapter_id: i64, chapters: &[&MangaChapter]) -> NewChapters {
    let invalid = NewChapters {
        chapters: Vec::new(),
        is_valid: false,
    };
    if last_chapter_id == 0 {
        // First check, or the title was empty last time.
        return invalid;
    }
    match chapters.iter().rposition(|c| c.id == last_chapter_id) {
        Some(at) => NewChapters {
            chapters: chapters[at + 1..].iter().map(|c| (*c).clone()).collect(),
            is_valid: true,
        },
        None => invalid,
    }
}

/// Port of `MigrateUseCase.makeNewHistory`: finds the chapter in `new` that matches
/// the reading position in `old`. `None` if the new title has no chapters.
pub fn migrated_history(old: &Manga, new: &Manga, history: &HistoryEntry) -> Option<HistoryEntry> {
    let by_percent = |len: usize| {
        if (0.0..=1.0).contains(&history.percent) {
            ((len - 1) as f32 * history.percent) as usize
        } else {
            0
        }
    };
    let old_branch = preferred_branch(old, Some(history.chapter_id));
    let old_chapters = old.chapters_in_branch(old_branch.as_deref());
    let mut new_chapters = new.chapters_in_branch(old_branch.as_deref());
    if new_chapters.is_empty() {
        new_chapters = new.chapters_in_branch(preferred_branch(new, None).as_deref());
    }
    if new_chapters.is_empty() {
        return None;
    }
    let chapter = if old_chapters.is_empty() {
        // The old source is gone; all we know is how far the reader got.
        new_chapters[by_percent(new_chapters.len())]
    } else {
        let index = old_chapters
            .iter()
            .position(|c| c.id == history.chapter_id)
            .unwrap_or_else(|| by_percent(old_chapters.len()));
        let current = old_chapters[index];
        new_chapters
            .iter()
            .find(|c| current.number > 0.0 && c.volume == current.volume && c.number == current.number)
            // Deviation: sources disagree on volumes, so try the bare number before the index.
            .or_else(|| {
                new_chapters
                    .iter()
                    .find(|c| current.number > 0.0 && c.number == current.number)
            })
            .or_else(|| new_chapters.get(index))
            .or_else(|| new_chapters.last())
            .copied()?
    };
    let index = new_chapters.iter().position(|c| c.id == chapter.id)?;
    Some(HistoryEntry {
        manga_id: new.id,
        chapter_id: chapter.id,
        // Deviation: upstream leaves this unknown when chapters were matched; the UI
        // shows progress from it, so start from the matched chapter.
        percent: index as f32 / new_chapters.len() as f32,
        chapters_count: new_chapters.len() as i32,
        ..history.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(id: i64, number: f32, branch: Option<&str>) -> MangaChapter {
        MangaChapter {
            id,
            title: None,
            number,
            volume: 0,
            url: String::new(),
            scanlator: None,
            upload_date: 0,
            branch: branch.map(str::to_owned),
            source: "TEST".into(),
        }
    }

    fn manga(id: i64, chapters: Vec<MangaChapter>) -> Manga {
        serde_json::from_value(serde_json::json!({
            "id": id, "title": "T", "altTitles": [], "url": "/t", "publicUrl": "", "rating": -1.0,
            "contentRating": null, "coverUrl": null, "tags": [], "state": null, "authors": [],
            "source": "TEST", "chapters": chapters,
        }))
        .unwrap()
    }

    fn history(chapter_id: i64, percent: f32) -> HistoryEntry {
        HistoryEntry {
            manga_id: 1,
            created_at: 5,
            updated_at: 6,
            chapter_id,
            page: 3,
            scroll: 0.0,
            percent,
            chapters_count: 0,
        }
    }

    #[test]
    fn compares_like_kotatsu() {
        let all = [
            chapter(1, 1.0, None),
            chapter(2, 2.0, None),
            chapter(3, 3.0, None),
        ];
        let refs: Vec<_> = all.iter().collect();
        assert!(!compare(0, &refs).is_valid);
        assert!(!compare(99, &refs).is_valid);
        let none = compare(3, &refs);
        assert!(none.is_valid && none.chapters.is_empty());
        let two = compare(1, &refs);
        assert_eq!(two.chapters.iter().map(|c| c.id).collect::<Vec<_>>(), [2, 3]);
    }

    #[test]
    fn branch_of_current_chapter_wins() {
        let m = manga(
            1,
            vec![
                chapter(1, 1.0, Some("A")),
                chapter(2, 1.0, Some("B")),
                chapter(3, 2.0, Some("B")),
            ],
        );
        assert_eq!(preferred_branch(&m, None).as_deref(), Some("B"));
        assert_eq!(preferred_branch(&m, Some(1)).as_deref(), Some("A"));
    }

    #[test]
    fn migration_matches_number_then_percent() {
        let old = manga(1, vec![chapter(1, 1.0, None), chapter(2, 5.0, None)]);
        let new = manga(
            2,
            (1..=10)
                .map(|n| chapter(100 + n, n as f32, Some("Team")))
                .collect(),
        );
        let h = migrated_history(&old, &new, &history(2, 0.9)).unwrap();
        assert_eq!((h.manga_id, h.chapter_id, h.page), (2, 105, 3));
        assert_eq!(h.chapters_count, 10);

        // Dead source: no chapters known, only the percentage.
        let h = migrated_history(&manga(1, vec![]), &new, &history(2, 0.5)).unwrap();
        assert_eq!(h.chapter_id, 105);
        assert!(migrated_history(&old, &manga(3, vec![]), &history(2, 0.5)).is_none());
    }
}
