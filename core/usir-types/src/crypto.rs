// SPDX-License-Identifier: AGPL-3.0-only

//! Cross-signing, as seen by the logged-in device.
//!
//! Defined by WP3 and used by WP4. The real implementation is the same
//! object as the [`crate::MatrixGateway`] in `usir-matrix`; the fake is
//! `usir_testkit::matrix::FakeMatrix`.
//!
//! Still to add by WP3 for WP4: verification states of devices and
//! identities, the recovery key, custom secrets in secret storage (the record
//! key `org.usir.record_key`), key import and export, and events when an
//! identity changes.

use async_trait::async_trait;

use crate::ids::string_id;
use crate::{Result, UserId};

string_id!(
    /// The public master cross-signing key of an account, in unpadded base64
    /// as Matrix shows it. It is public: it may be shown, compared and
    /// stored.
    MasterKey
);

/// The cross-signing state of the logged-in account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnCrossSigning {
    /// The account's master key on the server; `None` until cross-signing
    /// has been set up.
    pub master_key: Option<MasterKey>,
    /// This device holds the three private cross-signing keys, because it
    /// created them or received them through verification.
    pub has_private_keys: bool,
    /// The account's self-signing key has signed this device.
    pub device_signed: bool,
}

/// The cross-signing state of another account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerCrossSigning {
    /// The account's current master key; `None` if it has no
    /// cross-signing identity.
    pub master_key: Option<MasterKey>,
    /// The logged-in account has verified this identity.
    pub verified: bool,
}

/// Cross-signing of the logged-in account and of others.
#[async_trait]
pub trait CryptoGateway: Send + Sync {
    /// Sets up cross-signing for the logged-in account and signs this device.
    ///
    /// Does nothing when the account already has a cross-signing identity,
    /// so the trust of other devices is never reset; a second device of the
    /// account becomes trusted only through verification (WP4). A separate
    /// step after login, never part of it.
    async fn bootstrap_cross_signing(&self) -> Result<()>;

    /// The cross-signing state of the logged-in account.
    async fn own_cross_signing(&self) -> Result<OwnCrossSigning>;

    /// The current cross-signing identity of `user`, asking the server when
    /// this device does not know it yet.
    async fn peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning>;
}
