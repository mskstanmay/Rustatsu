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

pub struct PageImage {
    pub bytes: Vec<u8>,
    /// `Content-Type` as sent by the site.
    pub mime: String,
}

/// Login support. Port of `MangaParserAuthProvider`.
#[async_trait]
pub trait AuthProvider: Send + Sync {
    /// Page where the user logs in, opened in a browser window.
    fn auth_url(&self) -> String;

    /// Quick check of the stored session, without a request.
    fn is_authorized(&self) -> bool;

    /// Name of the entry in the website's local storage that holds the login, for sites that
    /// do not use cookies. The app keeps a copy under
    /// [`SESSION_STORAGE`](crate::base::SESSION_STORAGE).
    /// Port of what upstream reads with `WebViewHelper.getLocalStorageValue`.
    fn storage_key(&self) -> Option<&'static str> {
        None
    }

    /// The access token in such an entry, `None` for a guest's. Tells a new login from one
    /// that ran out: websites rewrite the rest of the entry on every visit.
    fn storage_token(&self, _entry: &str) -> Option<String> {
        None
    }

    /// Name of the logged-in user.
    async fn username(&self) -> Result<String>;
}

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

    /// Titles similar to this one. Port of `getRelatedManga`.
    async fn get_related(&self, seed: &Manga) -> Result<Vec<Manga>> {
        crate::explore::find_related(self, seed).await
    }

    /// The `url` of the title at a web address of this source, `None` if there is none.
    /// Port of the `resolveLink` overrides.
    fn link_url(&self, link: &url::Url) -> Option<String> {
        let path = &link[url::Position::BeforePath..url::Position::AfterQuery];
        (path.len() > 1).then(|| path.to_owned())
    }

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

    /// Login support, for sources that have it.
    fn auth(&self) -> Option<&dyn AuthProvider> {
        None
    }

    /// Repairs a page image that the site delivers shuffled; `None` leaves it as it is.
    /// Port of the parsers' `intercept` overrides that call `redrawImageResponse`.
    fn redraw_image(&self, _url: &str, _bytes: &[u8]) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }

    /// Loads a page or cover image with this source's headers, ready to be shown.
    async fn load_image(&self, url: &str) -> Result<PageImage> {
        let response = self.web_client().get(url).await?;
        if let Some(bytes) = self.redraw_image(url, &response.body)? {
            return Ok(PageImage {
                bytes,
                mime: "image/jpeg".into(),
            });
        }
        Ok(PageImage {
            mime: response
                .content_type()
                .unwrap_or("application/octet-stream")
                .to_owned(),
            bytes: response.body,
        })
    }

    /// Resolve the final image URL of a page. Port of `getPageUrl`.
    async fn get_page_url(&self, page: &MangaPage) -> Result<String> {
        Ok(to_absolute_url(&page.url, &self.domain()))
    }
}
