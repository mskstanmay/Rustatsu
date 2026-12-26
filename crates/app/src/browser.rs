//! The built-in browser window (Phase 6). Port of `CloudFlareActivity` and `BrowserActivity`.
//!
//! Some websites want to see a browser first, or need a login. The user opens such a site in
//! a window of its own and does there what the site asks for; the app then continues that
//! session by taking over its cookies. Nothing is solved or clicked automatically, and a site
//! that still refuses the app afterwards stays refused.
//!
//! The window shows untrusted pages. It has no capability, so Tauri rejects its commands, and
//! the `rimg` protocol only answers the main window.

// Android will need the rest once it can open websites.
#![cfg_attr(mobile, allow(dead_code))]

#[cfg(desktop)]
use std::{sync::Arc, time::Duration};

use rustatsu_net::is_cloudflare_cookie;
use rustatsu_parsers::MangaParser;
use rustatsu_parsers::base::SESSION_STORAGE;
#[cfg(desktop)]
use rustatsu_parsers::base::SESSION_USER_AGENT;
use serde::Serialize;
use tauri::webview::Cookie;
use tauri::{AppHandle, Manager, State, Url, WebviewWindow};
#[cfg(desktop)]
use tauri::{
    WebviewUrl, WebviewWindowBuilder, WindowEvent,
    webview::{NewWindowResponse, PageLoadEvent},
};

use crate::commands::{CmdError, CmdResult};
use crate::state::AppState;

pub const LABEL: &str = "browser";
/// Label of the invisible window that logs a website out.
const LOGOUT_LABEL: &str = "browser-logout";
/// Longest login entry of a website's local storage that is kept.
const MAX_STORED_LOGIN: usize = 64 * 1024;
/// Cookie Cloudflare sets once its check is passed.
const CLEARANCE: &str = "cf_clearance";

fn main_window(app: &AppHandle) -> CmdResult<WebviewWindow> {
    app.get_webview_window("main")
        .ok_or_else(|| "The app window is gone".into())
}

fn web_url(url: &str) -> CmdResult<Url> {
    Url::parse(url)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .ok_or_else(|| "Only web addresses can be opened".into())
}

/// Cookies for a page. Every window shares one browser profile, so the main one can be asked
/// after the browser window was closed. Blocks; WebView2 deadlocks when asked on its thread.
///
/// Cloudflare marks its cookies `Partitioned`, and WebView2 leaves those out when asked about
/// one address. They only show up in the list of all cookies.
async fn cookies(app: &AppHandle, url: &Url) -> CmdResult<Vec<Cookie<'static>>> {
    let (window, page) = (main_window(app)?, url.clone());
    let (found, all) = tauri::async_runtime::spawn_blocking(move || {
        Ok::<_, tauri::Error>((window.cookies_for_url(page)?, window.cookies()?))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    Ok(with_check_cookies(found, all, url.host_str().unwrap_or_default()))
}

/// Adds the Cloudflare cookies among `all` that belong to `host`. They are valid for the whole
/// domain. Of two with the same name the one that expires last comes last, so that it wins.
fn with_check_cookies(
    mut found: Vec<Cookie<'static>>,
    all: Vec<Cookie<'static>>,
    host: &str,
) -> Vec<Cookie<'static>> {
    for cookie in all {
        let ours = cookie.domain().is_some_and(|domain| {
            host.strip_suffix(domain)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        });
        if ours && is_cloudflare_cookie(cookie.name()) && !found.contains(&cookie) {
            found.push(cookie);
        }
    }
    found.sort_by_key(Cookie::expires_datetime);
    found
}

fn clearance(cookies: &[Cookie<'_>]) -> Option<String> {
    cookies
        .iter()
        .rfind(|c| c.name() == CLEARANCE)
        .map(|c| c.value().to_owned())
}

/// Runs a script in a window and returns its text result.
#[cfg(desktop)]
async fn eval_text(window: &WebviewWindow, script: String) -> Option<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let tx = std::sync::Mutex::new(Some(tx));
    window
        .eval_with_callback(script, move |json| {
            if let Some(tx) = tx.lock().ok().and_then(|mut tx| tx.take()) {
                let _ = tx.send(json);
            }
        })
        .ok()?;
    let json = tokio::time::timeout(Duration::from_secs(5), rx)
        .await
        .ok()?
        .ok()?;
    serde_json::from_str(&json).ok()
}

/// The browser's own User-Agent. Sites tie a session to it.
#[cfg(desktop)]
async fn user_agent(window: &WebviewWindow) -> Option<String> {
    eval_text(window, "navigator.userAgent".into()).await
}

