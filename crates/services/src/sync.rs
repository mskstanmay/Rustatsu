//! Client for the Kotatsu sync server (<https://github.com/KotatsuApp/kotatsu-syncserver>).
//! Port of `SyncAuthApi` and of the network half of `SyncHelper`.
//!
//! The password is used once to get a token and not kept, so an expired token means logging
//! in again (deviation: upstream stores the password and renews the token with it).

use reqwest::StatusCode;
use rustatsu_storage::SyncData;
use serde_json::{Value, json};
use url::Url;

use crate::{Error, Result, error_message, http_client};

pub struct SyncClient {
    http: reqwest::Client,
    base: String,
}

impl SyncClient {
    /// An address without a scheme means HTTPS (deviation: upstream assumes HTTP, which would
    /// send the password unprotected).
    pub fn new(address: &str) -> Result<Self> {
        let address = address.trim().trim_end_matches('/');
        let full = if address.contains("://") {
            address.to_owned()
        } else {
            format!("https://{address}")
        };
        match Url::parse(&full) {
            Ok(url) if matches!(url.scheme(), "http" | "https") && url.has_host() => Ok(Self {
                http: http_client(),
                base: full,
            }),
            _ => Err(Error::Login("This is not a server address")),
        }
    }

    pub fn address(&self) -> &str {
        &self.base
    }

    /// Returns the token for [`Self::exchange`]. A server open to new users creates the account.
    pub async fn authenticate(&self, email: &str, password: &str) -> Result<String> {
        let request = self.http.post(format!("{}/auth", self.base));
        let response = request
            .json(&json!({ "email": email, "password": password }))
            .send()
            .await?;
        let (status, body) = (response.status(), response.text().await?);
        if !status.is_success() {
            return Err(Error::Service(error_message(status, &body)));
        }
        let json: Value = serde_json::from_str(&body).map_err(|e| Error::Answer(e.to_string()))?;
        json["token"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| Error::Answer("no token".into()))
    }

    /// Sends the library and returns the merged state, `None` if the server has nothing newer.
    /// `resource` is `history` or `favourites`.
    pub async fn exchange(&self, token: &str, resource: &str, data: &SyncData) -> Result<Option<SyncData>> {
        let request = self.http.post(format!("{}/resource/{resource}", self.base));
        let response = request.bearer_auth(token).json(data).send().await?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED {
            return Err(Error::AuthRequired);
        }
        let body = response.text().await?;
        if !status.is_success() {
            return Err(Error::Service(error_message(status, &body)));
        }
        if status == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        serde_json::from_str(&body)
            .map(Some)
            .map_err(|e| Error::Answer(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::serve;

    #[tokio::test]
    async fn logs_in_and_exchanges() {
        let (base, log) = serve(vec![
            (200, r#"{"token":"T"}"#),
            (
                200,
                r#"{"history":[{"manga_id":9007199254740993}],"timestamp":5}"#,
            ),
            (204, ""),
            (401, ""),
            (400, "\"Wrong password\""),
        ])
        .await;
        let client = SyncClient::new(&format!("{base}/")).unwrap();
        let token = client.authenticate("a@b.c", "pw").await.unwrap();
        let data = SyncData {
            history: Some(vec![]),
            timestamp: 3,
            ..SyncData::default()
        };
        let answer = client.exchange(&token, "history", &data).await.unwrap().unwrap();
        assert_eq!(
            answer.history.unwrap()[0]["manga_id"].as_i64(),
            Some(9_007_199_254_740_993)
        );
        assert!(client.exchange(&token, "history", &data).await.unwrap().is_none());
        let refused = client.exchange(&token, "history", &data).await;
        assert!(matches!(refused, Err(Error::AuthRequired)));
        let wrong = client.authenticate("a@b.c", "no").await.unwrap_err();
        assert_eq!(wrong.to_string(), "The service answered: Wrong password (400)");

        let log = log.lock().unwrap();
        assert!(log[0].0.starts_with("POST /auth "));
        assert_eq!(log[0].1, r#"{"email":"a@b.c","password":"pw"}"#);
        assert!(log[1].0.starts_with("POST /resource/history "));
        assert!(log[1].0.contains("authorization: Bearer T"));
        assert_eq!(log[1].1, r#"{"history":[],"timestamp":3}"#);
    }

    #[test]
    fn addresses() {
        assert_eq!(
            SyncClient::new("sync.test").unwrap().address(),
            "https://sync.test"
        );
        assert_eq!(
            SyncClient::new("http://10.0.0.2:8080/").unwrap().address(),
            "http://10.0.0.2:8080"
        );
        assert!(SyncClient::new("").is_err());
        assert!(SyncClient::new("ftp://x").is_err());
    }
}
