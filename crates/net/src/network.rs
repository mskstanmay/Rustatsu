//! How the app reaches the internet: proxy and DNS over HTTPS. Port of `ProxyProvider` and
//! `DoHManager`.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::ClientBuilder;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{ACCEPT, CONTENT_TYPE};

use crate::{NetError, Result};

/// Deviation: without a proxy of its own the app uses the one set in the system, which
/// Android applies to every app by itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NetworkConfig {
    pub proxy: Option<ProxyConfig>,
    pub dns: DnsProvider,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyKind {
    Http,
    Socks,
}

#[derive(Clone, PartialEq)]
pub struct ProxyConfig {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    /// Name and password.
    pub login: Option<(String, String)>,
}

/// Keeps the password out of logs.
impl std::fmt::Debug for ProxyConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} proxy {}:{}", self.kind, self.host, self.port)
    }
}

impl ProxyConfig {
    /// Address without the login. `scheme` for a SOCKS proxy differs between programs.
    fn address(&self, socks: &str) -> Result<String> {
        let scheme = match self.kind {
            ProxyKind::Http => "http",
            ProxyKind::Socks => socks,
        };
        let host = match self.host.parse::<Ipv6Addr>() {
            Ok(ip) => format!("[{ip}]"),
            Err(_) => self.host.clone(),
        };
        let address = format!("{scheme}://{host}:{}", self.port);
        let valid = url::Url::parse(&address)
            .is_ok_and(|u| u.host_str().is_some_and(|h| !h.is_empty()) && matches!(u.path(), "" | "/"));
        // Only a host name belongs here, not `host/path` or `user@host`.
        if self.port == 0 || !valid || self.host.contains(['/', '@', '?', '#', ' ']) {
            return Err(NetError::Settings("Enter the proxy's address and port"));
        }
        Ok(address)
    }

    /// The proxy as the browser window wants it.
    pub fn browser_address(&self) -> Result<String> {
        self.address("socks5")
    }

    fn build(&self) -> Result<reqwest::Proxy> {
        // "h": the proxy looks up host names, as with OkHttp.
        let proxy = reqwest::Proxy::all(self.address("socks5h")?)?;
        Ok(match &self.login {
            Some((name, password)) => proxy.basic_auth(name, password),
            None => proxy,
        })
    }
}

/// Port of `DoHProvider`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DnsProvider {
    #[default]
    System,
    Google,
    Cloudflare,
    AdGuard,
    ZeroMs,
}

impl DnsProvider {
    /// By the names Kotatsu stores.
    pub fn from_name(name: &str) -> Self {
        match name {
            "GOOGLE" => Self::Google,
            "CLOUDFLARE" => Self::Cloudflare,
            "ADGUARD" => Self::AdGuard,
            "ZERO_MS" => Self::ZeroMs,
            _ => Self::System,
        }
    }