/// The entry a website keeps in its local storage, if the window currently shows that site.
/// Port of `WebViewHelper.getLocalStorageValue`.
#[cfg(desktop)]
async fn stored_login(window: &WebviewWindow, domain: &str, key: &str) -> Option<String> {
    if window.url().ok()?.host_str() != Some(domain) {
        return None;
    }
    let key = serde_json::to_string(key).ok()?;
    let script =
        format!("(() => {{ try {{ return localStorage.getItem({key}) }} catch {{ return null }} }})()");
    eval_text(window, script)
        .await
        .filter(|value| value.len() <= MAX_STORED_LOGIN)
}

/// Nothing can be stored there, because there is no way to log in yet.
#[cfg(mobile)]
async fn forget_stored_login(_: &AppHandle, _: &AppState, _: &dyn MangaParser) -> CmdResult<()> {
    Ok(())
}

/// Removes a login from a website's local storage. Only a page of that website can do it, so
/// an invisible window opens it for a moment.
#[cfg(desktop)]
async fn forget_stored_login(app: &AppHandle, state: &AppState, parser: &dyn MangaParser) -> CmdResult<()> {
    let Some(key) = parser.auth().and_then(|a| a.storage_key()) else {
        return Ok(());
    };
    let domain = parser.domain();
    // Any page of the website will do; this one has no scripts and does not lead elsewhere.
    let page = web_url(&format!("https://{domain}/robots.txt"))?;
    let quoted = |s: &str| serde_json::to_string(s).map_err(|e| e.to_string());
    let script = format!(
        "if (location.hostname === {}) localStorage.removeItem({})",
        quoted(&domain)?,
        quoted(key)?
    );
    let (tx, mut loaded) = tokio::sync::mpsc::unbounded_channel();
    let mut window = WebviewWindowBuilder::new(app, LOGOUT_LABEL, WebviewUrl::External(page))
        .visible(false)
        .skip_taskbar(true)
        .focused(false)
        .data_directory(state.webview_dir.clone())
        .on_navigation(|url| matches!(url.scheme(), "http" | "https" | "about"))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .initialization_script(script)
        .on_page_load(move |_, payload| {
            if payload.event() == PageLoadEvent::Finished {
                let _ = tx.send(payload.url().host_str() == Some(&domain));
            }
        });
    if let Some(proxy) = &state.browser_proxy {
        window = window.proxy_url(proxy.clone());
    }
    let window = window.build().map_err(|e| e.to_string())?;
    let done = tokio::time::timeout(Duration::from_secs(20), async {
        while let Some(on_site) = loaded.recv().await {
            if on_site {
                return;
            }
        }
    })
    .await;
    let _ = window.destroy();
    done.map_err(|_| {
        "Logged out here, but the website did not open, so its own window may still be logged in".into()
    })
}

/// Cookies as `Set-Cookie` values for the app's jar. The browser names a domain for every
/// cookie, so those it does not also send to subdomains lose it: they belong to one host.
fn set_cookie_values(found: &[Cookie<'static>], for_subdomain: &[Cookie<'static>]) -> Vec<String> {
    let same =
        |a: &Cookie, b: &Cookie| a.name() == b.name() && a.domain() == b.domain() && a.path() == b.path();
    let value = |cookie: &Cookie<'static>| {
        let mut cookie = cookie.clone();
        if !for_subdomain.iter().any(|c| same(c, &cookie)) {
            cookie.unset_domain();
        }
        cookie.to_string()
    };
    found.iter().map(value).collect()
}

