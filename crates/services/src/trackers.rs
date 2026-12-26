//! Reading trackers: Shikimori, AniList, MyAnimeList and Kitsu. Port of
//! `scrobbling/*/data/*Repository.kt` and `*Scrobbler.kt`.
//!
//! The first three want every app to be registered with them. Kotatsu's own registration is
//! not used here; the user enters the client ID of theirs.

use std::sync::Arc;

use reqwest::{Method, RequestBuilder, StatusCode};
use rustatsu_storage::Scrobbling;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use crate::{Error, Result, error_message, http_client};

/// Port of `ScrobblerService`; the numbers are stored in the library and in backups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    Shikimori = 1,
    Anilist = 2,
    Mal = 3,
    Kitsu = 4,
}

/// Port of `ScrobblingStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Planned,
    Reading,
    ReReading,
    Completed,
    OnHold,
    Dropped,
}

use Status::{Completed, Dropped, OnHold, Planned, ReReading, Reading};

impl Service {
    pub const ALL: [Self; 4] = [Self::Anilist, Self::Mal, Self::Kitsu, Self::Shikimori];

    pub fn from_id(id: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|s| *s as i32 == id)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Shikimori => "Shikimori",
            Self::Anilist => "AniList",
            Self::Mal => "MyAnimeList",
            Self::Kitsu => "Kitsu",
        }
    }

    /// Prefix of this service's settings.
    pub fn key(self) -> &'static str {
        match self {
            Self::Shikimori => "shikimori",
            Self::Anilist => "anilist",
            Self::Mal => "mal",
            Self::Kitsu => "kitsu",
        }
    }

    /// Where the user registers an app; `None` if the service needs no registration.
    pub fn registration_url(self) -> Option<&'static str> {
        match self {
            Self::Shikimori => Some("https://shikimori.one/oauth/applications"),
            Self::Anilist => Some("https://anilist.co/settings/developer"),
            Self::Mal => Some("https://myanimelist.net/apiconfig"),
            Self::Kitsu => None,
        }
    }

    /// The states a service knows, with its own names for them.
    pub fn statuses(self) -> &'static [(Status, &'static str)] {
        match self {
            Self::Shikimori => &[
                (Planned, "planned"),
                (Reading, "watching"),
                (ReReading, "rewatching"),
                (Completed, "completed"),
                (OnHold, "on_hold"),
                (Dropped, "dropped"),
            ],
            Self::Anilist => &[
                (Planned, "PLANNING"),
                (Reading, "CURRENT"),
                (ReReading, "REPEATING"),
                (Completed, "COMPLETED"),
                (OnHold, "PAUSED"),
                (Dropped, "DROPPED"),
            ],
            Self::Mal => &[
                (Planned, "plan_to_read"),
                (Reading, "reading"),
                (Completed, "completed"),
                (OnHold, "on_hold"),
                (Dropped, "dropped"),
            ],
            Self::Kitsu => &[
                (Planned, "planned"),
                (Reading, "current"),
                (Completed, "completed"),
                (OnHold, "on_hold"),
                (Dropped, "dropped"),
            ],
        }
    }

    pub fn status_of(self, name: &str) -> Option<Status> {
        self.statuses().iter().find(|(_, n)| *n == name).map(|s| s.0)
    }

    fn status_name(self, status: Status) -> Option<&'static str> {
        self.statuses().iter().find(|(s, _)| *s == status).map(|s| s.1)
    }

    /// `(website, API)`
    fn urls(self) -> (&'static str, &'static str) {
        match self {
            Self::Shikimori => ("https://shikimori.one", "https://shikimori.one/api"),
            Self::Anilist => ("https://anilist.co/api/v2", "https://graphql.anilist.co"),
            Self::Mal => ("https://myanimelist.net", "https://api.myanimelist.net/v2"),
            Self::Kitsu => ("https://kitsu.app", "https://kitsu.app/api/edge"),
        }
    }
}

/// Where tokens and client IDs are kept. Port of `ScrobblerStorage`.
pub trait Store: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: Option<&str>);
}

pub const CLIENT_ID: &str = "client_id";
pub const CLIENT_SECRET: &str = "client_secret";
const ACCESS_TOKEN: &str = "access_token";
const REFRESH_TOKEN: &str = "refresh_token";
const USER: &str = "user";
const SCORE_FORMAT: &str = "score_format";

/// Port of `ScrobblerUser`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub avatar: Option<String>,
}

/// A title on a service. Port of `ScrobblerManga` and `ScrobblerMangaInfo`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerManga {
    pub id: i64,
    pub name: String,
    pub alt_name: Option<String>,
    pub cover: Option<String>,
    pub url: String,
    pub is_best_match: bool,
}

