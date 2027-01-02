// SPDX-License-Identifier: AGPL-3.0-only

//! Finding a server from its server name, with the Matrix server discovery
//! rules (server-server API, "Resolving server names"):
//!
//! 1. an IP literal is used as is, port 8448 unless given;
//! 2. a host name with a port is used as is;
//! 3. otherwise `https://<host>/.well-known/matrix/server` may delegate to
//!    another `host[:port]`, which is resolved with rules 1, 2 and 4;
//! 4. without a port, the SRV records `_matrix-fed._tcp.<host>` and then
//!    the deprecated `_matrix._tcp.<host>` give the target and port, and
//!    without them port 8448 is used.
//!
//! TLS and the Host header always use the (delegated) server name; an SRV
//! target only decides where the connection goes. U社's module serves
//! `/_usir/public/v1` on every listener, so the federation endpoint found
//! here serves it too.
//!
//! The server on the same machine as the directory is the exception: the
//! configuration names it and the way to it, and nothing is looked up.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use url::Url;

use crate::clock::Clock;
use crate::config::OwnServer;
use crate::ids::{Host, ServerName};
use crate::net::{ConnectTo, DnsError, HttpFetcher, SrvRecord};

/// Default federation port.
pub const DEFAULT_PORT: u16 = 8448;
const HTTPS_PORT: u16 = 443;
/// Successful lookups are cached for a day, as the specification recommends.
pub const CACHE_MS: i64 = 24 * 60 * 60 * 1000;
/// Results reached after a failed well-known lookup are cached for an hour.
pub const ERROR_CACHE_MS: i64 = 60 * 60 * 1000;
const MAX_CACHE_ENTRIES: usize = 10_000;

/// Where to send requests for a server name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// Scheme, host and port. The host is the name TLS and Host use.
    pub base: Url,
    /// Where to connect to instead of resolving the base URL's host.
    pub connect_to: Option<ConnectTo>,
}

impl Endpoint {
    /// URL of a path on this endpoint.
    pub fn url(&self, path_and_query: &str) -> Result<Url, DiscoveryError> {
        self.base
            .join(path_and_query)
            .map_err(|_| DiscoveryError::InvalidName)
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum DiscoveryError {
    #[error("not a valid server name")]
    InvalidName,
    #[error("DNS lookup failed: {0}")]
    Dns(String),
}

/// The well-known lookup, separated so the algorithm can be tested without
/// TLS on port 443.
pub trait WellKnown: Send + Sync + 'static {
    /// The `m.server` value of `https://<host>/.well-known/matrix/server`, or
    /// `None` when there is no valid answer.
    fn fetch<'a>(&'a self, host: &'a str) -> crate::net::BoxFuture<'a, Option<String>>;
}

/// The real well-known lookup over HTTPS.
pub struct HttpsWellKnown(pub HttpFetcher);

impl WellKnown for HttpsWellKnown {
    fn fetch<'a>(&'a self, host: &'a str) -> crate::net::BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let url = Url::parse(&format!("https://{host}/.well-known/matrix/server")).ok()?;
            let fetched = self.0.get_following_redirects(&url).await.ok()?;
            if !fetched.status.is_success() {
                return None;
            }
            let value: Value = serde_json::from_slice(&fetched.body).ok()?;
            value.get("m.server")?.as_str().map(str::to_owned)
        })
    }
}

pub struct Discovery {
    fetcher: HttpFetcher,
    well_known: Arc<dyn WellKnown>,
    static_hosts: BTreeMap<String, Url>,
    own_server: Option<OwnServer>,
    clock: Arc<dyn Clock>,
    cache: Mutex<HashMap<String, (Endpoint, i64)>>,
}

