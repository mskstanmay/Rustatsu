use async_trait::async_trait;
use rustatsu_model::{
    FilterCapabilities, FilterOptions, Manga, MangaChapter, MangaListFilter, MangaPage, SortOrder, SourceInfo,
};
use rustatsu_net::WebClient;
use rustatsu_net::header::HeaderMap;

use crate::Result;
use crate::base::ParserBase;
use crate::config::ConfigKey;
use crate::util::url::to_absolute_url;

/// A manga source. Port of kotatsu-parsers' `MangaParser` interface.
///
/// Implementations hold a [`ParserBase`] and only need to provide the required
/// methods; everything else has Kotatsu's default behavior.
///
/// **HTML and `Send`:** `scraper::Html` is not `Send`, so it must not be held across
/// an `.await`. Fetch first, then parse and extract in a synchronous helper.
#[async_trait]
pub trait MangaParser: Send + Sync {
    fn base(&self) -> &ParserBase;

    fn available_sort_orders(&self) -> &'static [SortOrder];

    fn filter_capabilities(&self) -> FilterCapabilities;

    /// List titles. `offset` is the number of items the caller already has.
    async fn get_list(&self, offset: usize, order: SortOrder, filter: &MangaListFilter)
    -> Result<Vec<Manga>>;

    /// Fill in description, tags, chapters, etc. for a title from [`Self::get_list`].
    async fn get_details(&self, manga: &Manga) -> Result<Manga>;

    async fn get_pages(&self, chapter: &MangaChapter) -> Result<Vec<MangaPage>>;

    async fn get_filter_options(&self) -> Result<FilterOptions>;

    // ---- provided ----

    fn source(&self) -> &'static SourceInfo {
        self.base().source
    }

    /// Port of `defaultSortOrder`.
    fn default_sort_order(&self) -> SortOrder {
        SortOrder::default_of(self.available_sort_orders()).unwrap_or(SortOrder::Updated)
    }

    /// The configured domain (port of `domain`).
    fn domain(&self) -> String {
        self.base().domain()
    }

    /// Port of `onCreateConfig`: the settings this source exposes.
    fn config_keys(&self) -> Vec<ConfigKey> {
        vec![self.base().domain_key.clone()]
    }

    /// Port of `getRequestHeaders`.
    fn request_headers(&self) -> HeaderMap {
        self.base().request_headers()
    }

    /// An HTTP client with this source's default headers (also for page images).
    fn web_client(&self) -> WebClient {
        self.base().web()
    }

    /// Resolve the final image URL of a page. Port of `getPageUrl`.
    async fn get_page_url(&self, page: &MangaPage) -> Result<String> {
        Ok(to_absolute_url(&page.url, &self.domain()))
    }
}
