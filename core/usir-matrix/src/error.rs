// SPDX-License-Identifier: AGPL-3.0-only

//! Turns matrix-sdk errors into [`UsirError`].
//!
//! The code is the server's `errcode` when there is one (a Matrix code such
//! as `M_FORBIDDEN`, or a `USIR_` code a Synapse callback returned), the kind
//! follows the HTTP status. The message names the step, the status and the
//! code, never the server's error text, URLs or anything from the request,
//! so it cannot carry tokens, content or addresses.

use matrix_sdk::ruma::api::error::{ErrorBody, ErrorKind as RumaErrorKind, RetryAfter};
use matrix_sdk::{Error, HttpError};
use usir_types::{ErrorKind, UsirError};

/// An error from a call into the SDK during `step`.
pub(crate) fn sdk(step: &str, err: Error) -> UsirError {
    match err {
        Error::Http(http) => http_error(step, &http),
        Error::AuthenticationRequired => UsirError::no_session(),
        other => UsirError::internal(format!("{step}: {other}")),
    }
}

/// An error from a request the SDK sent during `step`.
pub(crate) fn http_error(step: &str, err: &HttpError) -> UsirError {
    if let Some(api) = err.as_client_api_error() {
        let status = api.status_code.as_u16();
        let code = match &api.body {
            ErrorBody::Standard(body) => body.kind.errcode().to_string(),
            ErrorBody::Json(json) => json
                .get("errcode")
                .and_then(|c| c.as_str())
                .unwrap_or("M_UNKNOWN")
                .to_owned(),
            _ => "M_UNKNOWN".to_owned(),
        };
        let mut error = UsirError::new(
            ErrorKind::from_http_status(status),
            code.clone(),
            format!("{step}: HTTP {status} {code}"),
        );
        if let Some(RumaErrorKind::LimitExceeded(data)) = api.error_kind()
            && let Some(RetryAfter::Delay(delay)) = data.retry_after
        {
            error = error.with_retry_after_ms(u64::try_from(delay.as_millis()).unwrap_or(u64::MAX));
        }
        return error;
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
    use super::*;

    #[test]
    fn errors_without_a_session_are_unauthorized() {
        let err = sdk("sync", Error::AuthenticationRequired);
        assert_eq!(err.kind, ErrorKind::Unauthorized);
    }
}