/// Takes the browser's cookies for a page over into the app's jar.
async fn import(app: &AppHandle, state: &AppState, url: &Url, found: &[Cookie<'static>]) -> CmdResult<()> {
    let mut subdomain = url.clone();
    let host = format!("subdomain.{}", url.host_str().unwrap_or_default());
    let wide = match subdomain.set_host(Some(&host)) {
        Ok(()) => cookies(app, &subdomain).await?,
        Err(_) => Vec::new(), // An IP address.
    };
    let values = set_cookie_values(found, &wide);
    let jar = state.ctx.http.cookies();
    jar.insert(url, values.iter().map(String::as_str));
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserResult {
    /// The check was passed or the login seen. Otherwise the user closed the window, which
    /// may still mean success on sites with a check of their own.
    passed: bool,
    cookies: usize,
}

/// Comes to Android later: its second window works differently, see HANDOFF.md.
#[cfg(mobile)]
#[tauri::command]
pub async fn open_browser() -> CmdResult<BrowserResult> {
    Err("Website checks and logins are not part of the Android version yet".into())
}

/// Opens a website for a check (`login` = false) or a login, waits until that is done or the
/// window is closed, and takes the session over.
#[cfg(desktop)]
#[tauri::command]
pub async fn open_browser(
    app: AppHandle,
    state: State<'_, AppState>,
    source: String,
    url: String,
    login: bool,
    challenge: bool,
) -> CmdResult<BrowserResult> {
    let url = web_url(&url)?;
    let parser = state.parser(&source)?;
    if let Some(open) = app.get_webview_window(LABEL) {
        let _ = open.set_focus();
        return Err("Another website is still open. Finish there first.".into());
    }
    let main = main_window(&app)?;
    // The clearance the site just refused. The browser may hold a newer one already.
    let refused = {
        let host = url.host_str().unwrap_or_default();
        let known = state.ctx.http.cookies().for_domain(host);
        known.into_iter().find(|(name, _)| name == CLEARANCE).map(|c| c.1)
    };

    let task = match (login, challenge) {
        (true, _) => "log in",
        (_, true) => "pass the check",
        // A plain refusal; there may be nothing to do in the window.
        _ => "see if it opens",
    };
    let title = format!(
        "{}: {task}, then close this window",
        url.host_str().unwrap_or_default()
    );
    let site = url.host_str().map(site_of);
    let handle = app.clone();
    let mut window = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::External(url.clone()))
        .title(title)
        .inner_size(1000.0, 760.0)
        .data_directory(state.webview_dir.clone())
        // Keeps `file:`, `rimg:` and other app links out of reach of the page.
        .on_navigation(|url| matches!(url.scheme(), "http" | "https" | "about" | "blob" | "data"))
        // Links to the same site stay in this window; pop-ups (mostly adverts) are dropped.
        .on_new_window(move |url, _| {
            if url.host_str().map(site_of) == site
                && let Some(window) = handle.get_webview_window(LABEL)
            {
                let _ = window.navigate(url);
            }
            NewWindowResponse::Deny
        });
    if let Some(proxy) = &state.browser_proxy {
        window = window.proxy_url(proxy.clone());
    }
    let window = window.build().map_err(|e| e.to_string())?;
    let closed = Arc::new(tokio::sync::Notify::new());
    window.on_window_event({
        let closed = Arc::clone(&closed);
        move |event| {
            if matches!(event, WindowEvent::Destroyed) {
                closed.notify_one();
            }
        }
    });

    // A login that ran out is still in the website's storage, so only a new one counts.
    let storage_key = parser.auth().filter(|_| login).and_then(|a| a.storage_key());
    let old_token = parser
        .base()
        .session_storage()
        .and_then(|entry| parser.auth()?.storage_token(&entry));
    let passed = loop {
        tokio::select! {
            () = closed.notified() => break false,
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        let current = cookies(&app, &url).await?;
        let done = if login {
            import(&app, state.inner(), &url, &current).await?;
            if let Some(key) = storage_key {
                let entry = stored_login(&window, &parser.domain(), key).await;
                let token = entry
                    .as_deref()
                    .and_then(|entry| parser.auth()?.storage_token(entry));
                let fresh = token.is_some() && token != old_token;
                if fresh {
                    state.db(|db| db.set_source_setting(&source, SESSION_STORAGE, entry.as_deref()))?;
                }
                fresh
            } else {
                parser.auth().is_some_and(|a| a.is_authorized())
            }
        } else {
            let now = clearance(&current);
            now.is_some() && now != refused
        };
        if done {
            // The site may still be storing the rest of its session.
            tokio::time::sleep(Duration::from_millis(700)).await;
            let _ = window.close();
            break true;
        }
    };

    let mut pages = vec![url.clone()];
    pages.extend(Url::parse(&format!("https://{}/", parser.domain())).ok());
    let mut count = 0;
    let mut cleared = false;
    for page in &pages {
        let found = cookies(&app, page).await?;
        cleared |= clearance(&found).is_some();
        count += found.len();
        import(&app, state.inner(), page, &found).await?;
    }
    // A passed check only counts for the browser that passed it.
    if (cleared || challenge && !login && count > 0)
        && let Some(ua) = user_agent(&main).await
    {
        state.db(|db| db.set_source_setting(&source, SESSION_USER_AGENT, Some(&ua)))?;
    }
    tracing::info!(%source, passed, cookies = count, cleared, "browser session");
    Ok(BrowserResult {
        passed,
        cookies: count,
    })
}

/// Last two labels of a host, enough to tell a site from an advert.
fn site_of(host: &str) -> String {
    let labels: Vec<_> = host.rsplit('.').take(2).collect();
    labels.into_iter().rev().collect::<Vec<_>>().join(".")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountDto {
    login_url: String,
    logged_in: bool,
}

/// Login state of a source, `None` if it has no login support.
#[tauri::command(async)]
pub fn source_account(state: State<'_, AppState>, source: String) -> CmdResult<Option<AccountDto>> {
    let parser = state.parser(&source)?;
    Ok(parser.auth().map(|auth| AccountDto {
        login_url: auth.auth_url(),
        logged_in: auth.is_authorized(),
    }))
}

#[tauri::command]
pub async fn source_username(state: State<'_, AppState>, source: String) -> CmdResult<String> {
    let parser = state.parser(&source)?;
    let auth = parser
        .auth()
        .ok_or_else(|| CmdError::from("This source has no login"))?;
    auth.username()
        .await
        .map_err(|e| CmdError::from_source(parser.as_ref(), e))
}

/// Forgets a source's session, in the app and in the browser profile.
#[tauri::command]
pub async fn log_out(app: AppHandle, state: State<'_, AppState>, source: String) -> CmdResult<()> {
    let parser = state.parser(&source)?;
    let domain = parser.domain();
    let url = web_url(&format!("https://{domain}/"))?;
    let found = cookies(&app, &url).await?;
    let window = main_window(&app)?;
    for cookie in found.into_iter().filter(|c| !is_cloudflare_cookie(c.name())) {
        let _ = window.delete_cookie(cookie);
    }
    state.ctx.http.cookies().clear_domain(&domain);
    if parser.base().session_storage().is_some() {
        state.db(|db| db.set_source_setting(&source, SESSION_STORAGE, None))?;
        forget_stored_login(&app, state.inner(), parser.as_ref()).await?;
    }
    Ok(())
}

/// Forgets every website session and cookie, in the app and in the browser profile. The
/// profile also holds the app's own preferences, so only its cookies go.
#[tauri::command]
pub async fn clear_cookies(app: AppHandle, state: State<'_, AppState>) -> CmdResult<usize> {
    let window = main_window(&app)?;
    let count = tauri::async_runtime::spawn_blocking(move || {
        let all = window.cookies()?;
        let count = all.len();
        for cookie in all {
            window.delete_cookie(cookie)?;
        }
        Ok::<_, tauri::Error>(count)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    state.ctx.http.cookies().clear();
    for source in state.db(|db| db.take_source_sessions(SESSION_STORAGE))? {
        if let Ok(parser) = state.parser(&source) {
            forget_stored_login(&app, state.inner(), parser.as_ref()).await?;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookies_keep_their_reach() {
        let host_only = Cookie::parse("sid=1; Domain=www.site.test; Path=/; Secure").unwrap();
        let wide = Cookie::parse("a=b; Domain=.site.test; Path=/").unwrap();
        assert_eq!(
            set_cookie_values(&[host_only, wide.clone()], &[wide]),
            ["sid=1; Secure; Path=/", "a=b; Path=/; Domain=site.test"]
        );
    }

    #[test]
    fn check_cookies_missing_from_the_page_are_added() {
        let cookie = |s: &str| Cookie::parse(s.to_owned()).unwrap();
        let sid = cookie("sid=1; Domain=site.test; Path=/");
        let old =
            cookie("cf_clearance=old; Domain=.site.test; Path=/; Expires=Fri, 01 Jan 2027 00:00:00 GMT");
        let new =
            cookie("cf_clearance=new; Domain=.site.test; Path=/; Expires=Sat, 02 Jan 2027 00:00:00 GMT");
        let all = vec![
            new.clone(),
            old.clone(),
            sid.clone(),
            cookie("cf_clearance=x; Domain=.other.test; Path=/"),
            cookie("cf_clearance=x; Domain=.evilsite.test; Path=/"),
            cookie("cf_clearance=x; Domain=.www.site.test; Path=/"),
            cookie("login=x; Domain=.site.test; Path=/"),
        ];
        let found = with_check_cookies(vec![sid.clone(), old.clone()], all.clone(), "site.test");
        assert_eq!(found, [sid, old.clone(), new.clone()]);
        assert_eq!(clearance(&found).as_deref(), Some("new"));
        // Reaches subdomains too, which `import` relies on to keep the cookie's domain.
        assert_eq!(
            with_check_cookies(Vec::new(), all, "subdomain.site.test"),
            [old, new]
        );
        assert_eq!(clearance(&[]), None);
    }

    #[test]
    fn only_web_pages_open_and_adverts_do_not_replace_them() {
        assert!(web_url("https://site.test/x").is_ok());
        for url in ["file:///c:/x", "javascript:alert(1)", "rimg://localhost/x", "x"] {
            assert!(web_url(url).is_err(), "{url}");
        }
        assert_eq!(site_of("www.site.test"), site_of("site.test"));
        assert_ne!(site_of("ads.test"), site_of("site.test"));
    }
}
