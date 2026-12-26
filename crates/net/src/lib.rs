//! HTTP layer for Rustatsu.
//!
//! [`HttpClient`] is the process-wide client (connection pool + cookie jar), the
//! counterpart of the `OkHttpClient` in Kotatsu's `MangaLoaderContext`.
//! [`WebClient`] is a cheap per-source view of it that applies the source's default
//! headers, mirroring Kotatsu's `CommonHeadersInterceptor` + `OkHttpWebClient`.

mod cloudflare;
mod error;
mod network;
mod response;
pub mod user_agents;

use std::sync::Arc;
use std::time::Duration;
use std::{
    io::BufReader,
    path::PathBuf,
    sync::{Mutex, RwLock},
};

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, REFERER, USER_AGENT};
use reqwest::{Method, RequestBuilder};
use url::Url;

pub use cloudflare::{Protection, is_cloudflare_cookie};
pub use error::NetError;
pub use network::{DnsProvider, NetworkConfig, ProxyConfig, ProxyKind, base_client_builder, client_builder};
pub use reqwest::{StatusCode, header};
pub use response::Response;

pub type Result<T, E = NetError> = std::result::Result<T, E>;

/// Shared HTTP client: connection pool, cookie jar, timeouts, decompression.
#[derive(Clone)]
pub struct HttpClient {
    /// Replaced when the proxy or DNS settings change; all clones follow.
    client: Arc<RwLock<reqwest::Client>>,
    cookies: Arc<CookieJar>,
}

impl HttpClient {
    pub fn new() -> Result<Self> {
        Self::with_cookies(CookieJar::in_memory())
    }

    /// Opens the standard RFC cookie store and persists it as the app receives cookies.
    pub fn new_persistent(cookie_file: PathBuf) -> Result<Self> {
        Self::with_cookies(CookieJar::open(cookie_file))
    }

    fn with_cookies(cookies: CookieJar) -> Result<Self> {
        let cookies = Arc::new(cookies);
        let client = Self::build(&NetworkConfig::default(), &cookies)?;
        Ok(Self {
            client: Arc::new(RwLock::new(client)),
            cookies,
        })
    }

    fn build(config: &NetworkConfig, cookies: &Arc<CookieJar>) -> Result<reqwest::Client> {
        Ok(client_builder(config)?
            .cookie_provider(Arc::clone(cookies))
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(60))
            .build()?)
    }

    /// Applies new proxy and DNS settings to every later request.
    pub fn configure(&self, config: &NetworkConfig) -> Result<()> {
        let client = Self::build(config, &self.cookies)?;
        *self.client.write().unwrap_or_else(|e| e.into_inner()) = client;
        Ok(())
    }

    /// The cookie jar shared by every request. The app copies the cookies of its browser
    /// window into it after the user passed a check or logged in.
    pub fn cookies(&self) -> &CookieJar {
        &self.cookies
    }

    /// The underlying reqwest client, for callers that need full control.
    pub fn inner(&self) -> reqwest::Client {
        self.client.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// A per-source client that applies `defaults` to every request.
    pub fn web_client(&self, defaults: RequestDefaults) -> WebClient {
        WebClient {
            http: self.clone(),
            defaults,
        }
    }
}

/// RFC-aware cookie storage backed by cookie_store. With a path it is flushed atomically
/// to disk whenever it changes.
pub struct CookieJar {
    store: Mutex<cookie_store::CookieStore>,
    path: Option<PathBuf>,
}

impl CookieJar {
    fn in_memory() -> Self {
        Self {
            store: Mutex::default(),
            path: None,
        }
    }

    fn open(path: PathBuf) -> Self {
        let store = std::fs::File::open(&path)
            .ok()
            .and_then(|file| cookie_store::serde::json::load_all(BufReader::new(file)).ok())
            .unwrap_or_default();
        Self {
            store: Mutex::new(store),
            path: Some(path),
        }
    }

