//! Proxy, DNS over HTTPS and image proxy settings. Port of `ProxySettingsFragment` and the
//! `imageproxy` package.

use std::collections::HashSet;
use std::sync::Mutex;

use rustatsu_net::{DnsProvider, NetworkConfig, ProxyConfig, ProxyKind, RequestDefaults, client_builder};
use rustatsu_parsers::PageImage;
use rustatsu_storage::Storage;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::CmdResult;
use crate::state::AppState;

const PROXY_TYPE: &str = "proxy_type";
const PROXY_ADDRESS: &str = "proxy_address";
const PROXY_PORT: &str = "proxy_port";
const PROXY_LOGIN: &str = "proxy_login";
/// Secret: never sent to the UI and not in `UI_SETTINGS`.
const PROXY_PASSWORD: &str = "proxy_password";
const DNS: &str = "doh";
/// `WSRV` or `ZERO_MS`; pages and covers load through that service.
pub const IMAGE_PROXY: &str = "images_proxy";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkSettings {
    /// `HTTP`, `SOCKS` or empty.
    proxy: String,
    address: String,
    port: String,
    login: String,
    /// `None` when read, or to keep the stored one.
    password: Option<String>,
    #[serde(default)]
    has_password: bool,
    dns: String,
}

impl NetworkSettings {
    fn load(db: &Storage) -> rustatsu_storage::Result<Self> {
        let get = |key| Ok::<_, rustatsu_storage::Error>(db.app_setting(key)?.unwrap_or_default());
        Ok(Self {
            proxy: get(PROXY_TYPE)?,
            address: get(PROXY_ADDRESS)?,
            port: get(PROXY_PORT)?,
            login: get(PROXY_LOGIN)?,
            password: None,
            has_password: !get(PROXY_PASSWORD)?.is_empty(),
            dns: get(DNS)?,
        })
    }

    fn config(&self, password: String) -> NetworkConfig {
        let kind = match self.proxy.as_str() {
            "HTTP" => Some(ProxyKind::Http),
            "SOCKS" => Some(ProxyKind::Socks),
            _ => None,
        };
        NetworkConfig {
            proxy: kind.map(|kind| ProxyConfig {
                kind,
                host: self.address.trim().to_owned(),
                port: self.port.trim().parse().unwrap_or(0),
                login: (!self.login.is_empty()).then(|| (self.login.clone(), password)),
            }),
            dns: DnsProvider::from_name(&self.dns),
        }
    }
}

pub fn stored_config(db: &Storage) -> rustatsu_storage::Result<NetworkConfig> {
    let password = db.app_setting(PROXY_PASSWORD)?.unwrap_or_default();
    Ok(NetworkSettings::load(db)?.config(password))
}

/// Makes every request of the app follow `config`.
pub fn apply(http: &rustatsu_net::HttpClient, config: &NetworkConfig) -> CmdResult<()> {
    let services = client_builder(config).map_err(|e| e.to_string())?;
    http.configure(config).map_err(|e| e.to_string())?;
    Ok(rustatsu_services::configure(services)?)
}

#[tauri::command(async)]
pub fn network_settings(state: State<'_, AppState>) -> CmdResult<NetworkSettings> {
    state.db(|db| NetworkSettings::load(db))
}

/// Stores and applies the settings. Settings that cannot work are refused, so requests never
/// silently go around the proxy.
#[tauri::command(async)]
pub fn set_network_settings(state: State<'_, AppState>, settings: NetworkSettings) -> CmdResult<()> {
    let stored = state.db(|db| db.app_setting(PROXY_PASSWORD))?;
    let password = match (&settings.password, settings.login.is_empty()) {
        (_, true) => None,
        (Some(new), _) => Some(new.clone()),
        (None, _) => stored,
    };
    let config = settings.config(password.clone().unwrap_or_default());
    apply(&state.ctx.http, &config)?;
    state.db(|db| {
        db.transaction(|db| {
            for (key, value) in [
                (PROXY_TYPE, &settings.proxy),
                (PROXY_ADDRESS, &settings.address),
                (PROXY_PORT, &settings.port),
                (PROXY_LOGIN, &settings.login),
                (DNS, &settings.dns),
            ] {
                let value = value.trim();
                db.set_app_setting(key, (!value.is_empty()).then_some(value))?;
            }
            let password = password.as_deref().filter(|p| !p.is_empty());
            db.set_app_setting(PROXY_PASSWORD, password)
        })
    })
}

