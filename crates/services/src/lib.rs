//! Clients for services the user has an account with. Nothing here talks to a service before
//! the user has connected it, and nothing depends on the desktop app.

pub mod discord;
pub mod oauth;
pub mod sync;
pub mod trackers;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the service could not be reached: {0}")]
    Http(#[from] reqwest::Error),
    /// The service answered with an error of its own.
    #[error("{0}")]
    Service(String),
    #[error("unexpected answer from the service: {0}")]
    Answer(String),
    #[error("log in again to continue")]
    AuthRequired,
    #[error("enter the client ID first")]
    NoClient,
    #[error("{0}")]
    Login(&'static str),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

static CLIENT: std::sync::RwLock<Option<reqwest::Client>> = std::sync::RwLock::new(None);

/// Makes all services use a client from `builder`, which carries the user's proxy and DNS
/// settings.
pub fn configure(builder: reqwest::ClientBuilder) -> Result<()> {
    let client = finish(builder)?;
    *CLIENT.write().unwrap_or_else(|e| e.into_inner()) = Some(client);
    Ok(())
}

/// Small HTTP client that says plainly who is calling.
fn finish(builder: reqwest::ClientBuilder) -> reqwest::Result<reqwest::Client> {
    builder
        .user_agent("Rustatsu")
        .timeout(std::time::Duration::from_secs(30))
        .build()
}

fn http_client() -> reqwest::Client {
    let set = CLIENT.read().unwrap_or_else(|e| e.into_inner()).clone();
    set.unwrap_or_else(|| finish(rustatsu_net::base_client_builder()).unwrap_or_default())
}

/// The readable part of an error answer: JSON messages, else short plain text.
fn error_message(status: reqwest::StatusCode, body: &str) -> String {
    let json: Option<serde_json::Value> = serde_json::from_str(body).ok();
    let text = json.as_ref().and_then(|v| {
        let first = &v["errors"][0];
        [
            &v["message"],
            &v["error_description"],
            &first["message"],
            &first["detail"],
            &first["title"],
            &v["error"],
            v,
        ]
        .into_iter()
        .find_map(|v| v.as_str())
    });
    match text.or_else(|| Some(body.trim()).filter(|b| !b.is_empty() && b.len() < 200 && !b.contains('<'))) {
        Some(text) => format!("The service answered: {text} ({})", status.as_u16()),
        None => format!("The service answered with error {}", status.as_u16()),
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::sync::{Arc, Mutex};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Local HTTP server that plays back answers and records `(head, body)` of each request.
    pub async fn serve(answers: Vec<(u16, &'static str)>) -> (String, Arc<Mutex<Vec<(String, String)>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let log: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let requests = Arc::clone(&log);
        tokio::spawn(async move {
            for (status, answer) in answers {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut data = Vec::new();
                let (head, body) = loop {
                    let mut buffer = [0; 4096];
                    let n = stream.read(&mut buffer).await.unwrap();
                    data.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&data);
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length = head
                        .lines()
                        .find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok())
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.to_owned(), body.to_owned());
                    }
                };
                requests.lock().unwrap().push((head, body));
                let answer = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        (base, log)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_answers_are_readable() {
        let message = |body| error_message(reqwest::StatusCode::BAD_REQUEST, body);
        assert_eq!(
            message(r#"{"errors":[{"message":"Not Found."}]}"#),
            "The service answered: Not Found. (400)"
        );
        assert_eq!(
            message("\"Wrong password\""),
            "The service answered: Wrong password (400)"
        );
        assert_eq!(message("<html>x"), "The service answered with error 400");
    }
}
