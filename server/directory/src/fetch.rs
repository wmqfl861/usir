// SPDX-License-Identifier: AGPL-3.0-only

//! Pulling listings from the community's server.

use std::sync::Arc;

use reqwest::StatusCode;
use serde_json::Value;
use url::Url;

use crate::canonical;
use crate::card::Card;
use crate::discovery::{Discovery, Endpoint};
use crate::event;
use crate::net::{BoxFuture, FetchError};

/// Path prefix of the public API of U社 servers.
const PUBLIC_V1: &str = crate::constants::HTTP_PUBLIC_V1;

/// Result of pulling one listing. Short-lived, one per pull, so the size of
/// the card variant does not matter.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum ListingOutcome {
    /// The listing is valid and the create event checks out.
    Listed(Card),
    /// The server says the community is not listed (404 or 410).
    NotListed,
    /// The server answered with something that cannot be accepted; the
    /// reason is a stable machine-readable string.
    Invalid(&'static str),
    /// The server could not be reached or did not answer properly.
    Unreachable(String),
}

/// Where listings come from: [`ListingFetcher`] in production, a fake in
/// tests of the worker's decisions.
pub trait ListingSource: Send + Sync + 'static {
    fn fetch_listing<'a>(
        &'a self,
        server_name: &'a str,
        space_id: &'a str,
    ) -> BoxFuture<'a, ListingOutcome>;
}

pub struct ListingFetcher {
    discovery: Arc<Discovery>,
}

fn endpoint_url(endpoint: &Endpoint, segments: &[&str]) -> Option<Url> {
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

fn describe(e: &FetchError) -> String {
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
    pub fn new(discovery: Arc<Discovery>) -> Self {
        ListingFetcher { discovery }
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
            .get(&url, endpoint.connect_to.as_deref())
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
    fn fetch_listing<'a>(
        &'a self,
        server_name: &'a str,
        space_id: &'a str,
    ) -> BoxFuture<'a, ListingOutcome> {
        Box::pin(self.pull(server_name, space_id))
    }
}

/// Checks a listing response body: `{v, card, create_event}`.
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
    match Card::from_listing(card, server_name, space_id) {
        Ok(card) => ListingOutcome::Listed(card),
        Err(e) => ListingOutcome::Invalid(e.reason()),
    }
}
