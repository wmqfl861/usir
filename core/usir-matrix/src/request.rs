// SPDX-License-Identifier: AGPL-3.0-only

//! Requests to the homeserver without the SDK's client, of what works beside
//! the app ([`crate::MatrixReader`], [`crate::MatrixWatch`]), and any others
//! ([`Requests`]).

use std::time::Duration;

use matrix_sdk::reqwest::header::CONTENT_TYPE;
use matrix_sdk::reqwest::{Client, Error, Method, RequestBuilder, Url, redirect, tls};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use usir_types::{Result, UsirError};

/// How long an answer to [`Requests`] may take.
const WITHIN: Duration = Duration::from_secs(30);

/// The most bytes of one: a page of events, each with at most 65,536 bytes.
const MOST: usize = 8 * 1024 * 1024;

/// Asks the homeserver for things that the app itself never does, for the
/// measuring app (`usir-measure`).
pub struct Requests {
    http: Client,
    homeserver_url: String,
    access_token: Option<String>,
}

impl Requests {
    /// With the login that `access_token` is of, or without one.
    pub fn new(homeserver_url: &str, access_token: Option<&str>) -> Result<Self> {
        let http = Client::builder()
            .user_agent("usir")
            .min_tls_version(tls::Version::TLS_1_2)
            .timeout(WITHIN)
            .redirect(redirect::Policy::none())
            .build()
            .map_err(|_| UsirError::internal("requests: no client"))?;
        Ok(Self {
            http,
            homeserver_url: homeserver_url.to_owned(),
            access_token: access_token.map(str::to_owned),
        })
    }

    /// `GET /_matrix/client/v3/…`.
    pub async fn get(&self, path: &[&str], query: &[(&str, &str)]) -> Result<Value> {
        self.ask(Method::GET, path, query, None).await
    }

    /// `POST`, with `body`.
    pub async fn post(&self, path: &[&str], query: &[(&str, &str)], body: &Value) -> Result<Value> {
        self.ask(Method::POST, path, query, Some(body)).await
    }

    /// `PUT`, with `body`.
    pub async fn put(&self, path: &[&str], query: &[(&str, &str)], body: &Value) -> Result<Value> {
        self.ask(Method::PUT, path, query, Some(body)).await
    }

    async fn ask(&self, method: Method, path: &[&str], query: &[(&str, &str)], body: Option<&Value>) -> Result<Value> {
        let url = address(&self.homeserver_url, "v3", path, query)?;
        let mut request = self.http.request(method, url);
        if let Some(token) = &self.access_token {
            request = request.bearer_auth(token);
        }
        if let Some(body) = body {
            request = request.header(CONTENT_TYPE, "application/json").body(body.to_string());
        }
        // Not the path: it names rooms.
        answer(path[0], request, MOST).await
    }
}

/// Where `path` is in this version of the client API of a homeserver.
pub(crate) fn address(homeserver_url: &str, version: &str, path: &[&str], query: &[(&str, &str)]) -> Result<Url> {
    let no_address = || UsirError::invalid_input("not the address of a homeserver");
    let mut url = Url::parse(homeserver_url).map_err(|_| no_address())?;
    url.path_segments_mut()
        .map_err(|()| no_address())?
        .pop_if_empty()
        .extend(["_matrix", "client", version])
        .extend(path);
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    Ok(url)
}

/// Sends `request` and reads at most `most` bytes of the answer. Errors name
/// `step`.
pub(crate) async fn answer<T: DeserializeOwned>(step: &str, request: RequestBuilder, most: usize) -> Result<T> {
    let mut response = request.send().await.map_err(|e| failed(step, &e))?;
    let status = response.status().as_u16();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| failed(step, &e))? {
        if body.len() + chunk.len() > most {
            return Err(UsirError::internal(format!("{step}: the answer is too long")));
        }
        body.extend_from_slice(&chunk);
    }
    if status != 200 {
        let fields: Map<String, Value> = serde_json::from_slice(&body).unwrap_or_default();
        return Err(UsirError::from_answer(step, status, &fields));
    }
    serde_json::from_slice(&body).map_err(|_| unreadable(step))
}

/// The error text can name the server, so it stays out.
fn failed(step: &str, err: &Error) -> UsirError {
    UsirError::network(format!(
        "{step}: request failed (timeout: {}, connect: {})",
        err.is_timeout(),
        err.is_connect()
    ))
}

pub(crate) fn unreadable(step: &str) -> UsirError {
    UsirError::internal(format!("{step}: the server sent something that cannot be read"))
}
