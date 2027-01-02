// SPDX-License-Identifier: AGPL-3.0-only

//! Outgoing HTTP that cannot be pointed at internal networks.
//!
//! Anyone can ask the directory to fetch from a server name, so every request
//! goes only to public unicast addresses:
//!
//! - host names are resolved by our own resolver, which drops every address
//!   that is not public; with none left the request fails before connecting.
//!   The connection then goes to an address we checked, so a second DNS
//!   answer cannot swap in a private one;
//! - the one exception is the server on the same machine, which the configuration
//!   names together with the way to it ([`ConnectTo::Configured`]);
//! - IP literals in URLs are checked before the request;
//! - redirects are off for listing fetches. The well-known lookup follows a
//!   few, and every hop is checked the same way;
//! - no proxy is used, since a proxy would resolve names itself;
//! - connect and total timeouts, and a size limit on every response body.

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use reqwest::{StatusCode, redirect};
use url::Url;

use crate::config::FetchConfig;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Whether an address is a public unicast address. Everything in the IANA
/// special-purpose registries that is not globally reachable is excluded,
/// and so are the IPv6 forms that embed an IPv4 address unless that address
/// is public.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0                                  // "this network"
        || a == 10                            // private
        || (a == 100 && (64..=127).contains(&b)) // shared address space (CGNAT)
        || a == 127                           // loopback
        || (a == 169 && b == 254)             // link local
        || (a == 172 && (16..=31).contains(&b)) // private
        || (a == 192 && b == 0 && c == 0)     // IETF protocol assignments
        || (a == 192 && b == 0 && c == 2)     // documentation
        || (a == 192 && b == 88 && c == 99)   // 6to4 relay anycast
        || (a == 192 && b == 168)             // private
        || (a == 198 && (18..=19).contains(&b)) // benchmarking
        || (a == 198 && b == 51 && c == 100)  // documentation
        || (a == 203 && b == 0 && c == 113)   // documentation
        || a >= 224) // multicast, reserved, broadcast
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let s = ip.segments();
    // NAT64 well-known prefix 64:ff9b::/96 carries an IPv4 address.
    if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0, 0, 0, 0] {
        let v4 = Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8);
        return is_public_v4(v4);
    }
    // Only global unicast 2000::/3 can be public.
    if s[0] & 0xe000 != 0x2000 {
        return false;
    }
    !((s[0] == 0x2001 && s[1] < 0x0200)    // IETF protocol assignments, Teredo, ORCHID ...
        || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
        || s[0] == 0x2002                    // 6to4
        || (s[0] == 0x3fff && s[1] < 0x1000)) // documentation (3fff::/20)
}

/// DNS lookups the directory needs. Tests replace it with a fixed table.
pub trait Dns: Send + Sync + 'static {
    fn lookup_ip<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Result<Vec<IpAddr>, DnsError>>;
    fn lookup_srv<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<Vec<SrvRecord>, DnsError>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SrvRecord {
    pub priority: u16,
    pub weight: u16,
    pub port: u16,
    pub target: String,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum DnsError {
    #[error("no such name")]
    NotFound,
    #[error("DNS lookup failed: {0}")]
    Failed(String),
}

/// DNS through hickory with the system configuration.
pub struct HickoryDns(hickory_resolver::TokioResolver);

impl HickoryDns {
    pub fn from_system() -> Result<Self, DnsError> {
        let builder = hickory_resolver::TokioResolver::builder_tokio()
            .map_err(|e| DnsError::Failed(e.to_string()))?;
        let resolver = builder
            .build()
            .map_err(|e| DnsError::Failed(e.to_string()))?;
        Ok(HickoryDns(resolver))
    }
}

fn map_net_error(e: hickory_resolver::net::NetError) -> DnsError {
    if e.is_no_records_found() || e.is_nx_domain() {
        DnsError::NotFound
    } else {
        DnsError::Failed(e.to_string())
    }
}

impl Dns for HickoryDns {
    fn lookup_ip<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Result<Vec<IpAddr>, DnsError>> {
        Box::pin(async move {
            let found = self.0.lookup_ip(host).await.map_err(map_net_error)?;
            Ok(found.iter().collect())
        })
    }

    fn lookup_srv<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<Vec<SrvRecord>, DnsError>> {
        Box::pin(async move {
            let found = self.0.srv_lookup(name).await.map_err(map_net_error)?;
            let mut out = Vec::new();
            for record in found.answers() {
                if let hickory_resolver::proto::rr::RData::SRV(srv) = &record.data {
                    let target = srv.target.to_ascii();
                    out.push(SrvRecord {
                        priority: srv.priority,
                        weight: srv.weight,
                        port: srv.port,
                        target: target.trim_end_matches('.').to_owned(),
                    });
                }
            }
            Ok(out)
        })
    }
}

/// Addresses to connect to instead of those of the URL's host. TLS and the Host header
/// keep the name of the URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectTo {
    /// The target of an SRV record: DNS says so, hence only its public addresses count.
    Found(Vec<IpAddr>),
    /// The way to the server on the same machine, from the configuration: any address.
    Configured(Vec<IpAddr>),
}

