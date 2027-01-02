// SPDX-License-Identifier: AGPL-3.0-only

//! Errors of the HTTP API, in the Matrix error structure (`Error` in
//! contracts/http/common.yaml). U社 codes take their HTTP status from the
//! generated registry, so the two cannot drift apart.

use axum::Json;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Map, Value};

use crate::error_codes;
use crate::store::ChangeError;

#[derive(Debug, Clone, PartialEq)]
pub struct ApiError {
    pub status: StatusCode,
    pub errcode: &'static str,
    pub message: &'static str,
    pub params: Map<String, Value>,
    /// Only with `M_LIMIT_EXCEEDED`; also sent as `Retry-After`.
    pub retry_after_ms: Option<u64>,
}

impl ApiError {
    fn new(status: StatusCode, errcode: &'static str, message: &'static str) -> Self {
        ApiError {
            status,
            errcode,
            message,
            params: Map::new(),
            retry_after_ms: None,
        }
    }

    /// A registered `USIR_` code.
    pub fn usir(code: &'static str, message: &'static str) -> Self {
        let status = error_codes::ALL
            .iter()
            .find(|e| e.code == code)
            .and_then(|e| StatusCode::from_u16(e.http).ok())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        ApiError::new(status, code, message)
    }

    /// Adds a parameter registered with the code as a top-level field.
    pub fn with_param(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.params.insert(key.to_owned(), value.into());
        self
    }

    pub fn rejected(reason: &str) -> Self {
        ApiError::usir(
            error_codes::USIR_DIRECTORY_REJECTED,
            "the directory refuses this community or server",
        )
        .with_param("reason", reason)
    }

    pub fn limit_exceeded(retry_after_ms: u64) -> Self {
        let mut e = ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "M_LIMIT_EXCEEDED",
            "too many requests",
        );
        e.retry_after_ms = Some(retry_after_ms);
        e
    }

    pub fn bad_json(message: &'static str) -> Self {
        ApiError::new(StatusCode::BAD_REQUEST, "M_BAD_JSON", message)
    }

    pub fn not_json() -> Self {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "M_NOT_JSON",
            "the body is not JSON",
        )
    }

    pub fn missing_param(message: &'static str) -> Self {
        ApiError::new(StatusCode::BAD_REQUEST, "M_MISSING_PARAM", message)
    }

    pub fn invalid_param(message: &'static str) -> Self {
        ApiError::new(StatusCode::BAD_REQUEST, "M_INVALID_PARAM", message)
    }

    pub fn not_found() -> Self {
        ApiError::new(StatusCode::NOT_FOUND, "M_NOT_FOUND", "not found")
    }

    pub fn unrecognized() -> Self {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "M_UNRECOGNIZED",
            "unrecognized request",
        )
    }

    pub fn method_not_allowed() -> Self {
        ApiError::new(
            StatusCode::METHOD_NOT_ALLOWED,
            "M_UNRECOGNIZED",
            "method not allowed",
        )
    }

    pub fn too_large() -> Self {
        ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "M_TOO_LARGE",
            "request body too large",
        )
    }

    /// The directory itself has a problem, usually its database. Details go
    /// to the log, never to the caller.
    pub fn unavailable() -> Self {
        ApiError::usir(
            error_codes::USIR_DIRECTORY_UNAVAILABLE,
            "the directory is temporarily unavailable",
        )
    }
}

/// A path that is not UTF-8 once decoded.
impl From<PathRejection> for ApiError {
    fn from(_: PathRejection) -> Self {
        ApiError::invalid_param("the path is malformed")
    }
}

/// A parameter that comes twice, for example.
impl From<QueryRejection> for ApiError {
    fn from(_: QueryRejection) -> Self {
        ApiError::invalid_param("the query is malformed")
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!(error = %e, "database error");
        ApiError::unavailable()
    }
}

impl From<ChangeError> for ApiError {
    fn from(e: ChangeError) -> Self {
        match e {
            ChangeError::Stale => ApiError::usir(
                error_codes::USIR_DIRECTORY_CHANGED,
                "it has been changed since it was read",
            ),
            ChangeError::Database(e) => e.into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = self.params;
        body.insert("errcode".into(), Value::from(self.errcode));
        body.insert("error".into(), Value::from(self.message));
        if let Some(ms) = self.retry_after_ms {
            body.insert("retry_after_ms".into(), Value::from(ms));
        }
        let mut response = (self.status, Json(Value::Object(body))).into_response();
        if let Some(ms) = self.retry_after_ms {
            let seconds = ms.div_ceil(1000).max(1);
            if let Ok(v) = HeaderValue::from_str(&seconds.to_string()) {
                response.headers_mut().insert(header::RETRY_AFTER, v);
            }
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_codes_take_their_status_from_the_registry() {
        assert_eq!(ApiError::rejected("x").status, StatusCode::FORBIDDEN);
        assert_eq!(
            ApiError::unavailable().status,
            StatusCode::SERVICE_UNAVAILABLE
        );
        let e = ApiError::usir(error_codes::USIR_DIRECTORY_ASSERTION_INVALID, "m");
        assert_eq!(e.status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            ApiError::usir(error_codes::USIR_DIRECTORY_NOT_LISTED, "m").status,
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn limit_exceeded_carries_retry_after() {
        let response = ApiError::limit_exceeded(1500).into_response();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok()),
            Some("2")
        );
    }
}
