// SPDX-License-Identifier: AGPL-3.0-only

//! Pulling listings from the community's server.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::StatusCode;
use serde_json::Value;
use sha2::{Digest, Sha256};
use url::Url;

use crate::canonical;
use crate::card::Card;
use crate::clock::{Clock, DAY_MS};
use crate::discovery::{Discovery, Endpoint};
use crate::event;
use crate::ids;
use crate::net::{BoxFuture, FetchError};

/// Path prefix of the public API of U社 servers.
const PUBLIC_V1: &str = crate::constants::HTTP_PUBLIC_V1;

/// Feature of `GET /_usir/public/v1/version` that says the server serves
/// `GET /_usir/public/v1/listing/{space_id}`.
pub const FEATURE_LISTING: &str = "listing";

/// How long an answer of `/version` is trusted (contracts/http/public-governance.yaml):
/// one that shows the module for a day, any other answer for an hour. Network
/// failures are not remembered; they follow the retries of the pull.
const SERVES_TTL_MS: i64 = DAY_MS;
const NOT_USIR_TTL_MS: i64 = DAY_MS / 24;

/// Above this many remembered servers, expired answers are dropped.
const MAX_REMEMBERED: usize = 10_000;

/// What a server says about a community that it lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub card: Card,
    /// The hash of the secret with which the server shows that a submission is its own.
    /// Absent from servers of an older version.
    pub ask_sha256: Option<String>,
}

impl Listing {
    /// Whether a submission with this secret comes from the server that lists it.
    pub fn is_asked_with(&self, ask: &str) -> bool {
        let hash = URL_SAFE_NO_PAD.encode(Sha256::digest(ask.as_bytes()));
        self.ask_sha256.as_deref() == Some(hash.as_str())
    }
}

/// Result of pulling one listing. Short-lived, one per pull, so the size of
/// the card variant does not matter.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum ListingOutcome {
    /// The listing is valid and the create event checks out.
    Listed(Listing),
    /// The server says the community is not listed (404 or 410).
    NotListed,
    /// The server answered with something that cannot be accepted; the
    /// reason is a stable machine-readable string.
    Invalid(&'static str),
    /// The server could not be reached or did not answer properly.
    Unreachable(String),
}

/// What `GET /_usir/public/v1/version` says about a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerCheck {
    /// It runs the U社 module and lists the feature `listing`.
    ServesListings,
    /// It answered, but not as a U社 server that serves listings: another
    /// status than 200, a body that is not the version object, or no
    /// `listing` among the features.
    NotUsirServer,
    /// No usable answer: unreachable, too slow, redirected, a 429 or a 5xx.
    Unreachable(String),
}

/// The reason of an unreachable server that says it is asked too often.
pub const ASKED_TOO_OFTEN: &str = "status_429";

/// Where listings come from: [`ListingFetcher`] in production, a fake in
/// tests of the worker's decisions.
pub trait ListingSource: Send + Sync + 'static {
    /// Asks the server whether it runs the U社 module and serves listings.
    /// The worker asks before the first successful pull of a community.
    fn check_server<'a>(&'a self, server_name: &'a str) -> BoxFuture<'a, ServerCheck>;

    fn fetch_listing<'a>(
        &'a self,
        server_name: &'a str,
        space_id: &'a str,
    ) -> BoxFuture<'a, ListingOutcome>;
}

pub struct ListingFetcher {
    discovery: Arc<Discovery>,
    clock: Arc<dyn Clock>,
    /// Server name to (serves listings, remembered until).
    checks: Mutex<HashMap<String, (bool, i64)>>,
}

pub(crate) fn endpoint_url(endpoint: &Endpoint, segments: &[&str]) -> Option<Url> {
    let mut url = endpoint.base.clone();
    {
        let mut path = url.path_segments_mut().ok()?;
        path.clear();
        for s in PUBLIC_V1.trim_start_matches('/').split('/') {
            path.push(s);
        }
        for s in segments {
            path.push(s);
        }
    }
    Some(url)
}

pub(crate) fn describe(e: &FetchError) -> String {
    match e {
        FetchError::NotPublic => "address_not_public".into(),
        FetchError::Timeout => "timeout".into(),
        FetchError::Connect => "connect_failed".into(),
        FetchError::TooLarge => "response_too_large".into(),
        FetchError::Redirect => "redirect".into(),
        FetchError::Other(_) => "request_failed".into(),
    }
}

impl ListingFetcher {
    pub fn new(discovery: Arc<Discovery>, clock: Arc<dyn Clock>) -> Self {
        ListingFetcher {
            discovery,
            clock,
            checks: Mutex::new(HashMap::new()),
        }
    }

    fn remembered(&self, server_name: &str, now: i64) -> Option<ServerCheck> {
        let checks = self.checks.lock().unwrap_or_else(|e| e.into_inner());
        match checks.get(server_name) {
            Some(&(serves, until)) if until > now => Some(if serves {
                ServerCheck::ServesListings
            } else {
                ServerCheck::NotUsirServer
            }),
            _ => None,
        }
    }

