// SPDX-License-Identifier: AGPL-3.0-only

//! Keys kept by the platform's secure hardware.
//!
//! The native implementations (Keychain on iOS, Keystore on Android) are
//! `usir_platform::secret_store` (WP9) and are called by the core library
//! directly, not through Dart; the app and the notification extension share
//! them. WP3 provides a Linux version for the command-line client and tests.
//! Fake: `usir_testkit::platform::MemorySecretStore`.
//!
//! On both phones every secret can be read from the first unlock after a
//! restart on, also while the phone is locked, never leaves the phone, and is
//! gone with the app (docs/adr/0018). A secret that cannot be read is an
//! error, not `None`.

use std::fmt;

use async_trait::async_trait;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::Result;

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
    /// there and cannot be read is an error.
    async fn get(&self, name: &str) -> Result<Option<SecretBytes>>;

    /// Stores `secret` under `name`, replacing any earlier one.
    async fn put(&self, name: &str, secret: SecretBytes) -> Result<()>;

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
}
