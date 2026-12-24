// SPDX-License-Identifier: AGPL-3.0-only

//! Requests to the homeserver without the SDK's client, of what works beside
//! the app ([`crate::MatrixReader`], [`crate::MatrixWatch`]).

use matrix_sdk::reqwest::{Error, RequestBuilder, Url};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use usir_types::{Result, UsirError};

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
