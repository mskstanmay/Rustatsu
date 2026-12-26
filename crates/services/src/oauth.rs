//! Login through the user's own web browser (RFC 8252): the service sends the browser back to
//! a page this computer serves for a moment.
//!
//! Upstream registers the `kotatsu://` scheme for this, which other programs could claim.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

use crate::{Error, Result};

/// Fixed, because services only accept the exact address registered with them.
pub const PORT: u16 = 47823;
const PATH: &str = "/callback";

pub fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}{PATH}")
}

/// Unguessable text for `state` and for the PKCE verifier. Port of `generateCodeVerifier`.
pub fn random_token() -> String {
    let mut bytes = [0; 50];
    getrandom::fill(&mut bytes).expect("the system has no random numbers");
    URL_SAFE_NO_PAD.encode(bytes)
}

pub struct Callback(TcpListener);

impl Callback {
    pub async fn listen(port: u16) -> Result<Self> {
        Ok(Self(TcpListener::bind(("127.0.0.1", port)).await?))
    }

    pub fn redirect_uri(&self) -> Result<String> {
        Ok(redirect_uri(self.0.local_addr()?.port()))
    }

    /// Waits for the browser to come back with a login code. Requests without the right
    /// `state` are ignored: any website could send them.
    pub async fn code(self, state: &str, timeout: Duration) -> Result<String> {
        let wait = async {
            loop {
                let (stream, _) = self.0.accept().await?;
                let answer = tokio::time::timeout(Duration::from_secs(5), handle(stream, state)).await;
                if let Ok(Ok(Some(result))) = answer {
                    return result;
                }
            }
        };
        tokio::time::timeout(timeout, wait)
            .await
            .unwrap_or(Err(Error::Login("The login was not finished in time")))
    }
}

/// `None` if the request was not the one being waited for.
async fn handle(mut stream: TcpStream, state: &str) -> Result<Option<Result<String>>> {
    let mut data = Vec::new();
    let mut buffer = [0; 1024];
    while !data.windows(2).any(|w| w == b"\r\n") && data.len() < 8192 {
        match stream.read(&mut buffer).await? {
            0 => break,
            n => data.extend_from_slice(&buffer[..n]),
        }
    }
    let text = String::from_utf8_lossy(&data);
    let result = parse(text.lines().next().unwrap_or_default(), state);
    let (status, message) = match &result {
        None => ("404 Not Found", "Nothing here."),
        Some(Ok(_)) => (
            "200 OK",
            "You are logged in. You can close this page and go back to Rustatsu.",
        ),
        Some(Err(_)) => ("200 OK", "The login was cancelled. You can close this page."),
    };
    let answer = format!(
        "HTTP/1.1 {status}\r\ncontent-type: text/plain; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{message}",
        message.len()
    );
    stream.write_all(answer.as_bytes()).await?;
    stream.shutdown().await?;
    Ok(result)
}

fn parse(request_line: &str, state: &str) -> Option<Result<String>> {
    let target = request_line.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    let find = |name| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v);
    if url.path() != PATH || find("state")? != state {
        return None;
    }
    Some(match find("code") {
        Some(code) => Ok(code.into_owned()),
        None => Err(Error::Login("The login was cancelled")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_the_right_answer_counts() {
        let callback = Callback::listen(0).await.unwrap();
        let uri = callback.redirect_uri().unwrap();
        let wait = tokio::spawn(callback.code("secret", Duration::from_secs(10)));
        let get = |url: String| async { reqwest::get(url).await.unwrap().status().as_u16() };
        assert_eq!(get(format!("{uri}?code=evil&state=guess")).await, 404);
        assert_eq!(get(format!("{uri}?code=evil")).await, 404);
        assert_eq!(get(uri.replace("/callback", "/favicon.ico")).await, 404);
        assert_eq!(get(format!("{uri}?code=a%2Fb&state=secret")).await, 200);
        assert_eq!(wait.await.unwrap().unwrap(), "a/b");

        let callback = Callback::listen(0).await.unwrap();
        let uri = callback.redirect_uri().unwrap();
        let wait = tokio::spawn(callback.code("s", Duration::from_secs(10)));
        assert_eq!(get(format!("{uri}?error=access_denied&state=s")).await, 200);
        assert!(matches!(wait.await.unwrap(), Err(Error::Login(_))));

        let late = Callback::listen(0).await.unwrap();
        assert!(late.code("s", Duration::from_millis(20)).await.is_err());
        assert_ne!(random_token(), random_token());
    }
}