/// The resolver handed to reqwest: resolves through [`Dns`] and drops every
/// address that is not public, unless private addresses are allowed.
struct PublicResolver {
    dns: Arc<dyn Dns>,
    allow_private: bool,
}

impl reqwest::dns::Resolve for PublicResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let dns = Arc::clone(&self.dns);
        let allow_private = self.allow_private;
        let host = name.as_str().to_owned();
        Box::pin(async move {
            type BoxError = Box<dyn std::error::Error + Send + Sync>;
            let ips = dns
                .lookup_ip(&host)
                .await
                .map_err(|e| Box::new(e) as BoxError)?;
            let addrs: Vec<SocketAddr> = ips
                .into_iter()
                .filter(|ip| allow_private || is_public_ip(*ip))
                .map(|ip| SocketAddr::new(ip, 0))
                .collect();
            if addrs.is_empty() {
                return Err(Box::new(FetchError::NotPublic) as BoxError);
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Why a fetch failed. Everything except `Status` means the server could not
/// be reached or did not answer sensibly.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("the address is not public")]
    NotPublic,
    #[error("the request timed out")]
    Timeout,
    #[error("connection failed")]
    Connect,
    #[error("the response is larger than allowed")]
    TooLarge,
    #[error("redirects are not followed here")]
    Redirect,
    #[error("request failed: {0}")]
    Other(String),
}

/// A response with its body read.
#[derive(Debug)]
pub struct Fetched {
    pub status: StatusCode,
    pub body: Bytes,
}

/// HTTP client of the directory.
#[derive(Clone)]
pub struct HttpFetcher {
    dns: Arc<dyn Dns>,
    allow_private: bool,
    connect_timeout: Duration,
    timeout: Duration,
    max_bytes: usize,
    no_redirects: reqwest::Client,
    few_redirects: reqwest::Client,
}

/// Redirects that the well-known lookup follows.
const MAX_REDIRECTS: usize = 5;

/// Redirect policy of the well-known lookup: at most [`MAX_REDIRECTS`], never to an
/// IP literal that is not public (host names go through the resolver).
fn checked_redirects(allow_private: bool) -> redirect::Policy {
    redirect::Policy::custom(move |attempt| {
        // The first of them is the URL that was asked for.
        if attempt.previous().len() > MAX_REDIRECTS {
            return attempt.error(FetchError::Redirect);
        }
        if !allow_private && url_host_is_non_public_ip(attempt.url()) {
            return attempt.error(FetchError::NotPublic);
        }
        attempt.follow()
    })
}

fn url_host_is_non_public_ip(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(ip)) => !is_public_ip(IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => !is_public_ip(IpAddr::V6(ip)),
        _ => false,
    }
}

impl HttpFetcher {
    pub fn new(config: &FetchConfig, dns: Arc<dyn Dns>) -> Result<Self, FetchError> {
        let connect_timeout = Duration::from_millis(config.connect_timeout_ms);
        let timeout = Duration::from_millis(config.timeout_ms);
        let allow_private = config.allow_private_addresses;
        let no_redirects = Self::builder(
            &dns,
            allow_private,
            connect_timeout,
            timeout,
            redirect::Policy::none(),
        )
        .build()
        .map_err(|e| FetchError::Other(e.to_string()))?;
        let few_redirects = Self::builder(
            &dns,
            allow_private,
            connect_timeout,
            timeout,
            checked_redirects(allow_private),
        )
        .build()
        .map_err(|e| FetchError::Other(e.to_string()))?;
        Ok(HttpFetcher {
            dns,
            allow_private,
            connect_timeout,
            timeout,
            max_bytes: config.max_response_bytes,
            no_redirects,
            few_redirects,
        })
    }

    fn builder(
        dns: &Arc<dyn Dns>,
        allow_private: bool,
        connect_timeout: Duration,
        timeout: Duration,
        policy: redirect::Policy,
    ) -> reqwest::ClientBuilder {
        reqwest::Client::builder()
            .no_proxy()
            .http1_only()
            .connect_timeout(connect_timeout)
            .timeout(timeout)
            .redirect(policy)
            .user_agent(concat!("usir-directory/", env!("CARGO_PKG_VERSION")))
            .dns_resolver(PublicResolver {
                dns: Arc::clone(dns),
                allow_private,
            })
    }

    pub fn dns(&self) -> &Arc<dyn Dns> {
        &self.dns
    }

    /// GET without following redirects. With `connect_to`, the connection for
    /// the URL's host goes there instead, while TLS and Host use the server name.
    pub async fn get(
        &self,
        url: &Url,
        connect_to: Option<&ConnectTo>,
    ) -> Result<Fetched, FetchError> {
        let client = self.client_for(url, connect_to)?;
        self.send(client.get(url.clone()), self.max_bytes).await
    }

    /// POST of a JSON body, like [`HttpFetcher::get`] without following
    /// redirects, reading at most `max_bytes` of the answer. Secrets go in the
    /// body, never in the URL.
    pub async fn post_json(
        &self,
        url: &Url,
        connect_to: Option<&ConnectTo>,
        body: Vec<u8>,
        max_bytes: usize,
    ) -> Result<Fetched, FetchError> {
        let client = self.client_for(url, connect_to)?;
        let request = client
            .post(url.clone())
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body);
        self.send(request, max_bytes).await
    }

    /// The client that does not follow redirects, for `url` and where to connect to if
    /// that is not its host.
    fn client_for(
        &self,
        url: &Url,
        connect_to: Option<&ConnectTo>,
    ) -> Result<reqwest::Client, FetchError> {
        self.check_url(url)?;
        let ips: Vec<IpAddr> = match connect_to {
            None => return Ok(self.no_redirects.clone()),
            Some(ConnectTo::Found(ips)) => ips
                .iter()
                .copied()
                .filter(|ip| self.allow_private || is_public_ip(*ip))
                .collect(),
            Some(ConnectTo::Configured(ips)) => ips.clone(),
        };
        if ips.is_empty() {
            return Err(FetchError::NotPublic);
        }
        let addrs: Vec<SocketAddr> = ips.iter().map(|ip| SocketAddr::new(*ip, 0)).collect();
        let host = url
            .host_str()
            .ok_or(FetchError::Other("URL without host".into()))?;
        Self::builder(
            &self.dns,
            self.allow_private,
            self.connect_timeout,
            self.timeout,
            redirect::Policy::none(),
        )
        .resolve_to_addrs(host, &addrs)
        .build()
        .map_err(|e| FetchError::Other(e.to_string()))
    }

    /// GET that follows up to five checked redirects (the well-known lookup).
    pub async fn get_following_redirects(&self, url: &Url) -> Result<Fetched, FetchError> {
        self.check_url(url)?;
        self.send(self.few_redirects.get(url.clone()), self.max_bytes)
            .await
    }

    fn check_url(&self, url: &Url) -> Result<(), FetchError> {
        if !matches!(url.scheme(), "https" | "http") {
            return Err(FetchError::Other("unsupported scheme".into()));
        }
        if !self.allow_private && url_host_is_non_public_ip(url) {
            return Err(FetchError::NotPublic);
        }
        Ok(())
    }

    async fn send(
        &self,
        request: reqwest::RequestBuilder,
        max_bytes: usize,
    ) -> Result<Fetched, FetchError> {
        let mut response = request
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(classify)?;
        let status = response.status();
        if status.is_redirection() {
            return Err(FetchError::Redirect);
        }
        if response
            .content_length()
            .is_some_and(|len| len > max_bytes as u64)
        {
            return Err(FetchError::TooLarge);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(classify)? {
            if body.len() + chunk.len() > max_bytes {
                return Err(FetchError::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Fetched {
            status,
            body: Bytes::from(body),
        })
    }
}

fn classify(e: reqwest::Error) -> FetchError {
    // A resolver or redirect error of ours is wrapped inside reqwest's.
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(&e);
    while let Some(err) = source {
        if let Some(own) = err.downcast_ref::<FetchError>() {
            return match own {
                FetchError::NotPublic => FetchError::NotPublic,
                FetchError::Redirect => FetchError::Redirect,
                other => FetchError::Other(other.to_string()),
            };
        }
        source = err.source();
    }
    if e.is_timeout() {
        FetchError::Timeout
    } else if e.is_connect() {
        FetchError::Connect
    } else {
        FetchError::Other(e.to_string())
    }
}

/// A fixed DNS table for tests and the development environment.
#[derive(Debug, Default, Clone)]
pub struct StaticDns {
    pub hosts: std::collections::HashMap<String, Vec<IpAddr>>,
    pub srv: std::collections::HashMap<String, Vec<SrvRecord>>,
}

impl Dns for StaticDns {
    fn lookup_ip<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Result<Vec<IpAddr>, DnsError>> {
        let found = self.hosts.get(&host.to_ascii_lowercase()).cloned();
        Box::pin(async move { found.ok_or(DnsError::NotFound) })
    }

    fn lookup_srv<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<Vec<SrvRecord>, DnsError>> {
        let found = self.srv.get(&name.to_ascii_lowercase()).cloned();
        Box::pin(async move { found.ok_or(DnsError::NotFound) })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::Router;
    use axum::extract::{Path, State};
    use axum::http::header::LOCATION;
    use axum::response::IntoResponse;
    use axum::routing::get;
    use reqwest::dns::Resolve;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().expect("ip")
    }

    fn fetcher_with(allow_private_addresses: bool, dns: Arc<dyn Dns>) -> HttpFetcher {
        let config = FetchConfig {
            allow_private_addresses,
            ..FetchConfig::default()
        };
        HttpFetcher::new(&config, dns).expect("fetcher")
    }

    fn fetcher(allow_private_addresses: bool) -> HttpFetcher {
        let mut dns = StaticDns::default();
        dns.hosts
            .insert("inside.usir.test".into(), vec![ip("127.0.0.1")]);
        fetcher_with(allow_private_addresses, Arc::new(dns))
    }

    /// DNS that answers the same question differently each time, as it does for somebody
    /// who wants a name to pass a check first and to lead inside afterwards.
    #[derive(Default)]
    struct TurningDns {
        answers: Mutex<VecDeque<IpAddr>>,
    }

    impl TurningDns {
        fn with(answers: &[&str]) -> Arc<Self> {
            Arc::new(TurningDns {
                answers: Mutex::new(answers.iter().map(|s| ip(s)).collect()),
            })
        }

        /// The answers that nobody has asked for yet.
        fn left(&self) -> usize {
            self.answers.lock().expect("answers").len()
        }
    }

    impl Dns for TurningDns {
        fn lookup_ip<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<IpAddr>, DnsError>> {
            let next = self.answers.lock().expect("answers").pop_front();
            Box::pin(async move { next.map(|ip| vec![ip]).ok_or(DnsError::NotFound) })
        }

        fn lookup_srv<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<SrvRecord>, DnsError>> {
            Box::pin(async { Err(DnsError::NotFound) })
        }
    }

    /// A server on this machine. `/left/{n}` leads to its `/end` in `n` redirects and
    /// `/to/{host}/{n}` to that name's in `n`; `/end` answers, and counts who asks.
    async fn redirecting() -> (SocketAddr, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let asked = Arc::new(AtomicUsize::new(0));
        let to = |url: String| (StatusCode::FOUND, [(LOCATION, url)]).into_response();
        let app = Router::new()
            .route(
                "/left/{n}",
                get(move |Path(n): Path<usize>| async move {
                    match n {
                        0 => "end".into_response(),
                        1 => to("/end".into()),
                        n => to(format!("/left/{}", n - 1)),
                    }
                }),
            )
            .route(
                "/to/{host}/{n}",
                get(move |Path((host, n)): Path<(String, usize)>| async move {
                    match n {
                        1 => to(format!("http://{host}:{}/end", addr.port())),
                        n => to(format!("/to/{host}/{}", n - 1)),
                    }
                }),
            )
            .route(
                "/end",
                get(|State(asked): State<Arc<AtomicUsize>>| async move {
                    asked.fetch_add(1, Ordering::SeqCst);
                    "end"
                }),
            )
            .with_state(Arc::clone(&asked));
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (addr, asked)
    }

    #[tokio::test]
    async fn the_well_known_lookup_follows_five_redirects() {
        let (addr, asked) = redirecting().await;
        let get = async |redirects: usize| {
            let url = Url::parse(&format!("http://{addr}/left/{redirects}")).expect("url");
            fetcher(true).get_following_redirects(&url).await
        };
        assert_eq!(get(5).await.expect("followed").body, "end");
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert!(matches!(get(6).await, Err(FetchError::Redirect)));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    /// Answers one request with so many bytes: in one piece whose length is said first, or in
    /// pieces, as many as it takes, without saying how much there will be.
    async fn answering(bytes: usize, in_pieces: bool) -> Url {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let (mut peer, _) = listener.accept().await.expect("peer");
            let mut request = [0; 1024];
            let _ = peer.read(&mut request).await;
            let head = if in_pieces {
                "transfer-encoding: chunked".into()
            } else {
                format!("content-length: {bytes}")
            };
            let _ = peer
                .write_all(format!("HTTP/1.1 200 OK\r\n{head}\r\n\r\n").as_bytes())
                .await;
            let mut left = bytes;
            while left > 0 {
                let piece = if in_pieces { left.min(400) } else { left };
                left -= piece;
                let text = "x".repeat(piece);
                let sent = if in_pieces {
                    format!("{piece:x}\r\n{text}\r\n")
                } else {
                    text
                };
                // Nobody reads any more.
                if peer.write_all(sent.as_bytes()).await.is_err() {
                    return;
                }
            }
            if in_pieces {
                let _ = peer.write_all(b"0\r\n\r\n").await;
            }
        });
        Url::parse(&format!("http://{addr}/")).expect("url")
    }

    #[tokio::test]
    async fn an_answer_is_read_up_to_the_limit() {
        let config = FetchConfig {
            allow_private_addresses: true,
            max_response_bytes: 1_000,
            ..FetchConfig::default()
        };
        let fetcher = HttpFetcher::new(&config, Arc::new(StaticDns::default())).expect("fetcher");
        for in_pieces in [false, true] {
            for bytes in [999, 1_000] {
                let url = answering(bytes, in_pieces).await;
                let read = fetcher.get(&url, None).await.expect("small enough");
                assert_eq!(read.body.len(), bytes, "{in_pieces}");
            }
            for bytes in [1_001, 1 << 20] {
                let url = answering(bytes, in_pieces).await;
                let refused = fetcher.get(&url, None).await;
                assert!(
                    matches!(refused, Err(FetchError::TooLarge)),
                    "{bytes} {in_pieces}"
                );
            }
        }
    }

    #[tokio::test]
    async fn no_redirect_leads_inside() {
        let (addr, asked) = redirecting().await;
        let outside = fetcher(false);
        for host in [
            "127.0.0.1",
            "[::1]",
            "inside.usir.test",
            // Other spellings of the first two.
            "127.1",
            "2130706433",
            "0x7f.0.0.1",
            "0177.0.0.1",
            "127.0.0.1.",
            "[::ffff:127.0.0.1]",
            "[0:0:0:0:0:0:0:1]",
        ] {
            for redirects in [1, 2, MAX_REDIRECTS] {
                // The server stands for a public one that redirects inside: what `check_url`
                // would refuse at once is asked for here.
                let request = outside
                    .few_redirects
                    .get(format!("http://{addr}/to/{host}/{redirects}"));
                let answer = outside.send(request, 1024).await;
                assert!(
                    matches!(answer, Err(FetchError::NotPublic)),
                    "{host} after {redirects}: {answer:?}"
                );
            }
        }
        assert_eq!(asked.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn only_the_public_addresses_of_an_answer_count() {
        let mut dns = StaticDns::default();
        let answer = [
            "127.0.0.1",
            "93.184.216.34",
            "10.0.0.1",
            "2606:4700::1111",
            "::1",
        ];
        dns.hosts.insert(
            "mixed.usir.test".into(),
            answer.iter().map(|s| ip(s)).collect(),
        );
        let resolver = PublicResolver {
            dns: Arc::new(dns),
            allow_private: false,
        };
        let name = "mixed.usir.test".parse().expect("name");
        let found = resolver.resolve(name).await.expect("the public ones");
        let found: Vec<IpAddr> = found.map(|addr| addr.ip()).collect();
        assert_eq!(found, [ip("93.184.216.34"), ip("2606:4700::1111")]);
    }

    /// The address that was checked is the one connected to: a name is not looked up again
    /// in between, so it does not help to answer with another address the second time.
    #[tokio::test]
    async fn the_connection_goes_to_the_address_that_was_checked() {
        let (addr, asked) = redirecting().await;
        // This server listens on the first address only.
        let answers = [
            addr.ip().to_string(),
            "127.0.0.2".into(),
            "127.0.0.3".into(),
        ];
        let answers = answers.each_ref().map(String::as_str);
        let url = Url::parse(&format!("http://turning.usir.test:{}/end", addr.port()));
        let url = url.expect("url");

        let dns = TurningDns::with(&answers);
        let answer = fetcher_with(true, dns.clone()).get(&url, None).await;
        assert_eq!(answer.expect("one lookup").body, "end");
        assert_eq!(dns.left(), 2);

        // Each redirect is a request of its own, to a name that is looked up once.
        let dns = TurningDns::with(&answers);
        let few = fetcher_with(true, dns.clone());
        let to = Url::parse(&format!("http://{addr}/to/turning.usir.test/2")).expect("url");
        let answer = few.get_following_redirects(&to).await;
        assert_eq!(answer.expect("one lookup").body, "end");
        assert_eq!(dns.left(), 2);

        // The target of an SRV record was looked up to find the server. The name in the
        // URL, which TLS goes by, is not looked up at all.
        let dns = TurningDns::with(&answers[1..]);
        let found = ConnectTo::Found(vec![addr.ip()]);
        let answer = fetcher_with(true, dns.clone())
            .get(&url, Some(&found))
            .await;
        assert_eq!(answer.expect("no lookup").body, "end");
        assert_eq!(dns.left(), 2);
        assert_eq!(asked.load(Ordering::SeqCst), 3);

        // Every lookup is checked, whatever the one before it said.
        let dns = TurningDns::with(&answers);
        let outside = fetcher_with(false, dns.clone());
        for left in [2, 1, 0] {
            let refused = outside.get(&url, None).await;
            assert!(matches!(refused, Err(FetchError::NotPublic)), "{refused:?}");
            assert_eq!(dns.left(), left);
        }
        assert_eq!(asked.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn public_addresses() {
        for public in [
            "1.1.1.1",
            "8.8.8.8",
            "100.63.255.255",
            "172.32.0.1",
            "2606:4700::1111",
            "::ffff:1.1.1.1",
            "64:ff9b::808:808",
        ] {
            assert!(is_public_ip(ip(public)), "{public}");
        }
        for private in [
            "0.0.0.0",
            "10.0.0.1",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "192.0.0.8",
            "192.0.2.1",
            "192.168.1.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "ff02::1",
            "2001:db8::1",
            "2001::1",
            "2002:c000:0204::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
            "64:ff9b::cb00:7101",
            // Like the last ones, but with other prefixes, and a public address inside.
            "64:ff9b:1::808:808",
            "64:1::808:808",
            "65:ff9b::808:808",
            "100::1",
            "3fff::1",
            "::127.0.0.1",
        ] {
            assert!(!is_public_ip(ip(private)), "{private}");
        }
    }

    /// All that is public, from the first address of each stretch to the last.
    #[test]
    fn public_addresses_begin_and_end_where_they_should() {
        let beside = |address: IpAddr, step: i8| -> IpAddr {
            match address {
                IpAddr::V4(v4) => {
                    Ipv4Addr::from(u32::from(v4).wrapping_add_signed(step.into())).into()
                }
                IpAddr::V6(v6) => {
                    Ipv6Addr::from(u128::from(v6).wrapping_add_signed(step.into())).into()
                }
            }
        };
        for (first, last) in [
            ("1.0.0.0", "9.255.255.255"),
            ("11.0.0.0", "100.63.255.255"),
            ("100.128.0.0", "126.255.255.255"),
            ("128.0.0.0", "169.253.255.255"),
            ("169.255.0.0", "172.15.255.255"),
            ("172.32.0.0", "191.255.255.255"),
            ("192.0.1.0", "192.0.1.255"),
            ("192.0.3.0", "192.88.98.255"),
            ("192.88.100.0", "192.167.255.255"),
            ("192.169.0.0", "198.17.255.255"),
            ("198.20.0.0", "198.51.99.255"),
            ("198.51.101.0", "203.0.112.255"),
            ("203.0.114.0", "223.255.255.255"),
            ("2000::", "2000:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("2001:200::", "2001:db7:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("2001:db9::", "2001:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("2003::", "3ffe:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("3fff:1000::", "3fff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
        ] {
            let (first, last) = (ip(first), ip(last));
            assert!(!is_public_ip(beside(first, -1)), "before {first}");
            assert!(is_public_ip(first), "{first}");
            assert!(is_public_ip(last), "{last}");
            assert!(!is_public_ip(beside(last, 1)), "after {last}");
        }
    }
}
