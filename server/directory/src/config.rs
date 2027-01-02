// SPDX-License-Identifier: AGPL-3.0-only

//! Configuration, read from a TOML file. Every value has a default except the
//! database URL. `config/example.toml` lists them all; `config/dev.toml` and
//! `config/dev-compose.toml` are the development configurations, next to the dev
//! environment and inside it.

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;

use serde::Deserialize;

use crate::clock::DAY_MS;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    #[serde(default)]
    pub fetch: FetchConfig,
    #[serde(default)]
    pub recheck: RecheckConfig,
    #[serde(default)]
    pub limits: LimitsConfig,
    #[serde(default)]
    pub reports: ReportsConfig,
    /// The admin API; without this section it refuses every request.
    #[serde(default)]
    pub admin: Option<AdminConfig>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ServerConfig {
    /// Address the HTTP API listens on.
    pub listen: SocketAddr,
    /// Number of reverse proxies in front of the service. With 1, the caller
    /// address used for rate limiting is the last entry of X-Forwarded-For.
    /// The address is only used in memory and never logged or stored.
    pub trusted_proxy_hops: usize,
    /// How long the body of a request may take to arrive.
    pub body_timeout_ms: u64,
    /// A submission is pulled right away; the caller waits this long for the
    /// result, so that a refused community gets its 403 at once. Pulls that
    /// take longer finish in the background and the caller gets 202.
    pub submit_wait_ms: u64,
}

