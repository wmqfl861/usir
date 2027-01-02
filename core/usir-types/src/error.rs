// SPDX-License-Identifier: AGPL-3.0-only

//! The one error type of every interface.
//!
//! [`UsirError`] carries an open error code, a small closed [`ErrorKind`],
//! debug information, the time after which retrying may succeed and what the
//! code comes with ([`ErrorParams`]). The kind decides how the app retries
//! and what it tells the user; the code says what exactly went wrong and
//! selects the text. C1 mirrors these types for Dart.
//!
//! [`UsirError::from_answer`] is the one place that turns a server's answer
//! into an error.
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
use serde_json::{Map, Value};

use crate::error_codes;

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
            // 410: it was there, for example a dissolved community.
            404 | 410 => Self::NotFound,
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
    /// The certificate of the server is not good at the time that this phone
    /// has: the date of the phone is wrong, or the certificate has expired.
    /// From here the two look the same. Like without a network, it is worth
    /// another try.
    pub const CERTIFICATE_DATE: &str = "USIR_CLIENT_CERTIFICATE_DATE";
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
    /// See [`M_FORBIDDEN`]. Also for an answer without a code.
    pub const M_UNKNOWN: &str = "M_UNKNOWN";
    /// See [`M_FORBIDDEN`].
    pub const M_INVALID_PARAM: &str = "M_INVALID_PARAM";
    /// See [`M_FORBIDDEN`]. A profile field name over 255 bytes.
    pub const M_KEY_TOO_LARGE: &str = "M_KEY_TOO_LARGE";
    /// See [`M_FORBIDDEN`]. A profile of more than 64 KiB as JSON.
    pub const M_PROFILE_TOO_LARGE: &str = "M_PROFILE_TOO_LARGE";
    /// See [`M_FORBIDDEN`]. Somebody logs in to an account that was deleted.
    pub const M_USER_DEACTIVATED: &str = "M_USER_DEACTIVATED";
    /// See [`M_FORBIDDEN`]. The operator of the server has suspended the
    /// account ([`Suspension`](crate::server_api::Suspension)).
    pub const M_USER_SUSPENDED: &str = "M_USER_SUSPENDED";
    /// See [`M_FORBIDDEN`]. The server does not have what it was asked for:
    /// it is older than this app.
    pub const M_UNRECOGNIZED: &str = "M_UNRECOGNIZED";
    /// The address for a file has one already, or gets it right now.
    pub const M_CANNOT_OVERWRITE_MEDIA: &str = "M_CANNOT_OVERWRITE_MEDIA";
    /// The address for a file is reserved, and nothing is there yet.
    pub const M_NOT_YET_UPLOADED: &str = "M_NOT_YET_UPLOADED";
}

/// What some codes of the server come with, for the text that the app shows.
/// The names are those of the registry (`params` in `contracts/errors/`),
/// which says for each code what they mean; here are those that a text can
/// use. The time to wait is [`UsirError::retry_after_ms`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ErrorParams {
    /// Which limit was reached (`USIR_COMMUNITY_LIMIT_EXCEEDED`), for example
    /// `members`. A newer server may name one that this version does not
    /// know.
    pub limit: Option<String>,
    /// The limit that applies: how many there can be.
    pub max: Option<i64>,
    /// How many tries are left (`USIR_AUTH_CODE_INVALID`).
    pub attempts_left: Option<i64>,
    /// How many there are (`USIR_AUTH_OWNS_COMMUNITIES`).
    pub count: Option<i64>,
    /// Whose space for files is used up (`USIR_MEDIA_QUOTA_EXCEEDED`), for
    /// example `account`.
    pub scope: Option<String>,
    /// How much space there is, in bytes.
    pub limit_bytes: Option<i64>,
    /// How much of it is taken, in bytes.
    pub used_bytes: Option<i64>,
    /// The largest file that the server takes (`USIR_MEDIA_TOO_LARGE`), in
    /// bytes.
    pub max_bytes: Option<i64>,
    /// `Some(true)` with `M_UNKNOWN_TOKEN` when only what the device was
    /// logged in with has ended and the server still has the device: the
    /// operator had everybody log in again. Matrix's own, so not in the
    /// registry.
    pub soft_logout: Option<bool>,
    /// The message that an error is about (`USIR_REPORT_MESSAGE_DIFFERS`), as
    /// its conversation has it. The core library says this, not a server.
    pub message_id: Option<String>,
}

impl ErrorParams {
    /// The parameters among the fields of a server's answer. One that is not
    /// of its type is left out, as if the server had not given it.
    pub fn from_fields(fields: &Map<String, Value>) -> Self {
        let name = |key: &str| {
            let name = fields.get(key)?.as_str()?;
            is_name(name).then(|| name.to_owned())
        };
        let number = |key: &str| fields.get(key)?.as_i64().filter(|number| *number >= 0);
        Self {
            limit: name("limit"),
            max: number("max"),
            attempts_left: number("attempts_left"),
            count: number("count"),
            scope: name("scope"),
            limit_bytes: number("limit_bytes"),
            used_bytes: number("used_bytes"),
            max_bytes: number("max_bytes"),
            soft_logout: (fields.get("soft_logout") == Some(&Value::Bool(true))).then_some(true),
            message_id: None,
        }
    }
}

