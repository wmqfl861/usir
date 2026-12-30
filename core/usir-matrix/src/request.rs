// SPDX-License-Identifier: AGPL-3.0-only

//! Requests to the homeserver without the SDK's client: files
//! ([`crate::media`]), what works beside the app ([`crate::MatrixReader`],
//! [`crate::MatrixWatch`], [`crate::MatrixPushers`]), and any others
//! ([`Requests`]).

use std::time::Duration;

use matrix_sdk::reqwest::header::CONTENT_TYPE;
use matrix_sdk::reqwest::{Client, Error, Method, RequestBuilder, Response, Url, redirect, tls};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use usir_types::tls::is_about_the_date;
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
        Ok(Self {
            http: client(WITHIN)?,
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
        let url = address(&self.homeserver_url, ["client", "v3"], path, query)?;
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

/// Gives up an answer that takes longer than `within`.
pub(crate) fn client(within: Duration) -> Result<Client> {
    Client::builder()
        .user_agent("usir")
        .min_tls_version(tls::Version::TLS_1_2)
        .timeout(within)
        .redirect(redirect::Policy::none())
        .build()
        .map_err(|_| UsirError::internal("requests: no client"))
}

/// Where `path` is in one of the APIs of a homeserver, in this version of it.
pub(crate) fn address(homeserver_url: &str, api: [&str; 2], path: &[&str], query: &[(&str, &str)]) -> Result<Url> {
    let no_address = || UsirError::invalid_input("not the address of a homeserver");
    let mut url = Url::parse(homeserver_url).map_err(|_| no_address())?;
    url.path_segments_mut()
        .map_err(|()| no_address())?
        .pop_if_empty()
        .push("_matrix")
        .extend(api)
        .extend(path);
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    Ok(url)
}

/// Sends `request` and reads at most `most` bytes of the answer. Errors name
/// `step`.
pub(crate) async fn answer<T: DeserializeOwned>(step: &str, request: RequestBuilder, most: usize) -> Result<T> {
    let body = read(step, begin(step, request, most).await?, most).await?;
    serde_json::from_slice(&body).map_err(|_| unreadable(step))
}

/// Sends `request` and returns when the answer begins to come, unless the
/// server refuses: then its reason stands in at most `most` bytes.
pub(crate) async fn begin(step: &str, request: RequestBuilder, most: usize) -> Result<Response> {
    let response = request.send().await.map_err(|e| failed(step, &e))?;
    let status = response.status().as_u16();
    if status == 200 {
        return Ok(response);
    }
    // The status alone says a lot already.
    let body = read(step, response, most).await.unwrap_or_default();
    let fields: Map<String, Value> = serde_json::from_slice(&body).unwrap_or_default();
    Err(UsirError::from_answer(step, status, &fields))
}

async fn read(step: &str, mut response: Response, most: usize) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| failed(step, &e))? {
        if body.len() + chunk.len() > most {
            return Err(UsirError::internal(format!("{step}: the answer is too long")));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The error text can name the server, so it stays out.
pub(crate) fn failed(step: &str, err: &Error) -> UsirError {
    if is_about_the_date(err) {
        return UsirError::certificate_date(format!("{step}: the server's certificate is not good at this time"));
    }
    UsirError::network(format!(
        "{step}: request failed (timeout: {}, connect: {})",
        err.is_timeout(),
        err.is_connect()
    ))
}

pub(crate) fn unreadable(step: &str) -> UsirError {
    UsirError::internal(format!("{step}: the server sent something that cannot be read"))
}