    fn remember(&self, server_name: &str, serves: bool, now: i64) {
        let ttl = if serves {
            SERVES_TTL_MS
        } else {
            NOT_USIR_TTL_MS
        };
        let mut checks = self.checks.lock().unwrap_or_else(|e| e.into_inner());
        if checks.len() >= MAX_REMEMBERED {
            checks.retain(|_, &mut (_, until)| until > now);
            if checks.len() >= MAX_REMEMBERED {
                checks.clear();
            }
        }
        checks.insert(server_name.to_owned(), (serves, now + ttl));
    }

    /// Asks `GET /_usir/public/v1/version`, or answers from memory.
    pub async fn check(&self, server_name: &str) -> ServerCheck {
        if let Some(known) = self.remembered(server_name, self.clock.now_ms()) {
            return known;
        }
        let fetched = match self.get(server_name, &["version"]).await {
            Ok(f) => f,
            Err(reason) => return ServerCheck::Unreachable(reason),
        };
        // Asked too often says nothing about what the server runs.
        if fetched.status.is_server_error() || fetched.status == StatusCode::TOO_MANY_REQUESTS {
            return ServerCheck::Unreachable(format!("status_{}", fetched.status.as_u16()));
        }
        let serves = fetched.status == StatusCode::OK && serves_listings(&fetched.body);
        self.remember(server_name, serves, self.clock.now_ms());
        if serves {
            ServerCheck::ServesListings
        } else {
            ServerCheck::NotUsirServer
        }
    }

    async fn get(
        &self,
        server_name: &str,
        segments: &[&str],
    ) -> Result<crate::net::Fetched, String> {
        let endpoint = self
            .discovery
            .resolve(server_name)
            .await
            .map_err(|_| "discovery_failed".to_owned())?;
        let url = endpoint_url(&endpoint, segments).ok_or_else(|| "bad_url".to_owned())?;
        self.discovery
            .fetcher()
            .get(&url, endpoint.connect_to.as_ref())
            .await
            .map_err(|e| describe(&e))
    }

    /// Pulls `GET /_usir/public/v1/listing/{space_id}` and checks it.
    pub async fn pull(&self, server_name: &str, space_id: &str) -> ListingOutcome {
        let fetched = match self.get(server_name, &["listing", space_id]).await {
            Ok(f) => f,
            Err(reason) => return ListingOutcome::Unreachable(reason),
        };
        match fetched.status {
            StatusCode::OK => {}
            StatusCode::NOT_FOUND | StatusCode::GONE => return ListingOutcome::NotListed,
            other => return ListingOutcome::Unreachable(format!("status_{}", other.as_u16())),
        }
        let Ok(body) = canonical::parse_strict(&fetched.body) else {
            return ListingOutcome::Invalid("listing_invalid_json");
        };
        check_listing(&body, server_name, space_id)
    }
}

impl ListingSource for ListingFetcher {
    fn check_server<'a>(&'a self, server_name: &'a str) -> BoxFuture<'a, ServerCheck> {
        Box::pin(self.check(server_name))
    }

    fn fetch_listing<'a>(
        &'a self,
        server_name: &'a str,
        space_id: &'a str,
    ) -> BoxFuture<'a, ListingOutcome> {
        Box::pin(self.pull(server_name, space_id))
    }
}

/// Whether a `/version` body lists the feature `listing`.
pub fn serves_listings(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body).is_ok_and(|v| {
        v.get("features")
            .and_then(Value::as_array)
            .is_some_and(|f| f.iter().any(|x| x.as_str() == Some(FEATURE_LISTING)))
    })
}

/// Checks a listing response body: `{v, card, create_event, ask_sha256}`. A hash that is
/// none is left out: the community can be listed without it.
pub fn check_listing(body: &Value, server_name: &str, space_id: &str) -> ListingOutcome {
    if !body
        .get("v")
        .and_then(Value::as_i64)
        .is_some_and(|v| v >= 1)
    {
        return ListingOutcome::Invalid("listing_invalid");
    }
    let Some(create_event) = body.get("create_event") else {
        return ListingOutcome::Invalid("listing_invalid");
    };
    if let Err(e) = event::verify_create_event(server_name, space_id, create_event) {
        return ListingOutcome::Invalid(e.reason());
    }
    let Some(card) = body.get("card") else {
        return ListingOutcome::Invalid("listing_invalid");
    };
    let card = match Card::from_listing(card, server_name, space_id) {
        Ok(card) => card,
        Err(e) => return ListingOutcome::Invalid(e.reason()),
    };
    let ask_sha256 = body
        .get("ask_sha256")
        .and_then(Value::as_str)
        .filter(|hash| ids::is_b64url_32(hash))
        .map(str::to_owned);
    ListingOutcome::Listed(Listing { card, ask_sha256 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_bodies() {
        assert!(serves_listings(
            br#"{"v":1,"module_version":"0.1.0","features":["reports","listing"]}"#
        ));
        assert!(!serves_listings(
            br#"{"v":1,"module_version":"0.1.0","features":["reports"]}"#
        ));
        assert!(!serves_listings(br#"{"v":1,"features":"listing"}"#));
        assert!(!serves_listings(
            br#"{"errcode":"M_UNRECOGNIZED","error":"Unrecognized request"}"#
        ));
        assert!(!serves_listings(b"<html>not json</html>"));
    }
}