impl Default for ServerConfig {
    fn default() -> Self {
        ServerConfig {
            listen: SocketAddr::from(([127, 0, 0, 1], 8090)),
            trusted_proxy_hops: 0,
            body_timeout_ms: 10_000,
            submit_wait_ms: 15_000,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatabaseConfig {
    /// PostgreSQL connection URL. Can be overridden with
    /// USIR_DIRECTORY_DATABASE_URL so that no credential needs to be in a file.
    pub url: String,
    #[serde(default = "default_max_connections")]
    pub max_connections: u32,
}

fn default_max_connections() -> u32 {
    10
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct FetchConfig {
    pub connect_timeout_ms: u64,
    /// Upper bound of one whole request, including the body.
    pub timeout_ms: u64,
    /// Responses larger than this are aborted.
    pub max_response_bytes: usize,
    /// Allow fetching from loopback, private and other non-public addresses.
    /// Only for development and tests: in production the directory must not
    /// be usable to probe internal networks.
    pub allow_private_addresses: bool,
    /// Fixed base URLs for server names, bypassing Matrix server discovery.
    /// Only for development and tests (e.g. `"hs1.usir.test" =
    /// "http://hs1.usir.test:8008"`); requires `allow_private_addresses`.
    pub static_hosts: BTreeMap<String, String>,
    /// The server on the same machine as the directory, if there is one.
    pub own_server: Option<OwnServer>,
}

/// A server on the same machine. Not every machine gets through to its own public
/// address (where the network translates addresses, it depends on the provider), so this
/// one server is reached another way.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnServer {
    /// Its name, which is its host name too: without a port.
    pub name: String,
    /// The host name or address that leads to it from here, also one that is not
    /// public. Whoever submits a community does not choose it, and only what is asked
    /// of `name` goes there: over HTTPS, to port 443, with the certificate of `name`.
    pub via: String,
}

impl Default for FetchConfig {
    fn default() -> Self {
        FetchConfig {
            connect_timeout_ms: 5_000,
            timeout_ms: 10_000,
            max_response_bytes: 256 * 1024,
            allow_private_addresses: false,
            static_hosts: BTreeMap::new(),
            own_server: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct RecheckConfig {
    /// How often a listed community is pulled again.
    pub interval_ms: i64,
    /// While the server of a listed community is unreachable, it is tried
    /// this often, so that the outage is measured closely.
    pub outage_retry_ms: i64,
    /// A listed community whose server stays unreachable this long is delisted.
    pub unreachable_delist_after_ms: i64,
    /// Communities delisted for being unreachable are still checked (and
    /// listed again when their server is back) for this long.
    pub unreachable_retry_for_ms: i64,
    /// A new submission whose server cannot be reached is retried this many
    /// times before it is dropped.
    pub pending_attempts: i32,
    /// Pause between attempts of a new submission.
    pub pending_retry_ms: i64,
    /// How often the worker looks for due fetches.
    pub tick_ms: u64,
    /// Communities that were listed before, pulled at the same time.
    pub concurrency: usize,
    /// New submissions pulled at the same time by the worker. Apart from
    /// `concurrency`, so that no flood of submissions holds up the daily pulls.
    pub pending_concurrency: usize,
    /// Upper bound of one pull with everything it takes: finding the server, asking
    /// for its version, and the listing.
    pub pull_timeout_ms: i64,
    /// A claimed fetch that is not finished after this long is retried.
    pub lease_ms: i64,
}

impl Default for RecheckConfig {
    fn default() -> Self {
        RecheckConfig {
            interval_ms: DAY_MS,
            outage_retry_ms: 60 * 60 * 1000,
            unreachable_delist_after_ms: 7 * DAY_MS,
            unreachable_retry_for_ms: 30 * DAY_MS,
            pending_attempts: 3,
            pending_retry_ms: 10 * 60 * 1000,
            tick_ms: 2_000,
            concurrency: 8,
            pending_concurrency: 8,
            pull_timeout_ms: 30_000,
            lease_ms: 5 * 60 * 1000,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LimitsConfig {
    /// Requests per caller address per minute, over all endpoints.
    pub requests_per_caller_per_minute: u32,
    /// Submissions accepted per caller address per hour.
    pub submit_per_caller_per_hour: u32,
    /// Submissions accepted for one server name per hour, whoever sends them: much
    /// more than one caller may send, or anyone could use it up for that server.
    pub submit_per_server_per_hour: u32,
    /// Submissions pulled right away at the same time, so that the caller hears a
    /// refusal; the others wait for the worker.
    pub immediate_pulls: usize,
    /// How many of these one caller address may have.
    pub immediate_pulls_per_caller: usize,
    /// Communities of one server waiting for their first fetch.
    pub pending_per_server: i64,
    /// Search results per page.
    pub page_size: i64,
    /// Results beyond this offset are not served.
    pub max_offset: i64,
    /// Caller addresses without the per-caller limits, such as the official
    /// server, whose module forwards the searches of all its users.
    pub unlimited_callers: Vec<IpAddr>,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        LimitsConfig {
            requests_per_caller_per_minute: 600,
            submit_per_caller_per_hour: 240,
            submit_per_server_per_hour: 2_400,
            immediate_pulls: 32,
            immediate_pulls_per_caller: 4,
            pending_per_server: 200,
            page_size: 20,
            max_offset: 1_000,
            unlimited_callers: Vec::new(),
        }
    }
}

/// Reports of listed communities that servers announce (`POST /v1/reports`).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ReportsConfig {
    /// Announcements accepted per caller address per day; 0 disables the limit.
    pub per_caller_per_day: u32,
    /// Announcements accepted in the name of one server per hour, whoever sends
    /// them: much more than one caller may send, or anyone could use it up for that
    /// server. 0 disables the limit.
    pub per_server_per_hour: u32,
    /// Size of the reports kept per caller address per day. The last one may go
    /// beyond it. 0 disables the limit.
    pub bytes_per_caller_per_day: u64,
    /// Announcements waiting for their pickup; more are answered 429. The
    /// pickup tokens are kept in memory only, until the pickup.
    pub waiting_max: usize,
    /// How many of these one caller address may have.
    pub waiting_per_caller: usize,
    /// Pickups running at the same time.
    pub concurrency: usize,
    /// Upper bound of one pickup with finding the server.
    pub pickup_timeout_ms: u64,
    /// Largest answer of a pickup. A report has up to 20 evidence entries, each
    /// with the content of a message of up to 64 KiB, and Synapse writes
    /// characters other than ASCII as `\u` escapes: up to six bytes for one.
    pub max_copy_bytes: usize,
    /// Resolved reports leave the queue this many days after they were
    /// resolved (tentative: the project decides before launch).
    pub resolved_keep_days: i64,
}

impl Default for ReportsConfig {
    fn default() -> Self {
        ReportsConfig {
            per_caller_per_day: 300,
            per_server_per_hour: 2_000,
            bytes_per_caller_per_day: 64 * 1024 * 1024,
            waiting_max: 1_000,
            waiting_per_caller: 10,
            concurrency: 8,
            pickup_timeout_ms: 30_000,
            max_copy_bytes: 6 * 1024 * 1024,
            resolved_keep_days: 90,
        }
    }
}

/// The admin API (`/admin/v1`). The official server's governance backend calls
/// it from the browser, with short-lived assertions that the official server
/// signs (`DirectoryAssertion` in contracts/http/directory.yaml).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdminConfig {
    /// The official server's name, the issuer of the assertions.
    pub issuer: String,
    /// This directory's host name: the audience the assertions name.
    pub audience: String,
    /// Origins of the governance backend (scheme, host and port, such as
    /// `https://usir.example`) that may call the admin API from a browser.
    #[serde(default)]
    pub origins: Vec<String>,
    /// The official server's assertion keys: key ID to the Ed25519 public key,
    /// unpadded base64url. Two at a time while the key is changed.
    pub keys: BTreeMap<String, String>,
}

/// An origin as browsers send it: scheme and host, with the port unless it is
/// the scheme's default; nothing else.
pub fn normalize_origin(text: &str) -> Option<String> {
    let url = url::Url::parse(text).ok()?;
    let bare = url.path() == "/" && url.query().is_none() && url.fragment().is_none();
    let plain = url.username().is_empty() && url.password().is_none();
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() || !bare || !plain {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

/// A host name in lower case, or an address, without a port.
fn is_bare_host(text: &str) -> bool {
    crate::ids::is_server_name(text)
        && crate::ids::ServerName::parse(text).is_some_and(|name| name.port.is_none())
}

/// Key IDs of assertions (`key_id` in contracts/http/directory.yaml).
pub fn is_key_id(text: &str) -> bool {
    (1..=32).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

impl AdminConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        let invalid = |what: &str| Err(ConfigError::Invalid(format!("admin.{what}")));
        if !crate::ids::is_server_name(&self.issuer) {
            return invalid("issuer is not a server name");
        }
        if !crate::ids::is_server_name(&self.audience) {
            return invalid("audience is not a host name");
        }
        for origin in &self.origins {
            if normalize_origin(origin).as_deref() != Some(origin.as_str()) {
                return invalid(
                    "origins must be origins such as https://usir.example, without a path",
                );
            }
        }
        if self.keys.is_empty() {
            return invalid("keys must name at least one key");
        }
        for (key_id, key) in &self.keys {
            if !is_key_id(key_id) {
                return invalid("keys has a key ID that is not 1 to 32 of A-Z a-z 0-9 _ . -");
            }
            if crate::signing::decode_public_key(key).is_err() {
                return invalid("keys has a value that is not an Ed25519 public key");
            }
        }
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("invalid configuration: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("invalid configuration: {0}")]
    Invalid(String),
}

impl Config {
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.display().to_string(),
            source,
        })?;
        let mut config = Config::from_toml(&text)?;
        if let Ok(url) = std::env::var("USIR_DIRECTORY_DATABASE_URL") {
            config.database.url = url;
        }
        Ok(config)
    }

    pub fn from_toml(text: &str) -> Result<Config, ConfigError> {
        let config: Config = toml::from_str(text)?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        if self.server.body_timeout_ms == 0 {
            return Err(ConfigError::Invalid(
                "server.body_timeout_ms must be positive".into(),
            ));
        }
        if !self.fetch.static_hosts.is_empty() && !self.fetch.allow_private_addresses {
            return Err(ConfigError::Invalid(
                "fetch.static_hosts is only for development and requires \
                 fetch.allow_private_addresses"
                    .into(),
            ));
        }
        for (name, base) in &self.fetch.static_hosts {
            let url = url::Url::parse(base)
                .map_err(|e| ConfigError::Invalid(format!("static host {name}: {e}")))?;
            if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
                return Err(ConfigError::Invalid(format!(
                    "static host {name}: not an HTTP URL"
                )));
            }
        }
        if let Some(own) = &self.fetch.own_server {
            if !is_bare_host(&own.name) || own.name.parse::<IpAddr>().is_ok() {
                return Err(ConfigError::Invalid(
                    "fetch.own_server.name is not a server name without a port".into(),
                ));
            }
            if !is_bare_host(&own.via) {
                return Err(ConfigError::Invalid(
                    "fetch.own_server.via is not a host name or an address".into(),
                ));
            }
        }
        let r = &self.recheck;
        let positive = [
            r.interval_ms,
            r.outage_retry_ms,
            r.unreachable_delist_after_ms,
            r.pending_retry_ms,
            r.pull_timeout_ms,
            r.lease_ms,
        ];
        if positive.iter().any(|v| *v <= 0)
            || r.concurrency == 0
            || r.pending_concurrency == 0
            || r.tick_ms == 0
            || r.pending_attempts <= 0
        {
            return Err(ConfigError::Invalid(
                "recheck values must be positive".into(),
            ));
        }
        if r.unreachable_retry_for_ms < r.unreachable_delist_after_ms {
            return Err(ConfigError::Invalid(
                "recheck.unreachable_retry_for_ms must not be shorter than unreachable_delist_after_ms".into(),
            ));
        }
        if r.pull_timeout_ms >= r.lease_ms {
            return Err(ConfigError::Invalid(
                "recheck.pull_timeout_ms must be shorter than lease_ms".into(),
            ));
        }
        if self.fetch.timeout_ms == 0
            || self.fetch.connect_timeout_ms == 0
            || self.fetch.max_response_bytes == 0
        {
            return Err(ConfigError::Invalid("fetch limits must be positive".into()));
        }
        if self.limits.page_size <= 0 || self.limits.page_size > 100 {
            return Err(ConfigError::Invalid(
                "limits.page_size must be 1 to 100".into(),
            ));
        }
        if self.limits.immediate_pulls == 0 || self.limits.immediate_pulls_per_caller == 0 {
            return Err(ConfigError::Invalid(
                "limits.immediate_pulls and immediate_pulls_per_caller must be positive".into(),
            ));
        }
        let reports = &self.reports;
        if reports.waiting_max == 0
            || reports.waiting_per_caller == 0
            || reports.concurrency == 0
            || reports.pickup_timeout_ms == 0
            || reports.max_copy_bytes == 0
            || reports.resolved_keep_days <= 0
        {
            return Err(ConfigError::Invalid(
                "reports values must be positive".into(),
            ));
        }
        if let Some(admin) = &self.admin {
            admin.validate()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimal_config_uses_defaults() {
        let c = Config::from_toml("[database]\nurl = \"postgres://x\"\n").expect("valid");
        assert_eq!(c.recheck.unreachable_delist_after_ms, 7 * DAY_MS);
        assert!(!c.fetch.allow_private_addresses);
    }

    #[test]
    fn static_hosts_need_private_addresses() {
        let text = "[database]\nurl = \"postgres://x\"\n[fetch.static_hosts]\n\"a.test\" = \"http://a.test\"\n";
        assert!(Config::from_toml(text).is_err());
        let text = text.replace(
            "[fetch.static_hosts]",
            "[fetch]\nallow_private_addresses = true\n[fetch.static_hosts]",
        );
        assert!(Config::from_toml(&text).is_ok());
    }

    #[test]
    fn the_server_on_the_same_machine() {
        let with = |name: &str, via: &str| {
            Config::from_toml(&format!(
                "[database]\nurl = \"postgres://x\"\n\
                 [fetch.own_server]\nname = \"{name}\"\nvia = \"{via}\"\n"
            ))
        };
        for via in ["host.docker.internal", "gateway", "172.17.0.1", "[fd00::1]"] {
            let config = with("usir.example", via).expect(via);
            assert_eq!(config.fetch.own_server.expect("own server").via, via);
            assert!(!config.fetch.allow_private_addresses);
        }
        for (name, via) in [
            ("usir.example:443", "172.17.0.1"),
            ("Usir.example", "172.17.0.1"),
            ("172.17.0.1", "172.17.0.1"),
            ("", "172.17.0.1"),
            ("usir.example", "172.17.0.1:443"),
            ("usir.example", "http://172.17.0.1"),
            ("usir.example", ""),
        ] {
            assert!(with(name, via).is_err(), "{name} via {via}");
        }
    }

    #[test]
    fn limits_must_be_positive() {
        let with = |line: &str| {
            Config::from_toml(&format!("[database]\nurl = \"postgres://x\"\n{line}\n"))
        };
        assert_eq!(with("").expect("valid").reports.waiting_max, 1_000);
        for (section, keys) in [
            ("server", "body_timeout_ms"),
            ("fetch", "timeout_ms connect_timeout_ms max_response_bytes"),
            (
                "recheck",
                "interval_ms outage_retry_ms unreachable_delist_after_ms pending_retry_ms \
                 pull_timeout_ms lease_ms concurrency pending_concurrency tick_ms pending_attempts",
            ),
            (
                "limits",
                "page_size immediate_pulls immediate_pulls_per_caller",
            ),
            (
                "reports",
                "waiting_max waiting_per_caller concurrency pickup_timeout_ms max_copy_bytes \
                 resolved_keep_days",
            ),
        ] {
            for key in keys.split(' ') {
                let bad = format!("[{section}]\n{key} = 0");
                assert!(with(&bad).is_err(), "{bad}");
            }
        }
    }

    #[test]
    fn limits_fit_together() {
        let recheck = |line: &str| {
            let text = format!("[database]\nurl = \"postgres://x\"\n{line}\n");
            Config::from_toml(&text).is_ok()
        };
        // A pull ends before another process takes it for a dead one.
        assert!(recheck("[recheck]\npull_timeout_ms = 10\nlease_ms = 11"));
        assert!(!recheck("[recheck]\npull_timeout_ms = 10\nlease_ms = 10"));
        // What was taken down is looked for a while longer.
        let keys = ["unreachable_retry_for_ms", "unreachable_delist_after_ms"];
        let [retry, delist] = keys;
        assert!(recheck(&format!("[recheck]\n{retry} = 10\n{delist} = 10")));
        assert!(!recheck(&format!("[recheck]\n{retry} = 9\n{delist} = 10")));
        assert!(recheck("[limits]\npage_size = 100"));
        assert!(!recheck("[limits]\npage_size = 101"));
    }

    /// A limit that all callers share for one name must leave room next to any one
    /// caller, also one with a whole /48.
    #[test]
    fn no_caller_can_use_up_what_a_server_name_has() {
        let c = Config::from_toml("[database]\nurl = \"postgres://x\"\n").expect("valid");
        let site = crate::ratelimit::CALLERS_PER_SITE;
        assert!(c.limits.submit_per_caller_per_hour * site < c.limits.submit_per_server_per_hour);
        assert!(c.reports.per_caller_per_day * site < c.reports.per_server_per_hour);
        assert!(c.limits.immediate_pulls_per_caller * (site as usize) < c.limits.immediate_pulls);
        assert!(c.reports.waiting_per_caller * (site as usize) < c.reports.waiting_max);
    }

    const KEY: &str = "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo";

    fn with_admin(section: &str) -> Result<Config, ConfigError> {
        Config::from_toml(&format!(
            "[database]\nurl = \"postgres://x\"\n[admin]\n{section}\n"
        ))
    }

    #[test]
    fn admin_section() {
        let ok = format!(
            "issuer = \"usir.example\"\naudience = \"directory.usir.example\"\n\
             origins = [\"https://usir.example\", \"http://127.0.0.1:8008\"]\n\
             [admin.keys]\n\"a1\" = \"{KEY}\"\n"
        );
        let c = with_admin(&ok).expect("valid");
        let admin = c.admin.expect("admin");
        assert_eq!(admin.issuer, "usir.example");
        assert_eq!(admin.keys.len(), 1);
        assert!(
            Config::from_toml("[database]\nurl = \"x\"\n")
                .expect("valid")
                .admin
                .is_none()
        );
        for bad in [
            ok.replace("usir.example\"\naudience", "not a server\"\naudience"),
            ok.replace("https://usir.example\"", "https://usir.example/admin/\""),
            ok.replace("https://usir.example\"", "https://usir.example:443\""),
            ok.replace("https://usir.example\"", "ftp://usir.example\""),
            ok.replace("\"a1\"", "\"a b\""),
            ok.replace(KEY, "AQID"),
            ok.replace(&format!("\"a1\" = \"{KEY}\"\n"), ""),
        ] {
            assert!(with_admin(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn origins_as_browsers_send_them() {
        assert_eq!(
            normalize_origin("https://usir.example").as_deref(),
            Some("https://usir.example")
        );
        assert_eq!(
            normalize_origin("http://127.0.0.1:8008").as_deref(),
            Some("http://127.0.0.1:8008")
        );
        assert_eq!(
            normalize_origin("HTTPS://Usir.Example:443/").as_deref(),
            Some("https://usir.example")
        );
        assert_eq!(normalize_origin("https://usir.example/admin"), None);
        assert_eq!(normalize_origin("https://u@usir.example"), None);
        assert_eq!(normalize_origin("null"), None);
    }

    #[test]
    fn unknown_keys_are_errors() {
        assert!(Config::from_toml("[database]\nurl = \"x\"\nbogus = 1\n").is_err());
    }

    #[test]
    fn shipped_configurations_are_valid() {
        let example = Config::from_toml(include_str!("../config/example.toml")).expect("example");
        assert!(!example.fetch.allow_private_addresses);
        assert!(example.fetch.static_hosts.is_empty());
        Config::from_toml(include_str!("../config/dev.toml")).expect("dev");
        let compose =
            Config::from_toml(include_str!("../config/dev-compose.toml")).expect("dev-compose");
        assert!(compose.server.listen.ip().is_unspecified());
        assert_eq!(compose.server.trusted_proxy_hops, 0);
        assert_eq!(compose.fetch.static_hosts.len(), 2);
    }
}