pub struct Tracker {
    pub service: Service,
    store: Arc<dyn Store>,
    web: String,
    api: String,
    /// One refresh at a time: a refresh token works only once.
    refreshing: tokio::sync::Mutex<()>,
}

const PAGE_SIZE: usize = 10;
const JSON_API: &str = "application/vnd.api+json";
const ANILIST_ENTRY: &str = "id mediaId status notes score progress";

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

/// A number that some services send as text.
fn integer(value: &Value) -> Result<i64> {
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|f| f as i64))
        .or_else(|| value.as_str()?.parse().ok())
        .ok_or_else(|| Error::Answer("a number is missing".into()))
}

fn list(value: &Value) -> Result<&Vec<Value>> {
    value
        .as_array()
        .ok_or_else(|| Error::Answer("a list is missing".into()))
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Development aid: `RUSTATSU_TEST_SERVICES=http://127.0.0.1:9445` stands in for all services.
/// Release builds ignore it, because the server gets the user's logins.
pub fn test_server() -> Option<String> {
    if cfg!(debug_assertions) {
        std::env::var("RUSTATSU_TEST_SERVICES").ok()
    } else {
        None
    }
}

impl Tracker {
    pub fn new(service: Service, store: Arc<dyn Store>) -> Self {
        let (web, api) = service.urls();
        let test = test_server().map(|s| format!("{s}/{}", service.key()));
        Self {
            service,
            store,
            web: test.clone().unwrap_or_else(|| web.into()),
            api: test.unwrap_or_else(|| api.into()),
            refreshing: tokio::sync::Mutex::default(),
        }
    }

    fn setting(&self, key: &str) -> Option<String> {
        self.store.get(&format!("{}.{key}", self.service.key()))
    }

    fn set_setting(&self, key: &str, value: Option<&str>) {
        self.store.set(&format!("{}.{key}", self.service.key()), value);
    }

    // ---- login ----

    pub fn is_authorized(&self) -> bool {
        self.setting(ACCESS_TOKEN).is_some()
    }

    /// Page where the user allows access. `verifier` protects the returned code (PKCE, which
    /// only MyAnimeList uses, and only in its plain form).
    pub fn authorize_url(&self, redirect_uri: &str, state: &str, verifier: &str) -> Result<String> {
        let path = match self.service {
            Service::Kitsu => return Err(Error::Login("Kitsu uses a name and password")),
            Service::Mal => "/v1/oauth2/authorize",
            Service::Anilist | Service::Shikimori => "/oauth/authorize",
        };
        let client = self.setting(CLIENT_ID).ok_or(Error::NoClient)?;
        let mut url = Url::parse(&format!("{}{path}", self.web)).map_err(|e| Error::Answer(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("client_id", &client)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("state", state);
        if self.service == Service::Mal {
            url.query_pairs_mut()
                .append_pair("code_challenge", verifier)
                .append_pair("code_challenge_method", "plain");
        }
        Ok(url.into())
    }

    /// Finishes the login with the code from the redirect.
    pub async fn authorize(&self, code: &str, redirect_uri: &str, verifier: &str) -> Result<User> {
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect_uri),
            ("code", code),
        ];
        if self.service == Service::Mal {
            form.push(("code_verifier", verifier));
        }
        self.request_token(form).await?;
        self.load_user().await
    }

    /// Kitsu only: a name (or address) and password, which are not kept.
    pub async fn log_in(&self, name: &str, password: &str) -> Result<User> {
        if self.service != Service::Kitsu {
            return Err(Error::Login("This service logs in through its website"));
        }
        self.request_token(vec![
            ("grant_type", "password"),
            ("username", name),
            ("password", password),
        ])
        .await?;
        self.load_user().await
    }

    async fn request_token(&self, mut form: Vec<(&str, &str)>) -> Result<()> {
        let (id, secret) = (self.setting(CLIENT_ID), self.setting(CLIENT_SECRET));
        if self.service != Service::Kitsu {
            form.push(("client_id", id.as_deref().ok_or(Error::NoClient)?));
            // MyAnimeList gives no secret to apps that cannot hide one.
            if let Some(secret) = &secret {
                form.push(("client_secret", secret));
            }
        }
        let path = match self.service {
            Service::Mal => "/v1/oauth2/token",
            Service::Kitsu => "/api/oauth/token",
            Service::Anilist | Service::Shikimori => "/oauth/token",
        };
        let request = http_client().post(format!("{}{path}", self.web)).form(&form);
        let json = read(request.header("accept", "application/json").send().await?).await?;
        let access = text(&json["access_token"]).ok_or_else(|| Error::Answer("no token".into()))?;
        self.set_setting(ACCESS_TOKEN, Some(&access));
        if let Some(refresh) = text(&json["refresh_token"]) {
            self.set_setting(REFRESH_TOKEN, Some(&refresh));
        }
        Ok(())
    }

    /// Forgets the account. The client ID stays, and so do the links of the titles.
    pub fn log_out(&self) {
        for key in [ACCESS_TOKEN, REFRESH_TOKEN, USER, SCORE_FORMAT] {
            self.set_setting(key, None);
        }
    }

    pub fn cached_user(&self) -> Option<User> {
        serde_json::from_str(&self.setting(USER)?).ok()
    }

    pub async fn load_user(&self) -> Result<User> {
        let user = match self.service {
            Service::Anilist => {
                let query = "query { Viewer { id name avatar { medium } mediaListOptions { scoreFormat } } }";
                let json = &self.graphql(query).await?["Viewer"];
                let format = text(&json["mediaListOptions"]["scoreFormat"]);
                self.set_setting(SCORE_FORMAT, format.as_deref());
                User {
                    id: integer(&json["id"])?,
                    name: text(&json["name"]).unwrap_or_default(),
                    avatar: text(&json["avatar"]["medium"]),
                }
            }
            Service::Mal => {
                let json = self.get("/users/@me", &[]).await?;
                User {
                    id: integer(&json["id"])?,
                    name: text(&json["name"]).unwrap_or_default(),
                    avatar: text(&json["picture"]),
                }
            }
            Service::Shikimori => {
                let json = self.get("/users/whoami", &[]).await?;
                User {
                    id: integer(&json["id"])?,
                    name: text(&json["nickname"]).unwrap_or_default(),
                    avatar: text(&json["avatar"]),
                }
            }
            Service::Kitsu => {
                let json = &self.get("/users", &[("filter[self]", "true")]).await?["data"][0];
                User {
                    id: integer(&json["id"])?,
                    name: text(&json["attributes"]["name"]).unwrap_or_default(),
                    avatar: text(&json["attributes"]["avatar"]["small"]),
                }
            }
        };
        self.set_setting(USER, serde_json::to_string(&user).ok().as_deref());
        Ok(user)
    }

    async fn user(&self) -> Result<User> {
        match self.cached_user() {
            Some(user) => Ok(user),
            None => self.load_user().await,
        }
    }

    // ---- requests ----

    /// Sends a request with the token and renews an expired one once (`*Authenticator.kt`).
    async fn send(&self, request: RequestBuilder) -> Result<Value> {
        let token = self.setting(ACCESS_TOKEN).ok_or(Error::AuthRequired)?;
        let request = request.header(
            "accept",
            match self.service {
                Service::Kitsu => JSON_API,
                _ => "application/json",
            },
        );
        let again = request.try_clone();
        let response = request.bearer_auth(&token).send().await?;
        if response.status() != StatusCode::UNAUTHORIZED {
            return read(response).await;
        }
        let token = self.renew(&token).await?;
        let response = again
            .ok_or(Error::AuthRequired)?
            .bearer_auth(token)
            .send()
            .await?;
        if response.status() == StatusCode::UNAUTHORIZED {
            return Err(Error::AuthRequired);
        }
        read(response).await
    }

    async fn renew(&self, expired: &str) -> Result<String> {
        let _guard = self.refreshing.lock().await;
        let current = self.setting(ACCESS_TOKEN).ok_or(Error::AuthRequired)?;
        if current != expired {
            return Ok(current);
        }
        let refresh = self.setting(REFRESH_TOKEN).ok_or(Error::AuthRequired)?;
        // Upstream sends MyAnimeList an empty form here, which it always refuses.
        let form = vec![("grant_type", "refresh_token"), ("refresh_token", &*refresh)];
        match self.request_token(form).await {
            Ok(()) => self.setting(ACCESS_TOKEN).ok_or(Error::AuthRequired),
            Err(Error::Service(_)) => Err(Error::AuthRequired),
            Err(e) => Err(e),
        }
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        self.send(http_client().get(format!("{}{path}", self.api)).query(query))
            .await
    }

    async fn send_json(&self, method: Method, path: &str, body: &Value) -> Result<Value> {
        let kind = match self.service {
            Service::Kitsu => JSON_API,
            _ => "application/json",
        };
        let request = http_client().request(method, format!("{}{path}", self.api));
        self.send(request.header("content-type", kind).body(body.to_string()))
            .await
    }

    async fn graphql(&self, query: &str) -> Result<Value> {
        let mut json = self
            .send_json(Method::POST, "", &json!({ "query": query }))
            .await?;
        if let Some(message) = json["errors"][0]["message"].as_str() {
            return Err(Error::Service(format!("AniList answered: {message}")));
        }
        Ok(json["data"].take())
    }

    // ---- titles ----

    pub async fn search(&self, query: &str, offset: usize) -> Result<Vec<TrackerManga>> {
        match self.service {
            Service::Anilist => {
                // Quoted as JSON, which GraphQL strings are compatible with.
                let quoted = Value::from(query).to_string();
                let page = offset.div_ceil(PAGE_SIZE) + 1;
                let json = self
                    .graphql(&format!(
                        "query {{ Page(page: {page}, perPage: {PAGE_SIZE}) {{ media(type: MANGA, sort: SEARCH_MATCH, search: {quoted}) {{ id title {{ userPreferred native romaji english }} coverImage {{ medium }} siteUrl }} }} }}"
                    ))
                    .await?;
                let parse = |jo: &Value| {
                    let titles = jo["title"].as_object();
                    let mut titles = titles.into_iter().flatten().filter_map(|(_, t)| t.as_str());
                    Ok(TrackerManga {
                        id: integer(&jo["id"])?,
                        name: text(&jo["title"]["userPreferred"]).unwrap_or_default(),
                        alt_name: text(&jo["title"]["native"]),
                        cover: text(&jo["coverImage"]["medium"]),
                        url: text(&jo["siteUrl"]).unwrap_or_default(),
                        is_best_match: titles.any(|t| same(t, query)),
                    })
                };
                list(&json["Page"]["media"])?.iter().map(parse).collect()
            }
            Service::Mal => {
                // The API refuses more than 64 characters.
                let short: String = query.chars().take(64).collect();
                let offset = offset.to_string();
                let json = self
                    .get(
                        "/manga",
                        &[("offset", offset.as_str()), ("nsfw", "true"), ("q", &short)],
                    )
                    .await?;
                list(&json["data"])?
                    .iter()
                    .map(|jo| self.mal_manga(&jo["node"], query))
                    .collect()
            }
            Service::Shikimori => {
                let page = (offset / PAGE_SIZE + 1).to_string();
                let limit = PAGE_SIZE.to_string();
                let json = self
                    .get(
                        "/mangas",
                        &[
                            ("page", page.as_str()),
                            ("limit", &limit),
                            ("censored", "false"),
                            ("search", query),
                        ],
                    )
                    .await?;
                list(&json)?
                    .iter()
                    .skip(offset % PAGE_SIZE)
                    .map(|jo| self.shikimori_manga(jo, query))
                    .collect()
            }
            Service::Kitsu => {
                let offset = offset.to_string();
                let json = self
                    .get(
                        "/manga",
                        &[
                            ("page[limit]", "20"),
                            ("page[offset]", offset.as_str()),
                            ("filter[text]", query),
                        ],
                    )
                    .await?;
                list(&json["data"])?
                    .iter()
                    .map(|jo| self.kitsu_manga(jo, query))
                    .collect()
            }
        }
    }

    /// One title by its id. Port of `getMangaInfo`.
    pub async fn info(&self, id: i64) -> Result<TrackerManga> {
        match self.service {
            Service::Anilist => {
                let json = self
                    .graphql(&format!(
                        "query {{ Media(id: {id}) {{ id title {{ userPreferred native }} coverImage {{ medium }} siteUrl }} }}"
                    ))
                    .await?;
                let jo = &json["Media"];
                Ok(TrackerManga {
                    id: integer(&jo["id"])?,
                    name: text(&jo["title"]["userPreferred"]).unwrap_or_default(),
                    alt_name: text(&jo["title"]["native"]),
                    cover: text(&jo["coverImage"]["medium"]),
                    url: text(&jo["siteUrl"]).unwrap_or_default(),
                    is_best_match: false,
                })
            }
            Service::Mal => self.mal_manga(&self.get(&format!("/manga/{id}"), &[]).await?, ""),
            Service::Shikimori => self.shikimori_manga(&self.get(&format!("/mangas/{id}"), &[]).await?, ""),
            Service::Kitsu => self.kitsu_manga(&self.get(&format!("/manga/{id}"), &[]).await?["data"], ""),
        }
    }

    fn mal_manga(&self, jo: &Value, query: &str) -> Result<TrackerManga> {
        let id = integer(&jo["id"])?;
        let name = text(&jo["title"]).unwrap_or_default();
        Ok(TrackerManga {
            id,
            is_best_match: same(&name, query),
            name,
            alt_name: None,
            cover: text(&jo["main_picture"]["medium"]),
            url: format!("{}/manga/{id}", self.web),
        })
    }

    fn shikimori_manga(&self, jo: &Value, query: &str) -> Result<TrackerManga> {
        let name = text(&jo["name"]).unwrap_or_default();
        let alt_name = text(&jo["russian"]);
        let absolute = |path: String| match path.starts_with('/') {
            true => format!("{}{path}", self.web),
            false => path,
        };
        Ok(TrackerManga {
            id: integer(&jo["id"])?,
            is_best_match: same(&name, query) || alt_name.as_deref().is_some_and(|n| same(n, query)),
            name,
            alt_name,
            cover: text(&jo["image"]["preview"]).map(absolute),
            url: text(&jo["url"]).map(absolute).unwrap_or_default(),
        })
    }

    fn kitsu_manga(&self, jo: &Value, query: &str) -> Result<TrackerManga> {
        let attributes = &jo["attributes"];
        let titles = attributes["titles"].as_object();
        let titles: Vec<_> = titles
            .into_iter()
            .flatten()
            .filter_map(|(_, t)| text(t))
            .collect();
        let name = text(&attributes["canonicalTitle"]).or_else(|| titles.first().cloned());
        Ok(TrackerManga {
            id: integer(&jo["id"])?,
            is_best_match: titles.iter().chain(&name).any(|t| same(t, query)),
            alt_name: text(&Value::from(
                titles
                    .iter()
                    .filter(|t| Some(*t) != name.as_ref())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", "),
            )),
            name: name.unwrap_or_default(),
            cover: text(&attributes["posterImage"]["small"]),
            url: format!(
                "{}/manga/{}",
                self.web,
                attributes["slug"].as_str().unwrap_or_default()
            ),
        })
    }

    // ---- list entries ----

    /// Puts a title on the user's list and returns the link to store. Port of `createRate`.
    pub async fn link(&self, manga_id: i64, target_id: i64) -> Result<Scrobbling> {
        let json = match self.service {
            Service::Anilist => self.save_anilist(&format!("mediaId: {target_id}")).await?,
            Service::Mal => {
                let form = [("status", "reading"), ("score", "0")];
                self.put_mal(target_id, &form).await?
            }
            Service::Shikimori => {
                let user = self.user().await?.id;
                let rate = json!({ "target_id": target_id, "target_type": "Manga", "user_id": user });
                self.send_json(Method::POST, "/v2/user_rates", &json!({ "user_rate": rate }))
                    .await?
            }
            Service::Kitsu => self.link_kitsu(target_id).await?,
        };
        self.entry(&json, manga_id, target_id)
    }

    /// Reports the chapter being read.
    pub async fn set_chapter(&self, link: &Scrobbling, chapter: i32) -> Result<Scrobbling> {
        let id = link.id;
        let json = match self.service {
            Service::Anilist => {
                self.save_anilist(&format!("id: {id}, progress: {chapter}"))
                    .await?
            }
            Service::Mal => {
                self.put_mal(id, &[("num_chapters_read", &chapter.to_string())])
                    .await?
            }
            Service::Shikimori => self.patch_shikimori(id, json!({ "chapters": chapter })).await?,
            Service::Kitsu => self.patch_kitsu(id, json!({ "progress": chapter })).await?,
        };
        self.entry(&json, link.manga_id, link.target_id)
    }

    /// Changes status, score (`0.0..=1.0`) and note.
    pub async fn update(
        &self,
        link: &Scrobbling,
        rating: f32,
        status: Option<Status>,
        comment: Option<&str>,
    ) -> Result<Scrobbling> {
        let id = link.id;
        let status = status.and_then(|s| self.service.status_name(s));
        let rating = rating.clamp(0.0, 1.0);
        let json = match self.service {
            Service::Anilist => {
                let mut fields = format!("id: {id}, scoreRaw: {}", (rating * 100.0).round() as i32);
                if let Some(status) = status {
                    fields += &format!(", status: {status}");
                }
                if let Some(comment) = comment {
                    fields += &format!(", notes: {}", Value::from(comment));
                }
                self.save_anilist(&fields).await?
            }
            Service::Mal => {
                let score = ((rating * 10.0).round() as i32).to_string();
                let mut form = vec![("score", score.as_str()), ("comments", comment.unwrap_or(""))];
                // Upstream sends the word "null" for a status the service does not know.
                form.extend(status.map(|s| ("status", s)));
                self.put_mal(id, &form).await?
            }
            Service::Shikimori => {
                let mut rate = json!({ "score": ((rating * 10.0).round() as i32).to_string() });
                if let Some(comment) = comment {
                    rate["text"] = comment.into();
                }
                if let Some(status) = status {
                    rate["status"] = status.into();
                }
                self.patch_shikimori(id, rate).await?
            }
            Service::Kitsu => {
                let mut fields = json!({ "notes": comment });
                // Deviation: upstream turns "no score" into the lowest one.
                fields["ratingTwenty"] = match (rating * 20.0).round() as i32 {
                    0 => Value::Null,
                    score => score.clamp(2, 20).into(),
                };
                if let Some(status) = status {
                    fields["status"] = status.into();
                }
                self.patch_kitsu(id, fields).await?
            }
        };
        self.entry(&json, link.manga_id, link.target_id)
    }

    async fn save_anilist(&self, fields: &str) -> Result<Value> {
        let query = format!("mutation {{ SaveMediaListEntry({fields}) {{ {ANILIST_ENTRY} }} }}");
        Ok(self.graphql(&query).await?["SaveMediaListEntry"].take())
    }

    async fn put_mal(&self, id: i64, form: &[(&str, &str)]) -> Result<Value> {
        let url = format!("{}/manga/{id}/my_list_status", self.api);
        self.send(http_client().put(url).form(form)).await
    }

    async fn patch_shikimori(&self, id: i64, rate: Value) -> Result<Value> {
        let path = format!("/v2/user_rates/{id}");
        self.send_json(Method::PATCH, &path, &json!({ "user_rate": rate }))
            .await
    }

    async fn patch_kitsu(&self, id: i64, attributes: Value) -> Result<Value> {
        let body =
            json!({ "data": { "type": "libraryEntries", "id": id.to_string(), "attributes": attributes } });
        let path = format!("/library-entries/{id}?include=manga");
        Ok(self.send_json(Method::PATCH, &path, &body).await?["data"].take())
    }

    async fn link_kitsu(&self, target_id: i64) -> Result<Value> {
        let user = self.user().await?.id.to_string();
        let target = target_id.to_string();
        let query = [
            ("filter[manga_id]", target.as_str()),
            ("filter[userId]", &user),
            ("include", "manga"),
        ];
        let mut found = self.get("/library-entries", &query).await?;
        if found["data"][0].is_object() {
            return Ok(found["data"][0].take());
        }
        let body = json!({ "data": {
            "type": "libraryEntries",
            "attributes": { "status": "planned", "progress": 0 },
            "relationships": {
                "manga": { "data": { "type": "manga", "id": target } },
                "user": { "data": { "type": "users", "id": user } },
            },
        } });
        let path = "/library-entries?include=manga";
        Ok(self.send_json(Method::POST, path, &body).await?["data"].take())
    }

    /// Port of the four `saveRate`.
    fn entry(&self, json: &Value, manga_id: i64, target_id: i64) -> Result<Scrobbling> {
        let score = |value: &Value| {
            value
                .as_f64()
                .or_else(|| value.as_str()?.parse().ok())
                .unwrap_or(0.0) as f32
        };
        let chapter = |value: &Value| {
            integer(value)
                .ok()
                .and_then(|n| i32::try_from(n).ok())
                .unwrap_or(0)
        };
        let attributes = &json["attributes"];
        let (id, status, read, comment, rating) = match self.service {
            Service::Anilist => (
                integer(&json["id"])?,
                &json["status"],
                &json["progress"],
                &json["notes"],
                score(&json["score"]) / self.score_maximum(),
            ),
            Service::Mal => (
                target_id,
                &json["status"],
                &json["num_chapters_read"],
                &json["comments"],
                score(&json["score"]) / 10.0,
            ),
            Service::Shikimori => (
                integer(&json["id"])?,
                &json["status"],
                &json["chapters"],
                &json["text"],
                score(&json["score"]) / 10.0,
            ),
            Service::Kitsu => (
                integer(&json["id"])?,
                &attributes["status"],
                &attributes["progress"],
                &attributes["notes"],
                score(&attributes["ratingTwenty"]) / 20.0,
            ),
        };
        Ok(Scrobbling {
            scrobbler: self.service as i32,
            id,
            manga_id,
            target_id,
            status: text(status),
            chapter: chapter(read),
            comment: text(comment),
            rating: rating.clamp(0.0, 1.0),
        })
    }

    /// Port of `ScoreFormat`.
    fn score_maximum(&self) -> f32 {
        match self.setting(SCORE_FORMAT).as_deref() {
            Some("POINT_100") => 100.0,
            Some("POINT_5") => 5.0,
            Some("POINT_3") => 3.0,
            _ => 10.0,
        }
    }
}

