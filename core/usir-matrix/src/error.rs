// SPDX-License-Identifier: AGPL-3.0-only

//! Turns matrix-sdk errors into [`UsirError`].
//!
//! What the server answered becomes one with [`UsirError::from_answer`]: the
//! code is the server's `errcode` when there is one (a Matrix code such as
//! `M_FORBIDDEN`, or a `USIR_` code a Synapse callback returned). The message
//! names the step, the status and the code, never the server's error text,
//! URLs or anything from the request, so it cannot carry tokens, content or
//! addresses.

use matrix_sdk::ruma::api::error::{ErrorBody, ErrorKind as RumaErrorKind, RetryAfter};
use matrix_sdk::{Error, HttpError};
use serde_json::{Map, Value};
use usir_types::error::codes;
use usir_types::matrix::codes as matrix_codes;
use usir_types::{ErrorKind, UsirError};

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
        other => UsirError::internal(format!("{step}: {other}")),
    }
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
        HttpError::Reqwest(e) => UsirError::network(format!(
            "{step}: request failed (timeout: {}, connect: {})",
            e.is_timeout(),
            e.is_connect()
        )),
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
    use serde_json::json;
    use usir_types::ErrorParams;

    use super::*;

    /// What a request to a server that answers `status` and `body` fails with.
    fn answered(status: u16, body: &Value) -> UsirError {
        let body = serde_json::to_vec(body).expect("JSON");
        let response = http::Response::builder().status(status).body(body.as_slice());
        let error = RumaError::from_http_response(response.expect("a response"));
        let error = FromHttpResponseError::Server(UiaaResponse::MatrixError(error));
        http_error("test", &HttpError::Api(Box::new(error)))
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