impl Discovery {
    pub fn new(
        fetcher: HttpFetcher,
        well_known: Arc<dyn WellKnown>,
        static_hosts: BTreeMap<String, Url>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Discovery {
            fetcher,
            well_known,
            static_hosts,
            own_server: None,
            clock,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// The same with a server on the same machine, reached as the configuration says.
    pub fn with_own_server(self, own_server: Option<OwnServer>) -> Self {
        Discovery { own_server, ..self }
    }

    pub fn fetcher(&self) -> &HttpFetcher {
        &self.fetcher
    }

    /// Finds the endpoint of a server name.
    pub async fn resolve(&self, server_name: &str) -> Result<Endpoint, DiscoveryError> {
        if let Some(base) = self.static_hosts.get(server_name) {
            return Ok(Endpoint {
                base: base.clone(),
                connect_to: None,
            });
        }
        if let Some(own) = self.own_server.as_ref().filter(|o| o.name == server_name) {
            return self.own_endpoint(own).await;
        }
        let now = self.clock.now_ms();
        if let Some((endpoint, expires)) = self.cache_get(server_name)
            && expires > now
        {
            return Ok(endpoint);
        }
        let parsed = ServerName::parse(server_name).ok_or(DiscoveryError::InvalidName)?;
        let (endpoint, ttl) = match (&parsed.host, parsed.port) {
            (Host::Ip(ip), port) => (ip_endpoint(*ip, port.unwrap_or(DEFAULT_PORT))?, CACHE_MS),
            (Host::Dns(host), Some(port)) => (host_endpoint(host, port)?, CACHE_MS),
            (Host::Dns(host), None) => match self.well_known.fetch(host).await {
                Some(delegated) => match ServerName::parse(&delegated) {
                    Some(ServerName {
                        host: Host::Ip(ip),
                        port,
                    }) => (ip_endpoint(ip, port.unwrap_or(DEFAULT_PORT))?, CACHE_MS),
                    Some(ServerName {
                        host: Host::Dns(dh),
                        port: Some(port),
                    }) => (host_endpoint(&dh, port)?, CACHE_MS),
                    Some(ServerName {
                        host: Host::Dns(dh),
                        port: None,
                    }) => (self.srv_or_default(&dh).await?, CACHE_MS),
                    // An invalid delegation counts as no delegation.
                    None => (self.srv_or_default(host).await?, ERROR_CACHE_MS),
                },
                None => (self.srv_or_default(host).await?, ERROR_CACHE_MS),
            },
        };
        self.cache_put(server_name, endpoint.clone(), now + ttl);
        Ok(endpoint)
    }

    /// Port 443 of the server on the same machine: what its installer puts everything
    /// on, and what its `.well-known` file names.
    async fn own_endpoint(&self, own: &OwnServer) -> Result<Endpoint, DiscoveryError> {
        let ips = match ServerName::parse(&own.via).map(|via| via.host) {
            Some(Host::Ip(ip)) => vec![ip],
            Some(Host::Dns(host)) => match self.fetcher.dns().lookup_ip(&host).await {
                Ok(ips) => ips,
                Err(DnsError::NotFound) => {
                    return Err(DiscoveryError::Dns(format!("no address for {host}")));
                }
                Err(DnsError::Failed(e)) => return Err(DiscoveryError::Dns(e)),
            },
            None => return Err(DiscoveryError::InvalidName),
        };
        let mut endpoint = host_endpoint(&own.name, HTTPS_PORT)?;
        endpoint.connect_to = Some(ConnectTo::Configured(ips));
        Ok(endpoint)
    }

    async fn srv_or_default(&self, host: &str) -> Result<Endpoint, DiscoveryError> {
        for prefix in ["_matrix-fed._tcp", "_matrix._tcp"] {
            let name = format!("{prefix}.{host}");
            match self.fetcher.dns().lookup_srv(&name).await {
                Ok(records) => {
                    if let Some(best) = best_srv(&records) {
                        let ips = match self.fetcher.dns().lookup_ip(&best.target).await {
                            Ok(ips) => ips,
                            Err(DnsError::NotFound) => Vec::new(),
                            Err(DnsError::Failed(e)) => return Err(DiscoveryError::Dns(e)),
                        };
                        let mut endpoint = host_endpoint(host, best.port)?;
                        endpoint.connect_to = Some(ConnectTo::Found(ips));
                        return Ok(endpoint);
                    }
                }
                Err(DnsError::NotFound) => {}
                Err(DnsError::Failed(e)) => return Err(DiscoveryError::Dns(e)),
            }
        }
        host_endpoint(host, DEFAULT_PORT)
    }

    fn cache_get(&self, key: &str) -> Option<(Endpoint, i64)> {
        self.cache.lock().ok()?.get(key).cloned()
    }

    fn cache_put(&self, key: &str, endpoint: Endpoint, expires: i64) {
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() >= MAX_CACHE_ENTRIES {
                cache.clear();
            }
            cache.insert(key.to_owned(), (endpoint, expires));
        }
    }
}

/// The SRV record to use: lowest priority, then highest weight, then name.
fn best_srv(records: &[SrvRecord]) -> Option<&SrvRecord> {
    records
        .iter()
        // "." as the target means the service is not available.
        .filter(|r| !r.target.is_empty() && r.target != "." && r.port != 0)
        .min_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then(b.weight.cmp(&a.weight))
                .then(a.target.cmp(&b.target))
        })
}