/// Loads the page upstream uses to test a proxy.
#[tauri::command]
pub async fn test_connection(state: State<'_, AppState>) -> CmdResult<()> {
    let web = state.ctx.http.web_client(RequestDefaults {
        fallback_user_agent: Some(state.ctx.default_user_agent.clone()),
        ..Default::default()
    });
    web.get("http://neverssl.com").await.map_err(|e| e.to_string())?;
    Ok(())
}

/// Services and the hosts they cannot load from. Port of `BaseImageProxyInterceptor`.
#[derive(Default)]
pub struct ImageProxy(Mutex<HashSet<(String, String)>>);

fn proxied_url(service: &str, url: &url::Url) -> Option<String> {
    match service {
        "WSRV" => {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("url", url.as_str())
                .finish();
            Some(format!("https://wsrv.nl/?{query}&we"))
        }
        "ZERO_MS" => Some(format!("https://v.recipes/i/{url}")),
        _ => None,
    }
}

impl ImageProxy {
    /// The image as the chosen service sends it, `None` to load it from the website.
    pub async fn load(&self, state: &AppState, url: &str) -> Option<PageImage> {
        let service = state.db(|db| db.app_setting(IMAGE_PROXY)).ok()??;
        // A fragment tells the parser how to put a shuffled page together again.
        let url = url::Url::parse(url).ok().filter(|u| u.fragment().is_none())?;
        let pair = (service, url.host_str()?.to_owned());
        if self.0.lock().is_ok_and(|failed| failed.contains(&pair)) {
            return None;
        }
        match crate::images::load_plain(state, &proxied_url(&pair.0, &url)?).await {
            Ok(image) if image.mime.starts_with("image/") => return Some(image),
            Ok(image) => tracing::debug!(mime = %image.mime, "image proxy sent no image"),
            Err(e) => tracing::debug!("image proxy: {e}"),
        }
        if let Ok(mut failed) = self.0.lock() {
            failed.insert(pair);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_become_a_config() {
        let mut settings = NetworkSettings {
            proxy: "SOCKS".into(),
            address: " 10.0.0.1 ".into(),
            port: "1080".into(),
            login: "me".into(),
            password: None,
            has_password: false,
            dns: "GOOGLE".into(),
        };
        let config = settings.config("pw".into());
        let proxy = config.proxy.unwrap();
        assert_eq!((proxy.host.as_str(), proxy.port), ("10.0.0.1", 1080));
        assert_eq!(proxy.login, Some(("me".into(), "pw".into())));
        assert_eq!(config.dns, DnsProvider::Google);
        settings.proxy.clear();
        assert_eq!(settings.config(String::new()).proxy, None);
        // A broken port must not be taken for "no proxy".
        settings.proxy = "HTTP".into();
        settings.port = "x".into();
        assert!(client_builder(&settings.config(String::new())).is_err());
    }

    #[test]
    fn image_proxy_addresses() {
        let url = url::Url::parse("https://a.test/x.jpg?a=1&b=2").unwrap();
        assert_eq!(
            proxied_url("WSRV", &url).unwrap(),
            "https://wsrv.nl/?url=https%3A%2F%2Fa.test%2Fx.jpg%3Fa%3D1%26b%3D2&we"
        );
        assert_eq!(
            proxied_url("ZERO_MS", &url).unwrap(),
            "https://v.recipes/i/https://a.test/x.jpg?a=1&b=2"
        );
        assert_eq!(proxied_url("", &url), None);
    }
}