/// Whether `text` can be a code or the value of a parameter: a short word
/// for programs. What a server sends instead must not get into a log.
fn is_name(text: &str) -> bool {
    (1..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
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
    /// What the code comes with; `None` when that is nothing.
    #[serde(default)]
    pub params: Option<Box<ErrorParams>>,
}

impl UsirError {
    /// A new error.
    pub fn new(kind: ErrorKind, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind,
            code: code.into(),
            message: message.into(),
            retry_after_ms: None,
            params: None,
        }
    }

    /// The same error with a retry time.
    pub fn with_retry_after_ms(mut self, retry_after_ms: u64) -> Self {
        self.retry_after_ms = Some(retry_after_ms);
        self
    }

    /// The same error with what its code comes with.
    pub fn with_params(mut self, params: ErrorParams) -> Self {
        self.params = (params != ErrorParams::default()).then(|| Box::new(params));
        self
    }

    /// The error of a server that answered `status` during `step`, with
    /// these fields in the JSON of its answer (`contracts/errors/README.md`):
    /// `errcode`, when to try again and what the code comes with. Without a
    /// code it is `M_UNKNOWN`. The server's own text is left out, so that the
    /// message can go into a log.
    ///
    /// The kind follows the status. Refusals of Synapse's callbacks always
    /// come with 403: a code that the registry has as one to try again later
    /// is [`ErrorKind::RateLimited`] all the same.
    pub fn from_answer(step: &str, status: u16, fields: &Map<String, Value>) -> Self {
        let code = fields.get("errcode").and_then(Value::as_str);
        let code = code.filter(|code| is_name(code)).unwrap_or(codes::M_UNKNOWN);
        // Our own codes have a field of their own, which every client library
        // leaves alone.
        let retry = match code.starts_with("USIR_") {
            true => "retry_in_ms",
            false => "retry_after_ms",
        };
        let retry_after_ms = fields.get(retry).and_then(Value::as_u64);
        let mut kind = ErrorKind::from_http_status(status);
        let known = error_codes::ALL.iter().find(|info| info.code == code);
        if status == 403 && known.is_some_and(|info| info.retry) {
            kind = ErrorKind::RateLimited;
        }
        let error = Self {
            retry_after_ms,
            ..Self::new(kind, code, format!("{step}: HTTP {status} {code}"))
        };
        error.with_params(ErrorParams::from_fields(fields))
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

    /// See [`codes::CERTIFICATE_DATE`].
    pub fn certificate_date(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Network, codes::CERTIFICATE_DATE, message)
    }

    /// The channel, stream or session is closed.
    pub fn closed(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, codes::CLOSED, message)
    }

    /// There is no logged-in session.
    pub fn no_session() -> Self {
        Self::new(ErrorKind::Unauthorized, codes::NO_SESSION, "not logged in")
    }

    /// The operator of the server has suspended the account
    /// (`M_USER_SUSPENDED`): what the server would refuse for that, and what
    /// it would not get to see.
    pub fn suspended() -> Self {
        let message = "the operator of the server has suspended the account";
        Self::new(ErrorKind::Forbidden, codes::M_USER_SUSPENDED, message)
    }

    /// The server answered that this device's login is over
    /// (`M_UNKNOWN_TOKEN`).
    pub fn is_login_over(&self) -> bool {
        self.code == codes::M_UNKNOWN_TOKEN
    }

    /// The server refused something because its operator has suspended the
    /// account (`M_USER_SUSPENDED`).
    pub fn is_suspended(&self) -> bool {
        self.code == codes::M_USER_SUSPENDED
    }

    /// The server has deleted the file of a claim, or has given it up
    /// (`USIR_MEDIA_CLAIM_EXPIRED`, `USIR_MEDIA_CLAIM_NOT_FOUND`).
    pub fn is_file_gone(&self) -> bool {
        let codes = [
            error_codes::USIR_MEDIA_CLAIM_EXPIRED,
            error_codes::USIR_MEDIA_CLAIM_NOT_FOUND,
        ];
        codes.contains(&&*self.code)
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
    use serde_json::json;

    use super::*;

    #[test]
    fn http_status_maps_to_kind() {
        assert_eq!(ErrorKind::from_http_status(429), ErrorKind::RateLimited);
        assert_eq!(ErrorKind::from_http_status(503), ErrorKind::Unavailable);
        assert_eq!(ErrorKind::from_http_status(403), ErrorKind::Forbidden);
        assert_eq!(ErrorKind::from_http_status(410), ErrorKind::NotFound);
        assert_eq!(ErrorKind::from_http_status(418), ErrorKind::Internal);
    }

    fn answer(status: u16, fields: Value) -> UsirError {
        UsirError::from_answer("test", status, fields.as_object().expect("an object"))
    }

    #[test]
    fn answers_keep_the_code_the_wait_and_the_parameters() {
        let full = answer(
            403,
            json!({ "errcode": "USIR_COMMUNITY_LIMIT_EXCEEDED", "error": "too many", "limit": "members", "max": 500 }),
        );
        assert_eq!(
            (
                full.kind,
                full.code.as_str(),
                full.message.as_str(),
                full.retry_after_ms
            ),
            (
                ErrorKind::Forbidden,
                "USIR_COMMUNITY_LIMIT_EXCEEDED",
                "test: HTTP 403 USIR_COMMUNITY_LIMIT_EXCEEDED",
                None
            )
        );
        let params = ErrorParams {
            limit: Some("members".into()),
            max: Some(500),
            ..ErrorParams::default()
        };
        assert_eq!(full.params.as_deref(), Some(&params));

        let code = answer(400, json!({ "errcode": "USIR_AUTH_CODE_INVALID", "attempts_left": 0 }));
        assert_eq!(code.params.and_then(|params| params.attempts_left), Some(0));

        // A code without parameters has none.
        let gone = answer(410, json!({ "errcode": "USIR_COMMUNITY_DISSOLVED", "error": "gone" }));
        assert_eq!((gone.kind, gone.params), (ErrorKind::NotFound, None));
    }

    #[test]
    fn the_time_to_wait_has_two_names() {
        let ours = answer(
            429,
            json!({ "errcode": "USIR_RELAY_QUOTA_EXCEEDED", "retry_in_ms": 5000 }),
        );
        assert_eq!((ours.kind, ours.retry_after_ms), (ErrorKind::RateLimited, Some(5000)));
        let matrix = answer(429, json!({ "errcode": "M_LIMIT_EXCEEDED", "retry_after_ms": 100 }));
        assert_eq!(
            (matrix.kind, matrix.retry_after_ms),
            (ErrorKind::RateLimited, Some(100))
        );
        // A wrong login passphrase: the wait is about the next one, and
        // trying the same one again does not help.
        let guard = answer(
            401,
            json!({ "errcode": "USIR_AUTH_LOGIN_GUARD_INVALID", "retry_in_ms": 60000 }),
        );
        assert_eq!(
            (guard.kind, guard.retry_after_ms),
            (ErrorKind::Unauthorized, Some(60000))
        );
        // Callbacks answer 403 to everything.
        let requests = answer(
            403,
            json!({ "errcode": "USIR_DM_REQUEST_LIMIT_EXCEEDED", "retry_in_ms": 21600000 }),
        );
        assert_eq!(
            (requests.kind, requests.retry_after_ms),
            (ErrorKind::RateLimited, Some(21_600_000))
        );
    }

    #[test]
    fn answers_that_are_not_as_agreed_do_no_harm() {
        for errcode in [
            json!(null),
            json!(5),
            json!(""),
            json!("a user's words"),
            json!("A".repeat(65)),
        ] {
            let error = answer(502, json!({ "errcode": errcode, "error": "a user's words" }));
            assert_eq!((error.kind, error.code.as_str()), (ErrorKind::Unavailable, "M_UNKNOWN"));
            assert_eq!(error.message, "test: HTTP 502 M_UNKNOWN");
        }
        let odd = answer(
            403,
            json!({
                "errcode": "USIR_COMMUNITY_LIMIT_EXCEEDED", "retry_in_ms": -1,
                "limit": "a user's words", "max": -1, "count": "7", "max_bytes": 1.5,
            }),
        );
        assert_eq!(
            (odd.kind, odd.retry_after_ms, odd.params),
            (ErrorKind::Forbidden, None, None)
        );
    }

    /// Every parameter of the registry has its place, or is one of those that
    /// no text needs.
    #[test]
    fn the_parameters_of_the_registry_are_known() {
        const ELSEWHERE: [&str; 7] = [
            "retry_in_ms",
            "method",
            "action",
            "event_type",
            "reason",
            "removal",
            "appeal_until_ts",
        ];
        let place = serde_json::to_value(ErrorParams::default()).unwrap();
        for info in crate::error_codes::ALL {
            for name in info.params {
                let known = place.get(name).is_some() || ELSEWHERE.contains(name);
                assert!(known, "{}: {name}", info.code);
            }
        }
    }

    #[test]
    fn a_login_that_is_over_says_whether_the_device_is_left() {
        let soft = |fields| {
            let error = answer(401, fields);
            assert!(error.is_login_over());
            error.params.and_then(|params| params.soft_logout)
        };
        assert_eq!(
            soft(json!({ "errcode": "M_UNKNOWN_TOKEN", "soft_logout": true })),
            Some(true)
        );
        assert_eq!(
            soft(json!({ "errcode": "M_UNKNOWN_TOKEN", "soft_logout": false })),
            None
        );
        assert_eq!(
            soft(json!({ "errcode": "M_UNKNOWN_TOKEN", "soft_logout": "yes" })),
            None
        );
        assert_eq!(soft(json!({ "errcode": "M_UNKNOWN_TOKEN" })), None);
        let other = answer(401, json!({ "errcode": "USIR_AUTH_LOGIN_GUARD_REQUIRED" }));
        assert!(!other.is_login_over());
        assert!(!UsirError::no_session().is_login_over());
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
            codes::CERTIFICATE_DATE,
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
