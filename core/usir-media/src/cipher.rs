// SPDX-License-Identifier: AGPL-3.0-only

//! Files as Matrix encrypts them (`EncryptedFile` in the client-server API):
//! with AES-256 in counter mode. The message, which is encrypted itself, has
//! the key, where the counter begins, and the SHA-256 of what the server has.

use std::fmt;

use aes::Aes256;
use base64::Engine;
use base64::alphabet::{Alphabet, STANDARD, URL_SAFE};
use base64::engine::{DecodePaddingMode, GeneralPurpose, general_purpose::NO_PAD};
use ctr::Ctr128BE;
use ctr::cipher::{KeyIvInit, StreamCipher};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// How an encrypted file is read, and how one knows it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret {
    key: [u8; 32],
    /// The counter for the first block.
    start: [u8; 16],
    /// Of the encrypted bytes.
    sha256: [u8; 32],
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

impl Secret {
    /// What `file`, an `EncryptedFile`, says; `None` when it is of another
    /// version, or something in it is missing.
    pub fn read(file: &Value) -> Option<Self> {
        let key = &file["key"];
        let is_known = file["v"] == "v2" && key["kty"] == "oct" && key["alg"] == "A256CTR";
        is_known.then_some(Self {
            key: bytes(&key["k"], &URL_SAFE)?,
            start: bytes(&file["iv"], &STANDARD)?,
            sha256: sha256(&file["hashes"]["sha256"])?,
        })
    }
}

/// The SHA-256 that a message says.
pub(crate) fn sha256(value: &Value) -> Option<[u8; 32]> {
    bytes(value, &STANDARD)
}

/// So many bytes in base64, however the sender ended it.
fn bytes<const N: usize>(value: &Value, alphabet: &Alphabet) -> Option<[u8; N]> {
    let config = NO_PAD
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent);
    let decoded = GeneralPurpose::new(alphabet, config).decode(value.as_str()?);
    decoded.ok()?.try_into().ok()
}

/// Decrypts a file from its beginning to its end.
///
/// Any bytes decrypt to something. So what this gives is not to be shown or
/// kept before [`Self::is_right`] has said that all of it was right.
pub struct Decryption {
    cipher: Ctr128BE<Aes256>,
    seen: Sha256,
    sha256: [u8; 32],
}

impl Decryption {
    /// Begins with the file that `secret` is of.
    pub fn new(secret: &Secret) -> Self {
        Self {
            cipher: KeyIvInit::new(&secret.key.into(), &secret.start.into()),
            seen: Sha256::new(),
            sha256: secret.sha256,
        }
    }

    /// Decrypts the next `bytes`.
    pub fn open(&mut self, bytes: &mut [u8]) {
        self.seen.update(&*bytes);
        self.cipher.apply_keystream(bytes);
    }

    /// Whether the bytes so far were all those of the file, and no others.
    pub fn is_right(self) -> bool {
        self.seen.finalize().as_slice() == self.sha256
    }
}