    /// `(name, value)` of the cookies a request to `https://<domain>/` would carry. Port of
    /// `CookieJar.getCookies(domain)`.
    pub fn for_domain(&self, domain: &str) -> Vec<(String, String)> {
        let Ok(url) = Url::parse(&format!("https://{domain}/")) else {
            return Vec::new();
        };
        self.store
            .lock()
            .map(|store| {
                store
                    .get_request_values(&url)
                    .map(|(name, value)| (name.to_owned(), value.to_owned()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Stores cookies given as `Set-Cookie` values, e.g. those of a browser window.
    pub fn insert<'a>(&self, url: &Url, cookies: impl IntoIterator<Item = &'a str>) {
        let cookies = cookies
            .into_iter()
            .filter_map(|c| cookie_store::RawCookie::parse(c).ok())
            .map(cookie_store::RawCookie::into_owned);
        if let Ok(mut store) = self.store.lock() {
            store.store_response_cookies(cookies, url);
            self.persist(&store);
        }
    }

    /// Forgets the cookies of a domain, which logs out of the site. A passed browser check
    /// is not part of the login and stays.
    pub fn clear_domain(&self, domain: &str) {
        let Ok(url) = Url::parse(&format!("https://{domain}/")) else {
            return;
        };
        if let Ok(mut store) = self.store.lock() {
            let found: Vec<_> = store
                .matches(&url)
                .into_iter()
                .filter(|c| !is_cloudflare_cookie(c.name()))
                .map(|c| {
                    let domain = String::from(&c.domain);
                    (domain, String::from(&c.path), c.name().to_owned())
                })
                .collect();
            for (domain, path, name) in found {
                store.remove(&domain, &path, &name);
            }
            self.persist(&store);
        }
    }

    /// Forgets every cookie: all logins and passed checks.
    pub fn clear(&self) {
        if let Ok(mut store) = self.store.lock() {
            store.clear();
            self.persist(&store);
        }
    }

    fn persist(&self, store: &cookie_store::CookieStore) {
        let Some(path) = &self.path else { return };
        let mut bytes = Vec::new();
        if let Err(error) = cookie_store::serde::json::save_incl_expired_and_nonpersistent(store, &mut bytes)
        {
            tracing::warn!("serializing cookies: {error}");
            return;
        }
        let temp = path.with_extension("json.tmp");
        if let Err(error) = std::fs::write(&temp, bytes) {
            tracing::warn!("writing cookie store: {error}");
            return;
        }
        if std::fs::rename(&temp, path).is_err() {
            let _ = std::fs::remove_file(path);
            if let Err(error) = std::fs::rename(&temp, path) {
                tracing::warn!("replacing cookie store: {error}");
            }
        }
    }
}

impl reqwest::cookie::CookieStore for CookieJar {
    fn set_cookies(&self, headers: &mut dyn Iterator<Item = &HeaderValue>, url: &Url) {
        self.insert(
            url,
            headers.filter_map(|h| std::str::from_utf8(h.as_bytes()).ok()),
        );
    }

    fn cookies(&self, url: &Url) -> Option<HeaderValue> {
        let store = self.store.lock().ok()?;
        let value = store
            .get_request_values(url)
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ");
        (!value.is_empty())
            .then(|| HeaderValue::from_str(&value).ok())
            .flatten()
    }
}

/// Default headers for a source's requests.
///
/// Header precedence matches Kotatsu's `CommonHeadersInterceptor`: per-request
/// headers win, then the parser's own headers (`getRequestHeaders()`), then a
/// fallback `User-Agent`, then `Referer: https://<domain>/`.
#[derive(Debug, Clone, Default)]
pub struct RequestDefaults {
    pub headers: HeaderMap,
    pub fallback_user_agent: Option<String>,
    pub referer_domain: Option<String>,
}

impl RequestDefaults {
    fn apply(&self, extra: Option<&HeaderMap>) -> HeaderMap {
        let mut out = extra.cloned().unwrap_or_default();
        for (name, value) in &self.headers {
            if !out.contains_key(name) {
                out.insert(name.clone(), value.clone());
            }
        }
        if !out.contains_key(USER_AGENT)
            && let Some(ua) = self
                .fallback_user_agent
                .as_deref()
                .and_then(|ua| HeaderValue::from_str(ua).ok())
        {
            out.insert(USER_AGENT, ua);
        }
        if !out.contains_key(REFERER)
            && let Some(domain) = &self.referer_domain
            && let Ok(v) = HeaderValue::from_str(&format!("https://{domain}/"))
        {
            out.insert(REFERER, v);
        }
        out
    }
}

/// Per-source HTTP client. Port of kotatsu-parsers' `WebClient`.
///
/// Every response goes through [`Response::ensure_success`]-style checks: non-2xx
/// statuses, Cloudflare challenges and rate limiting become typed [`NetError`]s.
#[derive(Clone)]
pub struct WebClient {
    http: HttpClient,
    defaults: RequestDefaults,
}

impl WebClient {
    pub async fn get(&self, url: &str) -> Result<Response> {
        self.get_with_headers(url, None).await
    }

    pub async fn get_with_headers(&self, url: &str, headers: Option<&HeaderMap>) -> Result<Response> {
        self.send(self.request(Method::GET, url, headers)?).await
    }

    pub async fn head(&self, url: &str) -> Result<Response> {
        self.send(self.request(Method::HEAD, url, None)?).await
    }

    /// `application/x-www-form-urlencoded` POST.
    pub async fn post_form(
        &self,
        url: &str,
        form: &[(&str, &str)],
        headers: Option<&HeaderMap>,
    ) -> Result<Response> {
        let body: String = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form)
            .finish();
        self.post_encoded(url, body, headers).await
    }

    /// POST of an already-encoded `a=1&b=2` payload (Kotlin `httpPost(url, payload)`).
    /// Like upstream, the payload is split into pairs and each part canonicalized.
    pub async fn post_payload(
        &self,
        url: &str,
        payload: &str,
        headers: Option<&HeaderMap>,
    ) -> Result<Response> {
        let pairs: Vec<(&str, &str)> = payload.split('&').filter_map(|kv| kv.split_once('=')).collect();
        self.post_form_encoded(url, &pairs, headers).await
    }

    /// Form POST whose names/values are already URL-encoded (OkHttp
    /// `FormBody.Builder.addEncoded`, used by Kotlin `httpPost(url, Map)`): existing
    /// `%XX` escapes and `+` are kept, other unsafe characters are escaped.
    pub async fn post_form_encoded(
        &self,
        url: &str,
        form: &[(&str, &str)],
        headers: Option<&HeaderMap>,
    ) -> Result<Response> {
        self.post_encoded(url, encode_form_already_encoded(form), headers)
            .await
    }

    pub async fn post_json(
        &self,
        url: &str,
        body: &serde_json::Value,
        headers: Option<&HeaderMap>,
    ) -> Result<Response> {
        let req = self.request(Method::POST, url, headers)?.json(body);
        self.send(req).await
    }

    /// Port of `WebClient.graphQLQuery`: POSTs `{query}` and fails on GraphQL errors.
    pub async fn graphql(&self, endpoint: &str, query: &str) -> Result<serde_json::Value> {
        let body = serde_json::json!({
            "operationName": null,
            "variables": {},
            "query": format!("{{{query}}}"),
        });
        let json: serde_json::Value = self.post_json(endpoint, &body, None).await?.json()?;
        if let Some(errors) = json.get("errors").and_then(|e| e.as_array())
            && !errors.is_empty()
        {
            return Err(NetError::GraphQl {
                url: endpoint.to_owned(),
                errors: errors.clone(),
            });
        }
        Ok(json)
    }

    async fn post_encoded(&self, url: &str, body: String, headers: Option<&HeaderMap>) -> Result<Response> {
        let req = self
            .request(Method::POST, url, headers)?
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body);
        self.send(req).await
    }

    fn request(&self, method: Method, url: &str, headers: Option<&HeaderMap>) -> Result<RequestBuilder> {
        let url = Url::parse(url).map_err(|e| NetError::InvalidUrl {
            url: url.to_owned(),
            reason: e.to_string(),
        })?;
        Ok(self
            .http
            .inner()
            .request(method, url)
            .headers(self.defaults.apply(headers)))
    }

    async fn send(&self, req: RequestBuilder) -> Result<Response> {
        let response = match test_site() {
            Some(base) => send_to_test_site(req, base).await?,
            None => Response::read(req.send().await?).await?,
        };
        tracing::debug!(status = %response.status, url = %response.url, "http");
        response.ensure_success()
    }
}

/// Debug builds send every request to this local server instead of the website, which is how
/// `oracle/sample_check.py` runs parsers without a network. Never set in release builds.
fn test_site() -> Option<&'static Url> {
    static BASE: std::sync::OnceLock<Option<Url>> = std::sync::OnceLock::new();
    BASE.get_or_init(|| {
        if !cfg!(debug_assertions) {
            return None;
        }
        Url::parse(&std::env::var("RUSTATSU_TEST_SITE").ok()?).ok()
    })
    .as_ref()
}

/// The server learns the real address from a header; the parser sees it as the response's.
async fn send_to_test_site(req: RequestBuilder, base: &Url) -> Result<Response> {
    let (client, req) = req.build_split();
    let mut req = req?;
    let url = std::mem::replace(req.url_mut(), base.clone());
    if let Ok(value) = HeaderValue::from_str(url.as_str()) {
        req.headers_mut().insert("x-test-url", value);
    }
    let response = Response::read(client.execute(req).await?).await?;
    Ok(Response { url, ..response })
}

/// Joins already-encoded pairs into a form body with OkHttp's canonicalization.
pub fn encode_form_already_encoded(form: &[(&str, &str)]) -> String {
    form.iter()
        .map(|(k, v)| format!("{}={}", canonicalize_form(k), canonicalize_form(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// OkHttp `canonicalize(FORM_ENCODE_SET, alreadyEncoded = true, plusIsSpace = true)`.
fn canonicalize_form(s: &str) -> String {
    const FORM_ENCODE_SET: &str = " \"':;<=>@[]^`{}|/\\?#&!$(),~";
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let is_escape = b == b'%'
            && bytes.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
            && bytes.get(i + 2).is_some_and(u8::is_ascii_hexdigit);
        if is_escape {
            out.push_str(&s[i..i + 3]);
            i += 3;
            continue;
        }
        if b == b'+' || (b > 0x20 && b < 0x7f && b != b'%' && !FORM_ENCODE_SET.as_bytes().contains(&b)) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
        i += 1;
    }
    out
}

/// Builds a header map from `(name, value)` pairs, skipping invalid entries.
pub fn headers<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (k, v) in pairs {
        if let (Ok(k), Ok(v)) = (HeaderName::try_from(k), HeaderValue::from_str(v)) {
            map.insert(k, v);
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn already_encoded_forms_match_okhttp() {
        let body = encode_form_already_encoded(&[
            ("vars[s]", "one+piece%20x"),
            ("template", "madara-core%2Fcontent"),
            ("raw", "a b/ü%"),
        ]);
        assert_eq!(
            body,
            "vars%5Bs%5D=one+piece%20x&template=madara-core%2Fcontent&raw=a%20b%2F%C3%BC%25"
        );
    }

    #[test]
    fn cookies_of_a_browser_session_can_be_added_and_forgotten() {
        let jar = CookieJar::in_memory();
        let url = Url::parse("https://www.site.test/login").unwrap();
        jar.insert(
            &url,
            [
                "sid=1; Path=/; Secure; HttpOnly",
                "cf_clearance=x; Domain=.site.test; Path=/",
            ],
        );
        let mut names: Vec<_> = jar.for_domain("www.site.test").into_iter().map(|c| c.0).collect();
        names.sort();
        assert_eq!(names, ["cf_clearance", "sid"]);
        // Host-only cookies stay with their host, domain cookies reach subdomains.
        assert_eq!(
            jar.for_domain("api.site.test"),
            [("cf_clearance".into(), "x".into())]
        );
        assert!(jar.for_domain("other.test").is_empty());
        jar.clear_domain("www.site.test");
        // Logging out keeps the passed browser check.
        assert_eq!(
            jar.for_domain("www.site.test"),
            [("cf_clearance".into(), "x".into())]
        );
    }

    #[test]
    fn header_precedence_matches_kotatsu() {
        let defaults = RequestDefaults {
            headers: headers([("user-agent", "ParserUA"), ("x-a", "parser")]),
            fallback_user_agent: Some("FallbackUA".into()),
            referer_domain: Some("example.org".into()),
        };
        let out = defaults.apply(Some(&headers([("x-a", "request")])));
        assert_eq!(out["x-a"], "request");
        assert_eq!(out[USER_AGENT], "ParserUA");
        assert_eq!(out[REFERER], "https://example.org/");

        let out = RequestDefaults {
            fallback_user_agent: Some("FallbackUA".into()),
            ..Default::default()
        }
        .apply(None);
        assert_eq!(out[USER_AGENT], "FallbackUA");
        assert!(!out.contains_key(REFERER));
    }
}
