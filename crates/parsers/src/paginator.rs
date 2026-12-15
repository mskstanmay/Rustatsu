//! Port of `Paginator` / `PagedMangaParser`: maps item offsets to site page numbers.

use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug)]
pub struct Paginator {
    page_size: usize,
    first_page: i32,
    /// offset -> page number that starts at that offset, learned from responses.
    pages: Mutex<HashMap<usize, i32>>,
}

impl Paginator {
    pub fn new(page_size: usize) -> Self {
        Self::with_first_page(page_size, 1)
    }

    pub fn with_first_page(page_size: usize, first_page: i32) -> Self {
        Self {
            page_size: page_size.max(1),
            first_page,
            pages: Mutex::new(HashMap::new()),
        }
    }

    pub fn page_for(&self, offset: usize) -> i32 {
        if offset == 0 {
            return self.first_page;
        }
        if let Some(&page) = self.pages.lock().unwrap_or_else(|e| e.into_inner()).get(&offset) {
            return page;
        }
        let int_page = (offset / self.page_size) as i32;
        let tail = offset % self.page_size;
        int_page + self.first_page + i32::from(tail != 0)
    }

    pub fn on_list_received(&self, offset: usize, page: i32, count: usize) {
        let next = if count > 0 { page + 1 } else { page };
        self.pages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(offset + count, next);
    }
}

/// The two paginators of a `PagedMangaParser`: one for browsing, one for search.
#[derive(Debug)]
pub struct PagedState {
    pub browse: Paginator,
    pub search: Paginator,
}

impl PagedState {
    pub fn new(page_size: usize) -> Self {
        Self::with_sizes(page_size, page_size)
    }

    /// Port of `setFirstPage(n)` for both paginators.
    pub fn with_first_page(page_size: usize, first_page: i32) -> Self {
        Self {
            browse: Paginator::with_first_page(page_size, first_page),
            search: Paginator::with_first_page(page_size, first_page),
        }
    }

    pub fn with_sizes(page_size: usize, search_page_size: usize) -> Self {
        Self {
            browse: Paginator::new(page_size),
            search: Paginator::new(search_page_size),
        }
    }

    pub fn for_query(&self, has_query: bool) -> &Paginator {
        if has_query { &self.search } else { &self.browse }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_real_page_sizes() {
        let p = Paginator::new(20);
        assert_eq!(p.page_for(0), 1);
        assert_eq!(p.page_for(20), 2);
        assert_eq!(p.page_for(25), 3);
        // The site actually returned 18 items on page 1.
        p.on_list_received(0, 1, 18);
        assert_eq!(p.page_for(18), 2);
    }
}
