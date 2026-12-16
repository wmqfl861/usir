// SPDX-License-Identifier: AGPL-3.0-only

//! Assembly of the core library (WP3).
//!
//! The only place that knows the real implementations: it creates them,
//! hands every module its interfaces as `Arc<dyn …>` and runs the sync loop.
//! Modules depend only on `usir-types`. The C1 entry object `UsirApp` in
//! `usir-ffi` is a thin layer over what is assembled here.
//!
//! 0B provides the real implementations of two basic interfaces
//! ([`SystemClock`], [`OsRng`]) and [`install_tls_provider`]; WP3 adds the
//! rest.

mod platform;

pub use platform::{OsRng, SystemClock, install_tls_provider};
