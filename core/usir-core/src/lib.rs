// SPDX-License-Identifier: AGPL-3.0-only

//! Assembly of the core library (WP3).
//!
//! The only place that knows the real implementations: it creates them,
//! hands every module its interfaces as `Arc<dyn …>` and runs the sync loop.
//! Modules depend only on `usir-types`. The C1 entry object `UsirApp` in
//! `usir-ffi` is a thin layer over what is assembled here.
//!
//! So far it has the real implementations of the basic interfaces
//! ([`SystemClock`], [`OsRng`]), [`install_tls_provider`], the client of the
//! server modules ([`HttpServers`]), the devices ([`MatrixDevices`]) and
//! [`puzzle`]; the account on this phone ([`account`]); and the login
//! ([`login`]). The sync loop follows.

pub mod account;
mod devices;
pub mod login;
mod platform;
pub mod puzzle;
mod server;
#[cfg(test)]
mod test_phone;

pub use account::Account;
pub use devices::MatrixDevices;
pub use platform::{OsRng, SystemClock, install_tls_provider};
pub use server::HttpServers;
