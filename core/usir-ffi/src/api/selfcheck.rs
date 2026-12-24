// SPDX-License-Identifier: AGPL-3.0-only

//! The self-check of an app build (G0 item 6), run by the app's integration
//! test on the Android emulator and the iOS simulator. It exists only in the
//! real core library: the mock core has no counterpart.

use std::path::Path;

use usir_types::UsirError;

/// What the self-check found, with the time each check took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelfcheckReport {
    /// The version of the core library.
    pub core_version: String,
    /// SQLCipher's version.
    pub sqlcipher_version: String,
    /// SQLCipher's crypto provider: `openssl` on Android and Linux,
    /// `commoncrypto` on iOS.
    pub sqlcipher_provider: String,
    /// The public Ed25519 key of the made-up device in the SDK's stores.
    pub matrix_device_key: String,
    /// Length of the WebRTC offer in bytes.
    pub webrtc_offer_len: usize,
    /// Milliseconds for the SQLCipher archive.
    pub sqlcipher_ms: u64,
    /// Milliseconds for the SDK's stores.
    pub matrix_ms: u64,
    /// Milliseconds for the WebRTC offer.
    pub webrtc_ms: u64,
    /// Milliseconds for the phone's secret store; none on a computer.
    pub secrets_ms: Option<u64>,
    /// Milliseconds for the request to `server`, if one was given.
    pub server_ms: Option<u64>,
}

/// Opens an SQLCipher archive and the SDK's stores with random keys in a
/// scratch directory under `dir`, the app's data directory, creates a WebRTC
/// offer, and keeps a random secret in the phone's secret store for a moment.
/// Leaves nothing behind but two secrets that everybody may know: the next
/// self-check looks whether the phone still has them. Takes a few seconds on a
/// phone, on a worker thread.
///
/// The phone has to be unlocked, else it fails with
/// `USIR_SECRET_STORE_LOCKED`. With `USIR_SECRET_STORE_LOST` it says that the
/// secrets of the last self-check are lost; it stores them anew the next time.
///
/// Makes no network request, unless `server` is given, the URL of a
/// homeserver: then it also asks that server over HTTPS for the versions of
/// Matrix it speaks, and fails when the system does not accept the server's
/// certificate. The error says why.
pub fn run_selfcheck(dir: String, server: Option<String>) -> Result<SelfcheckReport, UsirError> {
    crate::selfcheck::run_selfcheck(Path::new(&dir), server.as_deref())
}
