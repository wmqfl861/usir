// SPDX-License-Identifier: AGPL-3.0-only

//! Keys kept by the platform's secure hardware.
//!
//! The native implementations (Keychain on iOS, Keystore on Android) are
//! `usir_platform::secret_store` (WP9) and are called by the core library
//! directly, not through Dart; the app and the notification extension share
//! them. WP3 provides a Linux version for the command-line client and tests.
//! Fake: `usir_testkit::platform::MemorySecretStore`.
//!
//! On both phones a secret never leaves the phone and is gone with the app
//! (docs/adr/0018). [`SecretAccess`] says when it can be read. A secret that is
//! there and cannot be read is an error, not `None`; [`codes`] tells those
//! apart that somebody can do something about.

use std::fmt;

use async_trait::async_trait;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::Result;

/// Error codes of secret stores, besides those of every module
/// ([`crate::error::codes`]).
pub mod codes {
    /// `Unavailable`: the phone is locked, and this secret has to wait until
    /// the user unlocks it ([`SecretAccess`](super::SecretAccess)).
    pub const LOCKED: &str = "USIR_SECRET_STORE_LOCKED";
    /// `Internal`: the secret is there and nobody will ever read it again. It
    /// is damaged, or the phone's secure hardware no longer has the key that
    /// it is encrypted with. Whoever stored it goes on as if it was not there,
    /// but not without the user where something goes with it for good.
    ///
    /// Everything else that keeps a secret from being read may pass, and has
    /// other codes.
    pub const LOST: &str = "USIR_SECRET_STORE_LOST";

    /// Every code of this module.
    pub const ALL: &[&str] = &[LOCKED, LOST];
}

/// When a secret can be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretAccess {
    /// From the first time on that the user unlocks the phone after a
    /// restart, also while it is locked again. For what a notification needs.
    AfterFirstUnlock,
    /// Only while the phone is unlocked; the rest of the time the store
    /// answers [`codes::LOCKED`]. For what only the user in front of the app
    /// needs. A phone without a screen lock is always unlocked.
    WhileUnlocked,
}

/// Secret bytes. They are wiped from memory when dropped, and `Debug` never
/// shows them.
#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct SecretBytes(Vec<u8>);

impl SecretBytes {
    /// Takes ownership of `bytes`.
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// The secret itself. Keep the borrow short and never log it.
    pub fn expose(&self) -> &[u8] {
        &self.0
    }

    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the secret is empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<Vec<u8>> for SecretBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretBytes({} bytes)", self.0.len())
    }
}

/// Named secrets in the platform's secure storage.
#[async_trait]
pub trait SecretStore: Send + Sync {
    /// The secret called `name`, or `None` if there is none. One that is
    /// there and cannot be read is an error, if it can be told with one of
    /// [`codes`].
    async fn get(&self, name: &str) -> Result<Option<SecretBytes>>;

    /// Stores `secret` under `name`, replacing any earlier one. It can be read
    /// [`SecretAccess::AfterFirstUnlock`].
    async fn put(&self, name: &str, secret: SecretBytes) -> Result<()> {
        self.put_with_access(name, secret, SecretAccess::AfterFirstUnlock).await
    }

    /// Stores `secret` under `name`, replacing any earlier one, whatever the
    /// access to that was. That is one step: whether this fails or the app
    /// ends meanwhile, there is the whole earlier secret or the whole new one
    /// afterwards, and nothing else. An error does not say which of them: read
    /// it to know. While the phone is locked, this fails with
    /// [`codes::LOCKED`] for [`SecretAccess::WhileUnlocked`], and can do so
    /// when the earlier one had that.
    async fn put_with_access(&self, name: &str, secret: SecretBytes, access: SecretAccess) -> Result<()>;

    /// Removes the secret called `name`; does nothing if there is none.
    async fn delete(&self, name: &str) -> Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_secret() {
        let secret = SecretBytes::new(b"hunter2".to_vec());
        assert_eq!(format!("{secret:?}"), "SecretBytes(7 bytes)");
        assert_eq!(secret.expose(), b"hunter2");
    }

    #[test]
    fn codes_never_reuse_a_server_code() {
        for code in codes::ALL {
            assert!(code.starts_with("USIR_SECRET_STORE_"), "{code}");
            assert!(crate::error_codes::ALL.iter().all(|info| info.code != *code), "{code}");
        }
    }
}
