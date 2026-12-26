//! Port of `ChaptersListBuilder`: keeps order, drops chapters with duplicate ids.

use std::collections::HashSet;

use rustatsu_model::MangaChapter;

use crate::Result;

/// Port of `mapChapters(reversed)`: the index passed to `transform` only advances when
/// a chapter was added (not `None`, not a duplicate).
pub fn map_chapters<T>(
    items: &[T],
    reversed: bool,
    mut transform: impl FnMut(usize, &T) -> Result<Option<MangaChapter>>,
) -> Result<Vec<MangaChapter>> {
    let mut builder = ChaptersBuilder::with_capacity(items.len());
    let mut index = 0;
    let mut push = |item: &T| -> Result<()> {
        if builder.add(transform(index, item)?) {
            index += 1;
        }
        Ok(())
    };
    if reversed {
        items.iter().rev().try_for_each(&mut push)?;
    } else {
        items.iter().try_for_each(&mut push)?;
    }
    Ok(builder.into_vec())
}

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
