//! `rimg` URI scheme: serves remote images through Rust.
//!
//! Image hosts often check `Referer`/`User-Agent` (hotlink protection), which a
//! webview `<img>` cannot set. The frontend requests
//! `rimg://localhost/<percent-encoded "SOURCE|url">` (on Windows
//! `http://rimg.localhost/...`) and we fetch with that source's headers, exactly as
//! Kotatsu's image loader does via the parser's interceptor.

use percent_encoding::percent_decode_str;
use rustatsu_parsers::PageImage;
use std::hash::{Hash, Hasher};
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

use crate::state::AppState;

pub fn handle<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    // Websites open in windows of their own (`browser.rs`). They must not load addresses
    // through the app, with its cookies and past the browser's same-origin rules.
    if ctx.webview_label() != "main" {
        responder.respond(error(StatusCode::FORBIDDEN, "not available here"));
        return;
    }
    let app = ctx.app_handle().clone();
    if app.state::<AppState>().lock.is_locked() {
        responder.respond(error(StatusCode::FORBIDDEN, "locked"));
        return;
    }
    let path = request.uri().path().trim_start_matches('/').to_owned();
    tauri::async_runtime::spawn(async move {
        let decoded = percent_decode_str(&path).decode_utf8_lossy().into_owned();
        let response = match decoded.split_once('|') {
            Some((source, url)) => fetch(app.state::<AppState>().inner(), source, url).await,
            None => error(StatusCode::BAD_REQUEST, "expected SOURCE|url"),
        };
        responder.respond(response);
    });
}

async fn fetch(state: &AppState, source: &str, url: &str) -> Response<Vec<u8>> {
    match load(state, source, url).await {
        Ok(PageImage { bytes, mime }) => image_response(bytes, &mime),
        Err(e) => {
            tracing::debug!(%url, "image failed: {e}");
            error(StatusCode::BAD_GATEWAY, &e)
        }
    }
}

/// An image from this computer, the cache or the website.
pub async fn load(state: &AppState, source: &str, url: &str) -> Result<PageImage, String> {
    if let Some(address) = url.strip_prefix(crate::local::PAGE_PREFIX) {
        let roots = state.roots().map_err(|e| e.to_string())?;
        let address = address.to_owned();
        let read = tauri::async_runtime::spawn_blocking(move || crate::local::read_page(&roots, &address));
        let (bytes, mime) = read.await.map_err(|e| e.to_string())??;
        return Ok(PageImage {
            bytes,
            mime: mime.into(),
        });
    }
    let cache_path = cache_path(state, source, url);
    if let Ok(mut cached) = std::fs::read(&cache_path)
        && let Some(separator) = cached.iter().position(|b| *b == b'\n')
        && let Ok(mime) = std::str::from_utf8(&cached[..separator]).map(str::to_owned)
    {
        let bytes = cached.split_off(separator + 1);
        tracing::debug!(%source, bytes = bytes.len(), "image cache hit");
        return Ok(PageImage { bytes, mime });
    }
    let image = match state.image_proxy.load(state, url).await {
        Some(image) => image,
        // Imported libraries contain titles of sources that are not ported; their covers are
        // still worth a plain request.
        None => match state.parser(source) {
            Ok(parser) => parser.load_image(url).await.map_err(|e| e.to_string()),
            Err(_) => load_plain(state, url).await.map_err(|e| e.to_string()),
        }?,
    };
    tracing::debug!(%source, bytes = image.bytes.len(), "image");
    // Expired links and hotlink pages often answer 200 with HTML; caching that would keep the
    // page broken forever.
    if image.mime.starts_with("text/html") {
        return Err("the site sent a web page instead of an image".into());
    }
    let mut cache = Vec::with_capacity(image.mime.len() + 1 + image.bytes.len());
    cache.extend_from_slice(image.mime.as_bytes());
    cache.push(b'\n');
    cache.extend_from_slice(&image.bytes);
    let temp_path = cache_path.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&temp_path, cache).is_ok() {
        let _ = std::fs::rename(&temp_path, &cache_path);
    }
    Ok(image)
}

pub async fn load_plain(state: &AppState, url: &str) -> rustatsu_net::Result<PageImage> {
    let web = state.ctx.http.web_client(rustatsu_net::RequestDefaults {
        fallback_user_agent: Some(state.ctx.default_user_agent.clone()),
        ..Default::default()
    });
    let response = web.get(url).await?;
    Ok(PageImage {
        mime: response
            .content_type()
            .unwrap_or("application/octet-stream")
            .to_owned(),
        bytes: response.body,
    })
}

fn cache_path(state: &AppState, source: &str, url: &str) -> std::path::PathBuf {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    url.hash(&mut hasher);
    state
        .image_cache_dir
        .join(format!("{:016x}.img", hasher.finish()))
}

fn image_response(body: Vec<u8>, mime: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "max-age=86400")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(body)
        .unwrap_or_default()
}

fn error(status: StatusCode, message: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain")
        .body(message.as_bytes().to_vec())
        .unwrap_or_default()
}