    /// Host, and its addresses so that finding it needs no other DNS server.
    fn server(self) -> Option<(&'static str, &'static [&'static str])> {
        Some(match self {
            Self::System => return None,
            Self::Google => (
                "dns.google",
                &[
                    "8.8.4.4",
                    "8.8.8.8",
                    "2001:4860:4860::8888",
                    "2001:4860:4860::8844",
                ],
            ),
            Self::Cloudflare => (
                "cloudflare-dns.com",
                &[
                    "162.159.36.1",
                    "162.159.46.1",
                    "1.1.1.1",
                    "1.0.0.1",
                    "162.159.132.53",
                    "2606:4700:4700::1111",
                    "2606:4700:4700::1001",
                    "2606:4700:4700::0064",
                    "2606:4700:4700::6400",
                ],
            ),
            Self::AdGuard => (
                "dns-unfiltered.adguard.com",
                &[
                    "94.140.14.140",
                    "94.140.14.141",
                    "2a10:50c0::1:ff",
                    "2a10:50c0::2:ff",
                ],
            ),
            Self::ZeroMs => ("v.recipes", &[]),
        })
    }
}

/// Where every client starts, so all of them trust the same websites.
///
/// Android: the app brings Mozilla's list of certificate authorities along. The list of old versions lacks some that
/// many websites use (Kotatsu adds those itself), and asking the system would need Java code of its own.
pub fn base_client_builder() -> ClientBuilder {
    let builder = reqwest::Client::builder();
    #[cfg(target_os = "android")]
    let builder = builder.tls_certs_only(
        webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .filter_map(|der| reqwest::Certificate::from_der(der).ok()),
    );
    builder
}

/// A client builder that follows `config`.
pub fn client_builder(config: &NetworkConfig) -> Result<ClientBuilder> {
    let mut builder = base_client_builder();
    if let Some(proxy) = &config.proxy {
        builder = builder.proxy(proxy.build()?);
    }
    if let Some((host, addresses)) = config.dns.server() {
        builder = builder.dns_resolver(DnsOverHttps::new(host, addresses)?);
    }
    Ok(builder)
}

struct DnsOverHttps(Arc<Lookup>);

struct Lookup {
    client: reqwest::Client,
    url: String,
    known: Mutex<HashMap<String, (Instant, Vec<IpAddr>)>>,
}

impl DnsOverHttps {
    fn new(host: &str, addresses: &[&str]) -> Result<Self> {
        let mut builder = base_client_builder().timeout(Duration::from_secs(8));
        let addresses: Vec<SocketAddr> = addresses
            .iter()
            .filter_map(|a| Some(SocketAddr::new(a.parse().ok()?, 443)))
            .collect();
        if !addresses.is_empty() {
            builder = builder.resolve_to_addrs(host, &addresses);
        }
        Ok(Self(Arc::new(Lookup {
            client: builder.build()?,
            url: format!("https://{host}/dns-query"),
            known: Mutex::default(),
        })))
    }
}

impl Resolve for DnsOverHttps {
    fn resolve(&self, name: Name) -> Resolving {
        let lookup = Arc::clone(&self.0);
        Box::pin(async move {
            let name = name.as_str();
            // Names without a dot, such as `localhost`, belong to this network.
            if name.contains('.')
                && let Some(found) = lookup.find(name).await
            {
                let addrs: Addrs = Box::new(found.into_iter().map(|ip| SocketAddr::new(ip, 0)));
                return Ok(addrs);
            }
            // Same fallback as upstream.
            let addrs: Vec<_> = tokio::net::lookup_host((name, 0)).await?.collect();
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

impl Lookup {
    async fn find(&self, name: &str) -> Option<Vec<IpAddr>> {
        if let Ok(known) = self.known.lock()
            && let Some((until, found)) = known.get(name)
            && *until > Instant::now()
        {
            return Some(found.clone());
        }
        let (v4, v6) = tokio::join!(self.ask(name, TYPE_A), self.ask(name, TYPE_AAAA));
        let mut found = Vec::new();
        let mut ttl = MAX_TTL;
        for (addresses, seconds) in [v4, v6].into_iter().flatten() {
            found.extend(addresses);
            ttl = ttl.min(seconds);
        }
        if found.is_empty() {
            return None;
        }
        if let Ok(mut known) = self.known.lock() {
            known.retain(|_, (until, _)| *until > Instant::now());
            let until = Instant::now() + Duration::from_secs(ttl.max(MIN_TTL).into());
            known.insert(name.to_owned(), (until, found.clone()));
        }
        Some(found)
    }

    async fn ask(&self, name: &str, kind: u16) -> Option<(Vec<IpAddr>, u32)> {
        const MIME: &str = "application/dns-message";
        let request = self
            .client
            .post(&self.url)
            .header(CONTENT_TYPE, MIME)
            .header(ACCEPT, MIME)
            .body(query(name, kind)?);
        match async { request.send().await?.error_for_status()?.bytes().await }.await {
            Ok(answer) => parse_answer(&answer, kind),
            Err(e) => {
                tracing::debug!("dns over https: {e}");
                None
            }
        }
    }
}

const TYPE_A: u16 = 1;
const TYPE_AAAA: u16 = 28;
const MIN_TTL: u32 = 60;
const MAX_TTL: u32 = 3600;

/// A DNS question (RFC 1035). The id is 0, as RFC 8484 asks for.
fn query(name: &str, kind: u16) -> Option<Vec<u8>> {
    let mut out = vec![0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in name.trim_end_matches('.').split('.') {
        out.push(u8::try_from(label.len()).ok().filter(|n| (1..64).contains(n))?);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend_from_slice(&[0, 1]);
    Some(out)
}

/// The addresses in an answer and how many seconds they may be kept.
fn parse_answer(data: &[u8], kind: u16) -> Option<(Vec<IpAddr>, u32)> {
    let short = |at: usize| Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?));
    // Names end with a zero byte or a two-byte pointer to an earlier one.
    let skip_name = |mut at: usize| loop {
        match *data.get(at)? {
            0 => return Some(at + 1),
            n if n >= 0xc0 => return Some(at + 2),
            n => at += usize::from(n) + 1,
        }
    };
    if data.get(3)? & 0x0f != 0 {
        return None;
    }
    let mut at = 12;
    for _ in 0..short(4)? {
        at = skip_name(at)? + 4;
    }
    let mut found = Vec::new();
    let mut ttl = u32::MAX;
    for _ in 0..short(6)? {
        at = skip_name(at)?;
        let record = short(at)?;
        let seconds = u32::from_be_bytes(data.get(at + 4..at + 8)?.try_into().ok()?);
        let length = usize::from(short(at + 8)?);
        let value = data.get(at + 10..at + 10 + length)?;
        at += 10 + length;
        if record != kind {
            continue; // The names an alias leads through.
        }
        if let Ok(v4) = <[u8; 4]>::try_from(value) {
            found.push(IpAddr::V4(Ipv4Addr::from(v4)));
        } else if let Ok(v6) = <[u8; 16]>::try_from(value) {
            found.push(IpAddr::V6(Ipv6Addr::from(v6)));
        }
        ttl = ttl.min(seconds);
    }
    Some((found, ttl))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxy(kind: ProxyKind, host: &str, port: u16) -> ProxyConfig {
        ProxyConfig {
            kind,
            host: host.into(),
            port,
            login: Some(("me".into(), "secret".into())),
        }
    }

    #[test]
    fn proxy_addresses() {
        let socks = proxy(ProxyKind::Socks, "10.0.0.1", 1080);
        assert_eq!(socks.browser_address().unwrap(), "socks5://10.0.0.1:1080");
        assert!(socks.build().is_ok());
        assert!(!format!("{socks:?}").contains("secret"));
        assert_eq!(
            proxy(ProxyKind::Http, "::1", 80).browser_address().unwrap(),
            "http://[::1]:80"
        );
        for (host, port) in [("", 80), ("host", 0), ("a/b", 80), ("me@host", 80), ("a b", 80)] {
            assert!(proxy(ProxyKind::Http, host, port).build().is_err(), "{host}");
        }
    }

    #[test]
    fn dns_messages() {
        let q = query("a.test", TYPE_A).unwrap();
        assert_eq!(&q[12..], b"\x01a\x04test\x00\x00\x01\x00\x01");
        assert!(query("a..test", TYPE_A).is_none());

        // The question, an alias and two addresses, with names pointing back.
        let mut answer = q.clone();
        answer[2] = 0x81;
        answer[7] = 3;
        answer.extend(b"\xc0\x0c\x00\x05\x00\x01\x00\x00\x00\x05\x00\x04\x01b\xc0\x0e");
        answer.extend(b"\x01b\xc0\x0e\x00\x01\x00\x01\x00\x00\x01\x2c\x00\x04\x01\x02\x03\x04");
        answer.extend(b"\xc0\x0c\x00\x01\x00\x01\x00\x00\x00\x78\x00\x04\x05\x06\x07\x08");
        let (found, ttl) = parse_answer(&answer, TYPE_A).unwrap();
        assert_eq!(
            found,
            ["1.2.3.4".parse::<IpAddr>().unwrap(), "5.6.7.8".parse().unwrap()]
        );
        assert_eq!(ttl, 120);
        assert!(parse_answer(&answer, TYPE_AAAA).unwrap().0.is_empty());
        // Cut short, or an error code.
        assert!(parse_answer(&answer[..answer.len() - 2], TYPE_A).is_none());
        answer[3] = 3;
        assert!(parse_answer(&answer, TYPE_A).is_none());
    }

    /// The whole way through a proxy, which only sees the requests meant for it.
    #[tokio::test]
    async fn requests_go_through_the_proxy() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = vec![0; 4096];
            let n = socket.read(&mut buffer).await.unwrap();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nhi")
                .await
                .unwrap();
            String::from_utf8_lossy(&buffer[..n]).into_owned()
        });
        let http = crate::HttpClient::new().unwrap();
        http.configure(&NetworkConfig {
            proxy: Some(proxy(ProxyKind::Http, "127.0.0.1", port)),
            dns: DnsProvider::System,
        })
        .unwrap();
        let web = http.web_client(crate::RequestDefaults::default());
        let response = web.get("http://site.test/page").await.unwrap();
        assert_eq!(response.body, b"hi");
        let request = server.await.unwrap();
        assert!(request.starts_with("GET http://site.test/page "), "{request}");
        assert!(request.to_lowercase().contains("proxy-authorization: basic "));
    }
}
