// SPDX-License-Identifier: AGPL-3.0-only

//! The one error type of every interface.
//!
//! [`UsirError`] carries an open error code, a small closed [`ErrorKind`],
//! debug information and the time after which retrying may succeed. The kind
//! decides how the app retries and what it tells the user; the code says what
//! exactly went wrong and selects the text. C1 mirrors this type for Dart.
//!
//! Error codes are strings:
//! - server codes registered in `contracts/errors/` (generated into
//!   [`error_codes`](crate::error_codes) by `tools/gen_constants.py`), taken
//!   over unchanged, also when a Synapse callback returns them in
//!   `org.usir.errcode`;
//! - Matrix codes such as `M_FORBIDDEN` or `M_LIMIT_EXCEEDED`;
//! - client codes `USIR_<MODULE>_<NAME>`, defined in the module that returns
//!   them. A client code never reuses a server code. The codes every module
//!   may return are in [`codes`].

use std::fmt;

use serde::{Deserialize, Serialize};

/// Closed category of an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// The network or the server could not be reached.
    Network,
    /// The server was reached but cannot serve right now.
    Unavailable,
    /// Too many requests; `retry_after_ms` says when to try again.
    RateLimited,
    /// No session, or the session expired or was logged out.
    Unauthorized,
    /// The account may not do this.
    Forbidden,
    /// The thing asked for does not exist.
    NotFound,
    /// Conflicts with the current state, for example it already exists.
    Conflict,
    /// The request itself is invalid.
    InvalidInput,
    /// Not supported by this implementation or version.
    Unsupported,
    /// Cancelled by the caller.
    Cancelled,
    /// A bug or a state that should not happen.
    Internal,
}

impl ErrorKind {
    /// The kind for an HTTP status code of a failed request.
    pub fn from_http_status(status: u16) -> Self {
        match status {
            400 | 413 | 422 => Self::InvalidInput,
            401 => Self::Unauthorized,
            403 => Self::Forbidden,
            404 => Self::NotFound,
            409 => Self::Conflict,
            429 => Self::RateLimited,
            500..=599 => Self::Unavailable,
            _ => Self::Internal,
        }
    }

    /// Whether retrying the same request later can succeed.
    pub fn is_retryable(self) -> bool {
        matches!(self, Self::Network | Self::Unavailable | Self::RateLimited)
    }
}

/// Error codes that every module may return.
pub mod codes {
    /// The implementation does not support this request.
    pub const UNSUPPORTED: &str = "USIR_CLIENT_UNSUPPORTED";
    /// A bug or a state that should not happen.
    pub const INTERNAL: &str = "USIR_CLIENT_INTERNAL";
    /// The request is invalid.
    pub const INVALID_INPUT: &str = "USIR_CLIENT_INVALID_INPUT";
    /// The thing asked for does not exist.
    pub const NOT_FOUND: &str = "USIR_CLIENT_NOT_FOUND";
    /// The network or the server could not be reached.
    pub const NETWORK: &str = "USIR_CLIENT_NETWORK";
    /// The operation was cancelled.
    pub const CANCELLED: &str = "USIR_CLIENT_CANCELLED";
    /// The channel, stream or session is closed.
    pub const CLOSED: &str = "USIR_CLIENT_CLOSED";
    /// There is no logged-in session.
    pub const NO_SESSION: &str = "USIR_CLIENT_NO_SESSION";
    /// The operation did not complete in time.
    pub const TIMEOUT: &str = "USIR_CLIENT_TIMEOUT";

    /// Matrix error codes that the fakes return like a real homeserver.
    /// The real implementation passes on whatever code the server sent.
    pub const M_FORBIDDEN: &str = "M_FORBIDDEN";
    /// See [`M_FORBIDDEN`].
    pub const M_NOT_FOUND: &str = "M_NOT_FOUND";
    /// See [`M_FORBIDDEN`].
    pub const M_UNKNOWN_TOKEN: &str = "M_UNKNOWN_TOKEN";
    /// See [`M_FORBIDDEN`].
    pub const M_LIMIT_EXCEEDED: &str = "M_LIMIT_EXCEEDED";
    /// See [`M_FORBIDDEN`]. Synapse answers with it (403) when a banned
    /// account is invited.
    pub const M_BAD_STATE: &str = "M_BAD_STATE";
    /// See [`M_FORBIDDEN`].
    pub const M_INVALID_PARAM: &str = "M_INVALID_PARAM";
    /// See [`M_FORBIDDEN`]. A profile field name over 255 bytes.
    pub const M_KEY_TOO_LARGE: &str = "M_KEY_TOO_LARGE";
    /// See [`M_FORBIDDEN`]. A profile of more than 64 KiB as JSON.
    pub const M_PROFILE_TOO_LARGE: &str = "M_PROFILE_TOO_LARGE";
}

