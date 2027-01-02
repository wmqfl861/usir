// SPDX-License-Identifier: AGPL-3.0-only

//! Turns matrix-sdk errors into [`UsirError`].
//!
//! What the server answered becomes one with [`UsirError::from_answer`]: the
//! code is the server's `errcode` when there is one (a Matrix code such as
//! `M_FORBIDDEN`, or a `USIR_` code a Synapse callback returned). The message
//! names the step, the status and the code, never the server's error text,
//! URLs or anything from the request, so it cannot carry tokens, content or
//! addresses.

use std::error::Error as StdError;
use std::iter;

use matrix_sdk::ruma::api::error::{ErrorBody, ErrorKind as RumaErrorKind, RetryAfter};
use matrix_sdk::{Error, HttpError};
use rusqlite::ErrorCode;
use rusqlite::ffi::{Error as SqliteError, SQLITE_IOERR_CORRUPTFS, SQLITE_IOERR_READ, SQLITE_IOERR_SHMSIZE};
use serde_json::{Map, Value};
use usir_types::archive::codes as archive_codes;
use usir_types::error::codes;
use usir_types::matrix::codes as matrix_codes;
use usir_types::{ErrorKind, UsirError};

use crate::request::failed;

/// The start of Synapse's text when a restricted join rule refuses a join
/// (`synapse/handlers/event_auth.py`, 403 `M_FORBIDDEN`). Only compared,
/// never passed on.
const RESTRICTED_JOIN_TEXT: &str = "You do not belong to any of the required rooms";

/// An error from a call into the SDK during `step`.
pub(crate) fn sdk(step: &str, err: Error) -> UsirError {
    match err {
        Error::Http(http) => http_error(step, &http),
        Error::AuthenticationRequired => UsirError::no_session(),
        // As the server says it, which the SDK does not ask then.
        Error::WrongRoomState(state) => {
            UsirError::new(ErrorKind::Forbidden, codes::M_FORBIDDEN, format!("{step}: {state}"))
        }
        // Its stores, most of the time.
        other => stores_error(step, &other),
    }
}

