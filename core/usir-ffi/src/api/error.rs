// SPDX-License-Identifier: AGPL-3.0-only

//! The error the app sees: [`usir_types::UsirError`] with the same fields.
//! flutter_rust_bridge mirrors the types, so the Dart classes cannot drift
//! from the Rust ones.

use flutter_rust_bridge::frb;
pub use usir_types::{ErrorKind, ErrorParams, UsirError};

/// Closed category of an error, for retry and presentation.
#[frb(mirror(ErrorKind))]
pub enum _ErrorKind {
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

/// What some codes of the server come with, for the text that the app shows.
/// The text for a code has to do without: a field is `None` when the server
/// did not give it.
#[frb(mirror(ErrorParams))]
pub struct _ErrorParams {
    /// Which limit was reached (`USIR_COMMUNITY_LIMIT_EXCEEDED`):
    /// `owned_communities`, `joined_communities`, `members`, `channels` or
    /// `retention_days`. A newer server may name another one.
    pub limit: Option<String>,
    /// The limit that applies: how many there can be.
    pub max: Option<i64>,
    /// How many tries are left (`USIR_AUTH_CODE_INVALID`).
    pub attempts_left: Option<i64>,
    /// How many there are: the communities that the account still owns
    /// (`USIR_AUTH_OWNS_COMMUNITIES`).
    pub count: Option<i64>,
    /// Whose space for files is used up (`USIR_MEDIA_QUOTA_EXCEEDED`):
    /// `account`, the account's; `community`, the community's; or `member`,
    /// the account's in that community.
    pub scope: Option<String>,
    /// How much space there is (`USIR_MEDIA_QUOTA_EXCEEDED`), in bytes.
    pub limit_bytes: Option<i64>,
    /// How much of it is taken, in bytes.
    pub used_bytes: Option<i64>,
    /// The largest file that the server takes (`USIR_MEDIA_TOO_LARGE`), in
    /// bytes.
    pub max_bytes: Option<i64>,
    /// Whether the server still has this phone although its login is over
    /// (`M_UNKNOWN_TOKEN`). The app goes by `UsirApp::session_state` instead,
    /// which says what the user has to do.
    pub soft_logout: Option<bool>,
    /// The message that the error is about (`USIR_REPORT_MESSAGE_DIFFERS`),
    /// by its ID in its conversation. The core library says this, not the
    /// server.
    pub message_id: Option<String>,
}

/// An error of the core library.
#[frb(mirror(UsirError))]
pub struct _UsirError {
    /// Category, for retry and presentation.
    pub kind: ErrorKind,
    /// Error code: `USIR_` codes from the contracts, Matrix codes such as
    /// `M_FORBIDDEN`, or the core library's own codes.
    pub code: String,
    /// Debug information for developers, never shown to users.
    pub message: String,
    /// Retrying may succeed after this many milliseconds.
    pub retry_after_ms: Option<u64>,
    /// What the code comes with; `None` for most.
    pub params: Option<Box<ErrorParams>>,
}
