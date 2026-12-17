// SPDX-License-Identifier: AGPL-3.0-only

//! Identity seeds and what derives from them (contracts/formats/identity.md).
//!
//! A seed is 16 random bytes, shown to the user as a 12-word mnemonic
//! ([`crate::mnemonic`]). HKDF-SHA256 with an empty salt and the label as
//! `info` derives the identity key (`usir:identity:v1`) and the passphrase of
//! Matrix secret storage (`usir:recovery:v1`).

use std::fmt;

use ed25519_dalek::SigningKey;
use hkdf::Hkdf;
use sha2::Sha256;
use usir_types::Rng;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::b64;
use crate::canonical_json::{CanonicalJsonError, Object};
use crate::signing::{self, PublicKey};

/// Bytes of a seed.
pub const SEED_BYTES: usize = 16;
/// HKDF label of the identity key.
pub const IDENTITY_LABEL: &[u8] = b"usir:identity:v1";
/// HKDF label of the secret storage passphrase.
pub const RECOVERY_LABEL: &[u8] = b"usir:recovery:v1";

/// The seed of a key identity. Wiped when dropped; `Debug` never shows it.
#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct IdentitySeed([u8; SEED_BYTES]);

impl IdentitySeed {
    /// A new seed from the platform's secure random source.
    pub fn generate(rng: &dyn Rng) -> Self {
        let mut bytes = [0u8; SEED_BYTES];
        rng.fill_bytes(&mut bytes);
        Self(bytes)
    }

    /// A seed from its bytes, for example read back from a mnemonic.
    pub fn from_bytes(bytes: [u8; SEED_BYTES]) -> Self {
        Self(bytes)
    }

    /// The seed itself. Keep the borrow short and never log it.
    pub fn expose(&self) -> &[u8; SEED_BYTES] {
        &self.0
    }

    fn derive(&self, label: &[u8]) -> Zeroizing<[u8; 32]> {
        let mut out = Zeroizing::new([0u8; 32]);
        Hkdf::<Sha256>::new(None, &self.0)
            .expand(label, out.as_mut())
            .expect("32 bytes is a valid HKDF-SHA256 length");
        out
    }

    /// The identity key this seed derives.
    pub fn identity_key(&self) -> IdentityKey {
        IdentityKey(SigningKey::from_bytes(&self.derive(IDENTITY_LABEL)))
    }

    /// The passphrase of Matrix secret storage: base64url of 32 derived bytes,
    /// 43 characters.
    pub fn recovery_passphrase(&self) -> Zeroizing<String> {
        Zeroizing::new(b64::encode(self.derive(RECOVERY_LABEL).as_ref()))
    }
}

impl fmt::Debug for IdentitySeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IdentitySeed(..)")
    }
}

/// An identity key: the Ed25519 key derived from a seed. Wiped when dropped
/// (by `ed25519_dalek`); `Debug` shows only the public key.
#[derive(Clone)]
pub struct IdentityKey(SigningKey);

impl IdentityKey {
    /// The public key.
    pub fn public_key(&self) -> PublicKey {
        self.0.verifying_key().to_bytes()
    }

    /// Signs `object`, which must have its `ctx`, replacing any `sig`.
    pub fn sign(&self, object: &mut Object) -> Result<(), CanonicalJsonError> {
        signing::sign(object, &self.0)
    }

    /// The 32-byte private key (RFC 8032), for the tests of this crate. Nothing
    /// outside it gets the private key; `tests/vectors.rs` checks the derived
    /// bytes through the public key.
    #[cfg(test)]
    pub(crate) fn private_key_bytes(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.0.to_bytes())
    }
}

impl fmt::Debug for IdentityKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "IdentityKey({})", b64::encode(&self.public_key()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(u8);

    impl Rng for Fixed {
        fn fill_bytes(&self, dest: &mut [u8]) {
            dest.fill(self.0);
        }
    }

    #[test]
    fn generate_uses_the_rng() {
        assert_eq!(IdentitySeed::generate(&Fixed(0x7f)).expose(), &[0x7f; 16]);
    }

    #[test]
    fn debug_hides_secrets() {
        let seed = IdentitySeed::from_bytes([1; 16]);
        assert_eq!(format!("{seed:?}"), "IdentitySeed(..)");
        let key = seed.identity_key();
        let shown = format!("{key:?}");
        assert!(shown.starts_with("IdentityKey(") && !shown.contains(&b64::encode(key.private_key_bytes().as_ref())));
    }

    #[test]
    fn the_two_labels_give_different_keys() {
        let seed = IdentitySeed::from_bytes([2; 16]);
        assert_ne!(
            seed.identity_key().private_key_bytes().as_ref(),
            b64::decode(&seed.recovery_passphrase()).unwrap().as_slice()
        );
        assert_eq!(seed.recovery_passphrase().len(), 43);
    }
}