async fn read(response: reqwest::Response) -> Result<Value> {
    let status = response.status();
    let body = response.text().await?;
    if !status.is_success() {
        return Err(Error::Service(error_message(status, &body)));
    }
    serde_json::from_str(&body).map_err(|_| Error::Answer("not the expected format".into()))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;
    use crate::testing::serve;

    #[derive(Default)]
    struct Memory(Mutex<HashMap<String, String>>);

    impl Store for Memory {
        fn get(&self, key: &str) -> Option<String> {
            self.0.lock().unwrap().get(key).cloned()
        }
        fn set(&self, key: &str, value: Option<&str>) {
            let mut map = self.0.lock().unwrap();
            match value {
                Some(value) => map.insert(key.into(), value.into()),
                None => map.remove(key),
            };
        }
    }

    type Log = Arc<Mutex<Vec<(String, String)>>>;

    async fn tracker(service: Service, answers: Vec<(u16, &'static str)>) -> (Tracker, Log) {
        let (base, log) = serve(answers).await;
        let store = Arc::new(Memory::default());
        store.set(&format!("{}.client_id", service.key()), Some("CID"));
        store.set(&format!("{}.access_token", service.key()), Some("OLD"));
        store.set(&format!("{}.refresh_token", service.key()), Some("R1"));
        let tracker = Tracker {
            web: base.clone(),
            api: base,
            ..Tracker::new(service, store)
        };
        (tracker, log)
    }

    #[test]
    fn numbers_match_kotatsu() {
        let ids: Vec<_> = Service::ALL.iter().map(|s| *s as i32).collect();
        assert_eq!(ids, [2, 3, 4, 1]);
        assert_eq!(Service::from_id(3), Some(Service::Mal));
        assert_eq!(Service::Anilist.status_of("PAUSED"), Some(OnHold));
        assert_eq!(Service::Mal.status_name(ReReading), None);
    }

    #[tokio::test]
    async fn logs_in_through_the_browser() {
        let (t, log) = tracker(
            Service::Mal,
            vec![
                (200, r#"{"access_token":"A","refresh_token":"R"}"#),
                (200, r#"{"id":7,"name":"me"}"#),
            ],
        )
        .await;
        let redirect = crate::oauth::redirect_uri(1);
        let url = t.authorize_url(&redirect, "st", "ver").unwrap();
        assert!(url.contains("client_id=CID&redirect_uri=http%3A%2F%2F127.0.0.1%3A1%2Fcallback"));
        assert!(url.contains("state=st&code_challenge=ver&code_challenge_method=plain"));
        let user = t.authorize("c0de", &redirect, "ver").await.unwrap();
        assert_eq!((user.id, user.name.as_str()), (7, "me"));
        assert_eq!(t.cached_user(), Some(user));
        {
            let log = log.lock().unwrap();
            assert!(log[0].1.contains("code=c0de&code_verifier=ver&client_id=CID"));
            assert!(!log[0].1.contains("client_secret"));
            assert!(log[1].0.contains("authorization: Bearer A"));
        }
        t.log_out();
        assert!(!t.is_authorized() && t.cached_user().is_none());
        assert!(t.authorize_url("x", "y", "z").is_ok());
    }

    #[tokio::test]
    async fn renews_expired_tokens_once() {
        let (t, log) = tracker(
            Service::Mal,
            vec![
                (401, "{}"),
                (200, r#"{"access_token":"NEW","refresh_token":"R2"}"#),
                (
                    200,
                    r#"{"status":"reading","num_chapters_read":12,"score":8,"comments":""}"#,
                ),
                (401, "{}"),
                (400, r#"{"error":"invalid_grant"}"#),
            ],
        )
        .await;
        let link = Scrobbling {
            scrobbler: 3,
            id: 2,
            manga_id: 1,
            target_id: 2,
            status: None,
            chapter: 11,
            comment: None,
            rating: 0.0,
        };
        let new = t.set_chapter(&link, 12).await.unwrap();
        assert_eq!((new.chapter, new.rating, new.id), (12, 0.8, 2));
        assert_eq!(new.comment, None);
        assert!(matches!(t.set_chapter(&link, 13).await, Err(Error::AuthRequired)));
        let log = log.lock().unwrap();
        assert!(log[0].0.starts_with("PUT /manga/2/my_list_status "));
        assert_eq!(log[0].1, "num_chapters_read=12");
        assert_eq!(
            log[1].1,
            "grant_type=refresh_token&refresh_token=R1&client_id=CID"
        );
        assert!(log[2].0.contains("Bearer NEW") && log[2].1 == log[0].1);
        assert!(log[4].1.contains("refresh_token=R2"));
    }

    #[tokio::test]
    async fn anilist() {
        let entry = r#"{"data":{"SaveMediaListEntry":{"id":5,"mediaId":30,"status":"CURRENT","notes":null,"score":85,"progress":3}}}"#;
        let (t, log) = tracker(
            Service::Anilist,
            vec![
                (200, r#"{"data":{"Viewer":{"id":1,"name":"me","avatar":{"medium":"a"},"mediaListOptions":{"scoreFormat":"POINT_100"}}}}"#),
                (200, r#"{"data":{"Page":{"media":[{"id":30,"title":{"userPreferred":"Berserk","native":"ベルセルク"},"coverImage":{"medium":"c"},"siteUrl":"u"}]}}}"#),
                (200, entry),
                (200, entry),
                (404, r#"{"errors":[{"message":"Not Found."}],"data":null}"#),
            ],
        )
        .await;
        t.load_user().await.unwrap();
        let found = t.search("say \"berserk\"\n", 0).await.unwrap();
        assert!(!found[0].is_best_match);
        assert_eq!(found[0].alt_name.as_deref(), Some("ベルセルク"));
        let link = t.link(9, 30).await.unwrap();
        assert_eq!((link.id, link.target_id, link.manga_id), (5, 30, 9));
        assert_eq!((link.rating, link.chapter), (0.85, 3));
        t.update(&link, 0.9, Some(ReReading), Some("a \"b\""))
            .await
            .unwrap();
        assert!(t.info(1).await.unwrap_err().to_string().contains("Not Found."));
        let log = log.lock().unwrap();
        assert!(
            log[1].1.contains(r#"search: \"say \\\"berserk\\\"\\n\""#),
            "{}",
            log[1].1
        );
        assert!(
            log[3]
                .1
                .contains(r#"id: 5, scoreRaw: 90, status: REPEATING, notes: \"a \\\"b\\\"\""#)
        );
    }

    #[tokio::test]
    async fn shikimori() {
        let rate = r#"{"id":70,"target_id":30,"status":"watching","chapters":4,"text":null,"score":7}"#;
        let (t, log) = tracker(
            Service::Shikimori,
            vec![
                (200, r#"[{"id":30,"name":"Berserk","russian":"Берсерк","image":{"preview":"/i.jpg"},"url":"/mangas/30"}]"#),
                (200, r#"{"id":1,"nickname":"me","avatar":null}"#),
                (201, rate),
                (200, rate),
            ],
        )
        .await;
        let found = t.search("берсерк", 0).await.unwrap();
        assert!(found[0].is_best_match);
        assert_eq!(found[0].url, format!("{}/mangas/30", t.web));
        let link = t.link(9, 30).await.unwrap();
        assert_eq!((link.id, link.rating, link.chapter), (70, 0.7, 4));
        t.update(&link, 0.8, Some(Reading), None).await.unwrap();
        let log = log.lock().unwrap();
        assert_eq!(
            log[2].1,
            r#"{"user_rate":{"target_id":30,"target_type":"Manga","user_id":1}}"#
        );
        assert!(log[3].0.starts_with("PATCH /v2/user_rates/70 "));
        assert_eq!(log[3].1, r#"{"user_rate":{"score":"8","status":"watching"}}"#);
    }

    #[tokio::test]
    async fn kitsu() {
        let entry = r#"{"data":{"id":"70","attributes":{"status":"current","progress":4,"notes":"n","ratingTwenty":15}}}"#;
        let (t, log) = tracker(
            Service::Kitsu,
            vec![
                (200, r#"{"access_token":"A","refresh_token":"R"}"#),
                (200, r#"{"data":[{"id":"1","attributes":{"name":"me","avatar":null}}]}"#),
                (200, r#"{"data":[{"id":"30","attributes":{"canonicalTitle":"Berserk","titles":{"en":"Berserk","ja_jp":"ベルセルク"},"slug":"berserk","posterImage":{"small":"s"}}}]}"#),
                (200, r#"{"data":[]}"#),
                (201, entry),
                (200, entry),
            ],
        )
        .await;
        assert_eq!(t.log_in("me", "pw").await.unwrap().id, 1);
        let found = t.search("berserk", 0).await.unwrap();
        assert!(found[0].is_best_match);
        assert_eq!(found[0].alt_name.as_deref(), Some("ベルセルク"));
        let link = t.link(9, 30).await.unwrap();
        assert_eq!((link.id, link.rating, link.target_id), (70, 0.75, 30));
        t.update(&link, 0.0, None, None).await.unwrap();
        let log = log.lock().unwrap();
        assert_eq!(log[0].1, "grant_type=password&username=me&password=pw");
        assert!(log[4].0.contains("content-type: application/vnd.api+json"));
        assert_eq!(
            log[5].1,
            r#"{"data":{"type":"libraryEntries","id":"70","attributes":{"notes":null,"ratingTwenty":null}}}"#
        );
    }
}
