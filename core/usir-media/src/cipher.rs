// SPDX-License-Identifier: AGPL-3.0-only

//! Files as Matrix encrypts them (`EncryptedFile` in the client-server API):
//! with AES-256 in counter mode. The message, which is encrypted itself, has
//! the key, where the counter begins, and the SHA-256 of what the server has.

use std::fmt;

use aes::Aes256;
use base64::Engine;
use base64::alphabet::{Alphabet, STANDARD, URL_SAFE};
use base64::engine::general_purpose::{NO_PAD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use base64::engine::{DecodePaddingMode, GeneralPurpose};
use ctr::Ctr128BE;
use ctr::cipher::{KeyIvInit, StreamCipher};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use usir_types::Rng;
use usir_types::media::MediaUri;

/// What a file is encrypted with.
///
/// It is for one file only, and for that as it is: whoever has two different
/// ones that were encrypted with the same key sees where they differ, and has
/// both once they know one.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Key {
    key: [u8; 32],
    /// The counter for the first block.
    start: [u8; 16],
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key")
    }
}

impl Key {
    /// A new one, for the next file.
    pub fn generate(rng: &dyn Rng) -> Self {
        let (mut key, mut start) = ([0; 32], [0; 16]);
        rng.fill_bytes(&mut key);
        // As Matrix has it: not everybody goes on in the same way after the
        // second half of the counter has overflowed.
        rng.fill_bytes(&mut start[..8]);
        Self { key, start }
    }

    /// The `EncryptedFile` for a message that shows the file at `uri`, which
    /// is encrypted with this. `sha256` is that of the bytes there, as
    /// [`Encryption::sha256`] gives it.
    pub fn file(&self, uri: &MediaUri, sha256: &str) -> Value {
        json!({
            "v": "v2",
            "url": uri.as_str(),
            "key": {
                "kty": "oct",
                "key_ops": ["encrypt", "decrypt"],
                "alg": "A256CTR",
                "k": URL_SAFE_NO_PAD.encode(self.key),
                "ext": true,
            },
            "iv": STANDARD_NO_PAD.encode(self.start),
            "hashes": { "sha256": sha256 },
        })
    }

    fn cipher(&self) -> Ctr128BE<Aes256> {
        KeyIvInit::new(&self.key.into(), &self.start.into())
    }
}

/// How the archive keeps it, until the message that has it is gone.
impl From<Key> for String {
    fn from(Key { key, start }: Key) -> Self {
        STANDARD_NO_PAD.encode([&key[..], &start].concat())
    }
}

impl TryFrom<String> for Key {
    type Error = &'static str;

    fn try_from(kept: String) -> Result<Self, Self::Error> {
        let bytes = STANDARD_NO_PAD.decode(kept).unwrap_or_default();
        let parts = bytes.split_first_chunk().map(|(key, start)| (*key, start.try_into()));
        match parts {
            Some((key, Ok(start))) => Ok(Self { key, start }),
            _ => Err("not a key"),
        }
    }
}

/// How an encrypted file is read, and how one knows it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret {
    key: Key,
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
            key: Key {
                key: bytes(&key["k"], &URL_SAFE)?,
                start: bytes(&file["iv"], &STANDARD)?,
            },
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
            cipher: secret.key.cipher(),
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

/// Turns a file, from its beginning to its end, into what a server gets.
pub struct Encryption {
    /// `None` for a file that goes as it is.
    cipher: Option<Ctr128BE<Aes256>>,
    seen: Sha256,
}

impl Encryption {
    /// Begins with a file. Without a `key` it goes as it is.
    pub fn new(key: Option<&Key>) -> Self {
        Self {
            cipher: key.map(Key::cipher),
            seen: Sha256::new(),
        }
    }

    /// Encrypts the next `bytes`.
    pub fn seal(&mut self, bytes: &mut [u8]) {
        if let Some(cipher) = &mut self.cipher {
            cipher.apply_keystream(bytes);
        }
        self.seen.update(bytes);
    }

    /// The SHA-256 of the bytes as they are now, in base64.
    pub fn sha256(self) -> String {
        STANDARD_NO_PAD.encode(self.seen.finalize())
    }
}
