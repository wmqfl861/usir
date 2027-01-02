// SPDX-License-Identifier: AGPL-3.0-only

//! In-memory fakes of the C2 interfaces, and the conformance suites that the
//! fakes and the real implementations share.
//!
//! One directory per interface, owned by the work package that implements the
//! real version (`OWNERS.yaml`):
//!
//! | Directory | Contents | Owner |
//! | --- | --- | --- |
//! | [`matrix`] | `FakeMatrix`, `FakeDevices` and the Matrix conformance suite | WP3 |
//! | [`archive`] | `MemoryArchive` and the archive conformance suite | WP3 |
//! | [`server_api`] | `FakeServer`, `FakeServers` and the conformance suite of the server modules | WP3 |
//! | [`clock`] | `ManualClock` | WP3 |
//! | [`platform`] | `SeededRng`, `MemorySecretStore`, `ManualConnectivity`, `ManualLifecycle` | WP3 |
//! | [`transport`] | `LoopbackTransport` | WP5 |
//! | [`signaling`] | the fake `Signaling`, added by WP5 | WP5 |
//! | [`identity`] | the fake `IdentityProvider`, added by WP4 | WP4 |
//! | `devlogin` | the development login of the local development server, with the `devlogin` feature | WP3 |
//! | `tls` | a server whose certificate is not good today, with the `tls` feature | WP3 |
//!
//! Only tests and validation spikes use this crate; it never ships in the
//! app.
//!
//! A conformance suite is a set of async functions plus a macro that turns
//! each of them into a `#[test]`; the real implementation runs the same macro
//! with its own harness, for example
//! `usir_testkit::archive_conformance_tests!(MyArchiveHarness::new());`.

pub mod archive;
pub mod clock;
#[cfg(feature = "devlogin")]
pub mod devlogin;
pub mod identity;
pub mod matrix;
pub mod platform;
pub mod server_api;
pub mod signaling;
#[cfg(feature = "tls")]
pub mod tls;
pub mod transport;

mod broadcast;

/// Runs `future` to completion on a fresh tokio runtime with all drivers,
/// as every conformance test does. Real implementations such as matrix-sdk
/// need tokio; the fakes do not care.
pub fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("start a tokio runtime")
        .block_on(future)
}
