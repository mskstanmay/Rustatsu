//! Port of `ChaptersListBuilder`: keeps order, drops chapters with duplicate ids.

use std::collections::HashSet;

use rustatsu_model::MangaChapter;

#[derive(Debug, Default)]
pub struct ChaptersBuilder {
    ids: HashSet<i64>,
    list: Vec<MangaChapter>,
}

impl ChaptersBuilder {
    pub fn with_capacity(n: usize) -> Self {
        Self {
            ids: HashSet::with_capacity(n),
            list: Vec::with_capacity(n),
        }
    }

    /// Returns `true` if the chapter was added (i.e. its id was new).
    pub fn add(&mut self, chapter: Option<MangaChapter>) -> bool {
        match chapter {
            Some(c) if self.ids.insert(c.id) => {
                self.list.push(c);
                true
            }
            _ => false,
        }
    }

    pub fn reverse(&mut self) {
        self.list.reverse();
    }

    pub fn into_vec(self) -> Vec<MangaChapter> {
        self.list
    }
}
