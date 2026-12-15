//! Port of kotatsu-parsers' `UserAgents`.

pub const CHROME_MOBILE: &str = "Mozilla/5.0 (Linux; Android 13) AppleWebKit/537.36 (KHTML, like Gecko) \
     Chrome/114.0.5735.196 Mobile Safari/537.36";

pub const FIREFOX_MOBILE: &str =
    "Mozilla/5.0 (Android 14; Mobile; LG-M255; rv:123.0) Gecko/123.0 Firefox/123.0";

pub const CHROME_DESKTOP: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/114.0.0.0 Safari/537.36";

pub const FIREFOX_DESKTOP: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:109.0) Gecko/20100101 Firefox/116.0";

/// Kotatsu (and its test harness) fall back to `FIREFOX_MOBILE` when no webview UA
/// is available; Rustatsu uses the same so sources see identical requests.
pub const DEFAULT: &str = FIREFOX_MOBILE;