/// An error of the SDK's stores during `step`. Those that pass without anything
/// being wrong with the stores get the code that the archive has for them, and
/// what SQLite cannot read [`matrix_codes::STORES_DAMAGED`].
pub(crate) fn stores_error(step: &str, err: &(dyn StdError + 'static)) -> UsirError {
    let message = format!("{step}: {err}");
    // The SDK wraps what SQLite says more than once.
    let sqlite = iter::successors(Some(err), |&err| err.source()).find_map(|err| err.downcast_ref::<SqliteError>());
    let (kind, code) = match sqlite.map(|err| (err.code, err.extended_code)) {
        // The second is for the file that the connections share, which is made
        // anew with the first one.
        Some((ErrorCode::DiskFull, _) | (_, SQLITE_IOERR_SHMSIZE)) => {
            (ErrorKind::Conflict, archive_codes::STORAGE_FULL)
        }
        Some((ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked, _)) => (ErrorKind::Unavailable, archive_codes::BUSY),
        // The last two are what the storage itself says of a part of the file
        // that it has lost.
        Some(
            (ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt, _) | (_, SQLITE_IOERR_READ | SQLITE_IOERR_CORRUPTFS),
        ) => (ErrorKind::Internal, matrix_codes::STORES_DAMAGED),
        _ => return UsirError::internal(message),
    };
    UsirError::new(kind, code, message)
}

/// Whether the SDK's stores only failed with `err` because there is no space,
/// or somebody else is at them: later they work again.
pub(crate) fn passes(err: &(dyn StdError + 'static)) -> bool {
    let code = stores_error("", err).code;
    [archive_codes::STORAGE_FULL, archive_codes::BUSY].contains(&code.as_str())
}

/// An error of a message that did not go, before anything of it could reach
/// the server: without an answer from the network it is
/// [`matrix_codes::NOT_SENT`].
pub(crate) fn not_sent(error: UsirError) -> UsirError {
    if error.kind != ErrorKind::Network {
        return error;
    }
    UsirError {
        code: matrix_codes::NOT_SENT.to_owned(),
        ..error
    }
}

/// Whether there was no connection for the request that failed, so that the
/// server has nothing of it.
pub(crate) fn never_connected(err: &Error) -> bool {
    matches!(err, Error::Http(http) if matches!(&**http, HttpError::Reqwest(e) if e.is_connect()))
}

/// An error of joining a room during `step`: a refusal by a restricted join
/// rule gets [`matrix_codes::RESTRICTED_JOIN_DENIED`], anything else is
/// [`sdk`]'s.
pub(crate) fn join_error(step: &str, err: Error) -> UsirError {
    if restricted_join_denied(&err) {
        return UsirError::new(
            ErrorKind::Forbidden,
            matrix_codes::RESTRICTED_JOIN_DENIED,
            format!("{step}: the account is in none of the rooms the join rule names"),
        );
    }
    sdk(step, err)
}

fn restricted_join_denied(err: &Error) -> bool {
    let Error::Http(http) = err else {
        return false;
    };
    let Some(api) = http.as_client_api_error() else {
        return false;
    };
    api.status_code.as_u16() == 403
        && matches!(&api.body, ErrorBody::Standard(body)
            if body.kind.errcode().as_str() == "M_FORBIDDEN" && body.message.starts_with(RESTRICTED_JOIN_TEXT))
}

/// An error from a request the SDK sent during `step`.
pub(crate) fn http_error(step: &str, err: &HttpError) -> UsirError {
    if let Some(api) = err.as_client_api_error() {
        return UsirError::from_answer(step, api.status_code.as_u16(), &fields(&api.body));
    }
    match err {
        HttpError::Reqwest(e) => failed(step, e),
        HttpError::Cached(inner) => http_error(step, inner),
        other => UsirError::internal(format!("{step}: {}", describe(other))),
    }
}

/// The fields of an error answer, as far as ruma kept them: the code, when to
/// try again, and what comes with a code that ruma does not know, as all of
/// ours are.
fn fields(body: &ErrorBody) -> Map<String, Value> {
    match body {
        ErrorBody::Standard(body) => {
            let mut fields = body.kind.custom_json_data().cloned().unwrap_or_default();
            fields.insert("errcode".into(), body.kind.errcode().as_str().into());
            match &body.kind {
                RumaErrorKind::LimitExceeded(data) => {
                    if let Some(RetryAfter::Delay(delay)) = data.retry_after {
                        let ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
                        fields.insert("retry_after_ms".into(), ms.into());
                    }
                }
                RumaErrorKind::UnknownToken(data) if data.soft_logout => {
                    fields.insert("soft_logout".into(), true.into());
                }
                _ => {}
            }
            fields
        }
        ErrorBody::Json(Value::Object(fields)) => fields.clone(),
        _ => Map::new(),
    }
}

/// A short description without URLs: the Display of a request error can
/// contain one.
fn describe(err: &HttpError) -> &'static str {
    match err {
        HttpError::Api(_) => "unexpected response",
        HttpError::IntoHttp(_) => "could not build the request",
        HttpError::RefreshToken(_) => "could not refresh the access token",
        _ => "request failed",
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::api::EndpointError;
    use matrix_sdk::ruma::api::client::uiaa::UiaaResponse;
    use matrix_sdk::ruma::api::error::{Error as RumaError, FromHttpResponseError};
    use matrix_sdk::ruma::exports::http;
    use matrix_sdk_base::StoreError;
    use matrix_sdk_base::crypto::OlmError;
    use matrix_sdk_base::crypto::store::CryptoStoreError;
    use rusqlite::ffi::{SQLITE_BUSY, SQLITE_CANTOPEN, SQLITE_CORRUPT, SQLITE_FULL, SQLITE_LOCKED, SQLITE_NOTADB};
    use serde_json::json;
    use usir_types::ErrorParams;

    use super::*;
    use crate::{MatrixClient, MatrixConfig};

    /// What a request to a server that answers `status` and `body` fails with.
    fn answered(status: u16, body: &Value) -> UsirError {
        let body = serde_json::to_vec(body).expect("JSON");
        let response = http::Response::builder().status(status).body(body.as_slice());
        let error = RumaError::from_http_response(response.expect("a response"));
        let error = FromHttpResponseError::Server(UiaaResponse::MatrixError(error));
        http_error("test", &HttpError::Api(Box::new(error)))
    }

    #[test]
    fn stores_that_open_later_are_told_from_damaged_ones() {
        let said = |code| {
            let said = rusqlite::Error::SqliteFailure(SqliteError::new(code), None);
            let error = stores_error("test", &StoreError::backend(said));
            (error.kind, error.code)
        };
        for code in [SQLITE_FULL, SQLITE_IOERR_SHMSIZE] {
            let full = (ErrorKind::Conflict, archive_codes::STORAGE_FULL.to_owned());
            assert_eq!(said(code), full, "{code}");
        }
        for code in [SQLITE_BUSY, SQLITE_LOCKED] {
            let busy = (ErrorKind::Unavailable, archive_codes::BUSY.to_owned());
            assert_eq!(said(code), busy, "{code}");
        }
        for code in [SQLITE_CORRUPT, SQLITE_NOTADB, SQLITE_IOERR_READ, SQLITE_IOERR_CORRUPTFS] {
            let damaged = (ErrorKind::Internal, matrix_codes::STORES_DAMAGED.to_owned());
            assert_eq!(said(code), damaged, "{code}");
        }
        let other = (ErrorKind::Internal, codes::INTERNAL.to_owned());
        assert_eq!(said(SQLITE_CANTOPEN), other);
    }

    #[test]
    fn a_call_says_that_the_phone_is_full() {
        let full = || CryptoStoreError::backend(rusqlite::Error::SqliteFailure(SqliteError::new(SQLITE_FULL), None));
        let errors = [
            full().into(),
            OlmError::Store(full()).into(),
            StoreError::backend(full()).into(),
        ];
        for error in errors {
            let error = sdk("test", error);
            assert_eq!(error.code, archive_codes::STORAGE_FULL, "{error}");
        }
        let other = sdk("test", Error::NoOlmMachine);
        assert_eq!(
            (other.kind, other.code.as_str()),
            (ErrorKind::Internal, codes::INTERNAL)
        );
    }

    /// Through all that the SDK wraps it in, which can change with every
    /// version. Here another process holds one of the stores.
    #[tokio::test]
    async fn the_sdk_passes_on_what_sqlite_says() {
        let dir = tempfile::tempdir().expect("a directory");
        let other = rusqlite::Connection::open(dir.path().join("matrix-sdk-crypto.sqlite3"));
        let other = other.expect("open one of the stores");
        other.execute_batch("BEGIN EXCLUSIVE").expect("lock it");
        let config = MatrixConfig::new("https://hs1.usir.test", dir.path());
        let refused = MatrixClient::new(config, &[7; 32]).await.err().expect("it is locked");
        assert_eq!(refused.code, archive_codes::BUSY, "{refused}");
    }

    /// What Synapse answers when a callback of ours refuses something
    /// (`contracts/errors/README.md`): the code and every parameter arrive,
    /// through the types that the SDK reads answers with.
    #[test]
    fn refusals_of_callbacks_arrive_whole() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../contracts/testvectors/errors/callback.json"
        );
        let vectors: Value = serde_json::from_slice(&std::fs::read(path).expect("read")).expect("JSON");
        let cases = vectors["cases"].as_array().expect("cases");
        assert!(!cases.is_empty());
        for case in cases {
            let id = &case["id"];
            let status = case["status"].as_u64().and_then(|status| u16::try_from(status).ok());
            let status = status.expect("a status");
            let response = http::Response::builder()
                .status(status)
                .body(serde_json::to_vec(&case["response"]).expect("JSON"));
            let response = response.expect("a response");
            let (parts, body) = response.into_parts();
            let read = RumaError::from_http_response(http::Response::from_parts(parts, body.as_slice()));
            let mut read = fields(&read.body);
            let code = read.remove("errcode").expect("a code");
            assert_eq!(code, case["expect"]["errcode"], "{id}");
            assert_eq!(Value::Object(read), case["expect"]["params"], "{id}");

            let error = answered(status, &case["response"]);
            assert_eq!(error.code, case["expect"]["errcode"], "{id}");
            let retry = case["expect"]["params"]["retry_in_ms"].as_u64();
            assert_eq!(error.retry_after_ms, retry, "{id}");
        }
    }

    #[test]
    fn answers_of_every_shape_become_errors() {
        let limited = answered(
            429,
            &json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "a user's words", "retry_after_ms": 1500 }),
        );
        assert_eq!(
            (limited.kind, limited.retry_after_ms),
            (ErrorKind::RateLimited, Some(1500))
        );
        assert_eq!(limited.message, "test: HTTP 429 M_LIMIT_EXCEEDED");

        for (left, expected) in [(json!(true), Some(true)), (json!(false), None)] {
            let over = answered(
                401,
                &json!({ "errcode": "M_UNKNOWN_TOKEN", "error": "over", "soft_logout": left }),
            );
            assert!(over.is_login_over());
            assert_eq!(over.params.and_then(|params| params.soft_logout), expected);
        }

        let full = answered(
            403,
            &json!({ "errcode": "USIR_COMMUNITY_LIMIT_EXCEEDED", "error": "full", "limit": "members", "max": 500 }),
        );
        let params = ErrorParams {
            limit: Some("members".into()),
            max: Some(500),
            ..ErrorParams::default()
        };
        assert_eq!(
            (full.kind, full.params.as_deref()),
            (ErrorKind::Forbidden, Some(&params))
        );

        // Without the text that Matrix asks for, without a code, and not
        // even an object, as from a proxy in between.
        let bare = answered(409, &json!({ "errcode": "USIR_AUTH_OWNS_COMMUNITIES", "count": 2 }));
        assert_eq!(
            (bare.kind, bare.code.as_str()),
            (ErrorKind::Conflict, "USIR_AUTH_OWNS_COMMUNITIES")
        );
        assert_eq!(bare.params.and_then(|params| params.count), Some(2));
        for body in [json!({ "error": "a user's words" }), json!("a user's words"), json!([])] {
            let error = answered(502, &body);
            assert_eq!((error.kind, error.code.as_str()), (ErrorKind::Unavailable, "M_UNKNOWN"));
            assert_eq!(error.message, "test: HTTP 502 M_UNKNOWN");
        }
    }

    #[test]
    fn errors_without_a_session_are_unauthorized() {
        let err = sdk("sync", Error::AuthenticationRequired);
        assert_eq!(err.kind, ErrorKind::Unauthorized);
    }
}