/// The error type of every interface.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsirError {
    /// Category, for retry and presentation.
    pub kind: ErrorKind,
    /// Error code, see the module documentation.
    pub code: String,
    /// Debug information for developers, never shown to users. It must not
    /// contain message content, keys, tokens, IP addresses, phone numbers or
    /// email addresses.
    pub message: String,
    /// Retrying may succeed after this many milliseconds.
    pub retry_after_ms: Option<u64>,
}

impl UsirError {
    /// A new error.
    pub fn new(kind: ErrorKind, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind,
            code: code.into(),
            message: message.into(),
            retry_after_ms: None,
        }
    }

    /// The same error with a retry time.
    pub fn with_retry_after_ms(mut self, retry_after_ms: u64) -> Self {
        self.retry_after_ms = Some(retry_after_ms);
        self
    }

    /// The implementation does not support this request.
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Unsupported, codes::UNSUPPORTED, message)
    }

    /// A bug or a state that should not happen.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, codes::INTERNAL, message)
    }

    /// The request is invalid.
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::InvalidInput, codes::INVALID_INPUT, message)
    }

    /// The thing asked for does not exist.
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotFound, codes::NOT_FOUND, message)
    }

    /// The network or the server could not be reached.
    pub fn network(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Network, codes::NETWORK, message)
    }

    /// The channel, stream or session is closed.
    pub fn closed(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, codes::CLOSED, message)
    }

    /// There is no logged-in session.
    pub fn no_session() -> Self {
        Self::new(ErrorKind::Unauthorized, codes::NO_SESSION, "not logged in")
    }

    /// Whether retrying the same request later can succeed.
    pub fn is_retryable(&self) -> bool {
        self.kind.is_retryable()
    }
}

impl fmt::Display for UsirError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({:?}): {}", self.code, self.kind, self.message)
    }
}

impl std::error::Error for UsirError {}

/// Result with [`UsirError`].
pub type Result<T, E = UsirError> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_status_maps_to_kind() {
        assert_eq!(ErrorKind::from_http_status(429), ErrorKind::RateLimited);
        assert_eq!(ErrorKind::from_http_status(503), ErrorKind::Unavailable);
        assert_eq!(ErrorKind::from_http_status(403), ErrorKind::Forbidden);
        assert_eq!(ErrorKind::from_http_status(418), ErrorKind::Internal);
    }

    #[test]
    fn display_has_code_and_kind() {
        let err = UsirError::not_found("room").with_retry_after_ms(5);
        assert_eq!(err.to_string(), "USIR_CLIENT_NOT_FOUND (NotFound): room");
        assert!(!err.is_retryable());
        assert!(UsirError::network("down").is_retryable());
    }

    #[test]
    fn client_codes_never_reuse_a_server_code() {
        let client = [
            codes::UNSUPPORTED,
            codes::INTERNAL,
            codes::INVALID_INPUT,
            codes::NOT_FOUND,
            codes::NETWORK,
            codes::CANCELLED,
            codes::CLOSED,
            codes::NO_SESSION,
            codes::TIMEOUT,
        ];
        for info in crate::error_codes::ALL {
            assert!(!info.code.starts_with("USIR_CLIENT_"), "{}", info.code);
            assert!(!client.contains(&info.code), "{}", info.code);
        }
    }

    #[test]
    fn serializes_kind_in_snake_case() {
        let json = serde_json::to_value(UsirError::unsupported("x")).unwrap();
        assert_eq!(json["kind"], "unsupported");
        assert_eq!(json["code"], codes::UNSUPPORTED);
    }
}
