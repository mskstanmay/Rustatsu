//! `rimg` URI scheme: serves remote images through Rust.
//!
//! Image hosts often check `Referer`/`User-Agent` (hotlink protection), which a
//! webview `<img>` cannot set. The frontend requests
//! `rimg://localhost/<percent-encoded "SOURCE|url">` (on Windows
//! `http://rimg.localhost/...`) and we fetch with that source's headers, exactly as
//! Kotatsu's image loader does via the parser's interceptor.

use percent_encoding::percent_decode_str;
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

use crate::state::AppState;

pub fn handle<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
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
    let parser = match state.parser(source) {
        Ok(p) => p,
        Err(e) => return error(StatusCode::NOT_FOUND, &e),
    };
    match parser.web_client().get(url).await {
        Ok(resp) => {
            tracing::debug!(%source, bytes = resp.body.len(), "image");
            Response::builder()
                .status(StatusCode::OK)
                .header(
                    header::CONTENT_TYPE,
                    resp.content_type().unwrap_or("application/octet-stream"),
                )
                .header(header::CACHE_CONTROL, "max-age=86400")
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(resp.body)
                .unwrap_or_else(|e| error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))
        }
        Err(e) => {
            tracing::debug!(%url, "image failed: {e}");
            error(StatusCode::BAD_GATEWAY, &e.to_string())
        }
    }
}

fn error(status: StatusCode, message: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain")
        .body(message.as_bytes().to_vec())
        .unwrap_or_default()
}