fn ip_endpoint(ip: IpAddr, port: u16) -> Result<Endpoint, DiscoveryError> {
    let host = match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    };
    let base =
        Url::parse(&format!("https://{host}:{port}/")).map_err(|_| DiscoveryError::InvalidName)?;
    Ok(Endpoint {
        base,
        connect_to: None,
    })
}

fn host_endpoint(host: &str, port: u16) -> Result<Endpoint, DiscoveryError> {
    let base =
        Url::parse(&format!("https://{host}:{port}/")).map_err(|_| DiscoveryError::InvalidName)?;
    Ok(Endpoint {
        base,
        connect_to: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;
    use crate::config::FetchConfig;
    use crate::net::StaticDns;

    struct FixedWellKnown(HashMap<String, String>);

    impl WellKnown for FixedWellKnown {
        fn fetch<'a>(&'a self, host: &'a str) -> crate::net::BoxFuture<'a, Option<String>> {
            let found = self.0.get(host).cloned();
            Box::pin(async move { found })
        }
    }

    /// The `.well-known` files of a server that moves: a new one each time it is asked for.
    struct Moving(Mutex<Vec<Option<&'static str>>>);

    impl WellKnown for Moving {
        fn fetch<'a>(&'a self, _: &'a str) -> crate::net::BoxFuture<'a, Option<String>> {
            let next = self.0.lock().expect("files").pop().expect("another file");
            Box::pin(async move { next.map(str::to_owned) })
        }
    }

    fn discovery(dns: StaticDns, well_known: &[(&str, &str)]) -> Discovery {
        let fetcher = HttpFetcher::new(&FetchConfig::default(), Arc::new(dns)).expect("fetcher");
        let wk = FixedWellKnown(
            well_known
                .iter()
                .map(|(h, v)| ((*h).to_owned(), (*v).to_owned()))
                .collect(),
        );
        Discovery::new(
            fetcher,
            Arc::new(wk),
            BTreeMap::new(),
            Arc::new(ManualClock::new(0)),
        )
    }

    fn srv(target: &str, port: u16, priority: u16, weight: u16) -> SrvRecord {
        SrvRecord {
            priority,
            weight,
            port,
            target: target.into(),
        }
    }

    #[tokio::test]
    async fn ip_literals_and_explicit_ports() {
        let d = discovery(StaticDns::default(), &[]);
        let e = d.resolve("1.2.3.4").await.expect("ip");
        assert_eq!(e.base.as_str(), "https://1.2.3.4:8448/");
        let e = d.resolve("[2606:4700::1]:443").await.expect("ipv6");
        // The URL drops the default port; the request still goes to 443.
        assert_eq!(e.base.as_str(), "https://[2606:4700::1]/");
        let e = d.resolve("example.org:8000").await.expect("port");
        assert_eq!(e.base.as_str(), "https://example.org:8000/");
        assert_eq!(e.connect_to, None);
    }

    #[tokio::test]
    async fn well_known_delegation() {
        let mut dns = StaticDns::default();
        dns.srv.insert(
            "_matrix-fed._tcp.matrix.example.org".into(),
            vec![srv("fed.example.net", 8449, 10, 0)],
        );
        dns.hosts.insert(
            "fed.example.net".into(),
            vec!["93.184.216.34".parse().expect("ip")],
        );
        let d = discovery(
            dns,
            &[
                ("a.example.org", "matrix.example.org:443"),
                ("b.example.org", "matrix.example.org"),
                ("c.example.org", "5.6.7.8"),
                ("d.example.org", "Matrix.Example.ORG:443"),
            ],
        );
        assert_eq!(
            d.resolve("a.example.org").await.expect("a").base.as_str(),
            "https://matrix.example.org/"
        );
        let b = d.resolve("b.example.org").await.expect("b");
        assert_eq!(b.base.as_str(), "https://matrix.example.org:8449/");
        assert_eq!(
            b.connect_to,
            Some(ConnectTo::Found(vec!["93.184.216.34".parse().expect("ip")]))
        );
        assert_eq!(
            d.resolve("c.example.org").await.expect("c").base.as_str(),
            "https://5.6.7.8:8448/"
        );
        // A host name, not the name of a server: capitals do not matter.
        assert_eq!(
            d.resolve("d.example.org").await.expect("d").base.as_str(),
            "https://matrix.example.org/"
        );
    }

    #[tokio::test]
    async fn srv_without_well_known_and_fallbacks() {
        let mut dns = StaticDns::default();
        dns.srv.insert(
            "_matrix-fed._tcp.example.com".into(),
            vec![
                srv("slow.example.com", 1, 20, 0),
                srv("fast.example.com", 2, 10, 5),
                srv("other.example.com", 3, 10, 1),
            ],
        );
        dns.hosts.insert(
            "fast.example.com".into(),
            vec!["93.184.216.35".parse().expect("ip")],
        );
        dns.srv.insert(
            "_matrix._tcp.legacy.example.com".into(),
            vec![srv("legacy.example.com", 8500, 0, 0)],
        );
        dns.hosts.insert(
            "legacy.example.com".into(),
            vec!["93.184.216.36".parse().expect("ip")],
        );
        let d = discovery(dns, &[("bad.example.com", "not a name")]);
        let e = d.resolve("example.com").await.expect("srv");
        assert_eq!(e.base.as_str(), "https://example.com:2/");
        assert_eq!(
            e.connect_to,
            Some(ConnectTo::Found(vec!["93.184.216.35".parse().expect("ip")]))
        );
        assert_eq!(
            d.resolve("legacy.example.com")
                .await
                .expect("legacy")
                .base
                .as_str(),
            "https://legacy.example.com:8500/"
        );
        assert_eq!(
            d.resolve("plain.example.com")
                .await
                .expect("plain")
                .base
                .as_str(),
            "https://plain.example.com:8448/"
        );
        assert_eq!(
            d.resolve("bad.example.com")
                .await
                .expect("bad")
                .base
                .as_str(),
            "https://bad.example.com:8448/"
        );
        assert!(d.resolve("not a name").await.is_err());
    }

    #[tokio::test]
    async fn srv_records_that_lead_nowhere_do_not_count() {
        let mut dns = StaticDns::default();
        for (host, record) in [
            // What a server without this service says.
            ("none.example.com", srv(".", 443, 0, 0)),
            ("empty.example.com", srv("", 443, 0, 0)),
            ("port.example.com", srv("fed.example.com", 0, 0, 0)),
        ] {
            dns.srv
                .insert(format!("_matrix-fed._tcp.{host}"), vec![record]);
        }
        let d = discovery(dns, &[]);
        for host in ["none", "empty", "port"] {
            let e = d
                .resolve(&format!("{host}.example.com"))
                .await
                .expect("the default port");
            assert_eq!(e.base.as_str(), format!("https://{host}.example.com:8448/"));
            assert_eq!(e.connect_to, None);
        }
    }

    #[tokio::test]
    async fn a_server_that_moves_is_found_again() {
        // Taken from the end.
        let files = vec![
            Some("c.example:8003"),
            None,
            Some("b.example"),
            Some("a.example:8001"),
        ];
        let fetcher = HttpFetcher::new(&FetchConfig::default(), Arc::new(StaticDns::default()))
            .expect("fetcher");
        let clock = ManualClock::new(0);
        let d = Discovery::new(
            fetcher,
            Arc::new(Moving(Mutex::new(files))),
            BTreeMap::new(),
            Arc::new(clock.clone()),
        );
        let place = async || {
            let e = d.resolve("example.org").await.expect("found");
            let (host, port) = (e.base.host_str().map(str::to_owned), e.base.port());
            format!("{}:{}", host.expect("host"), port.expect("port"))
        };
        // Asked for once a day; where there was no file, after an hour.
        for (kept_for, found) in [
            (CACHE_MS, "a.example:8001"),
            (CACHE_MS, "b.example:8448"),
            (ERROR_CACHE_MS, "example.org:8448"),
            (CACHE_MS, "c.example:8003"),
        ] {
            assert_eq!(place().await, found);
            clock.advance(kept_for - 1);
            assert_eq!(place().await, found);
            clock.advance(1);
        }
    }

    #[tokio::test]
    async fn the_server_on_the_same_machine() {
        let gateway: IpAddr = "172.17.0.1".parse().expect("ip");
        let mut dns = StaticDns::default();
        dns.hosts
            .insert("host.docker.internal".into(), vec![gateway]);
        // What everybody else sees of it does not matter here.
        let d = discovery(dns, &[("usir.example", "elsewhere.example:8448")]);
        let own = |via: &str| {
            Some(OwnServer {
                name: "usir.example".into(),
                via: via.into(),
            })
        };
        let d = d.with_own_server(own("host.docker.internal"));
        let e = d.resolve("usir.example").await.expect("own server");
        assert_eq!(e.base.as_str(), "https://usir.example/");
        assert_eq!(e.connect_to, Some(ConnectTo::Configured(vec![gateway])));
        // Only this name: with a port it is another server, and so are those below it.
        for other in ["usir.example:443", "a.usir.example", "host.docker.internal"] {
            let e = d.resolve(other).await.expect(other);
            assert_eq!(e.connect_to, None, "{other}");
        }

        let d = d.with_own_server(own("[fd00::1]"));
        let e = d.resolve("usir.example").await.expect("an address");
        assert_eq!(
            e.connect_to,
            Some(ConnectTo::Configured(vec!["fd00::1".parse().expect("ip")]))
        );
        let d = d.with_own_server(own("gone.example"));
        let e = d.resolve("usir.example").await.expect_err("no such name");
        assert_eq!(
            e.to_string(),
            "DNS lookup failed: no address for gone.example"
        );
    }

    #[tokio::test]
    async fn static_hosts_win() {
        let fetcher = HttpFetcher::new(&FetchConfig::default(), Arc::new(StaticDns::default()))
            .expect("fetcher");
        let mut hosts = BTreeMap::new();
        hosts.insert(
            "hs1.usir.test".to_owned(),
            Url::parse("http://hs1.usir.test:8008/").expect("url"),
        );
        let d = Discovery::new(
            fetcher,
            Arc::new(FixedWellKnown(HashMap::new())),
            hosts,
            Arc::new(ManualClock::new(0)),
        );
        assert_eq!(
            d.resolve("hs1.usir.test")
                .await
                .expect("static")
                .base
                .as_str(),
            "http://hs1.usir.test:8008/"
        );
    }
}
