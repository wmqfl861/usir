// SPDX-License-Identifier: AGPL-3.0-only

//! The error the app sees: [`usir_types::UsirError`] with the same fields.
//! flutter_rust_bridge mirrors the type, so the Dart class cannot drift from
//! the Rust one.

use flutter_rust_bridge::frb;
pub use usir_types::{ErrorKind, UsirError};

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
}
