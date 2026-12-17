// SPDX-License-Identifier: AGPL-3.0-only

//! Signatures of U社's own JSON objects (contracts/formats/signing.md).
//!
//! A signed object carries `ctx`, the purpose from the registry in
//! signing.md, and `sig`, an Ed25519 signature over the canonical JSON of the
//! object without `sig`. Verification is strict: S below the group order, A
//! and R not of small order, no cofactor, as libsodium and
//! `ed25519_dalek::VerifyingKey::verify_strict` do. Like libsodium it also
//! refuses a public key whose encoding is not the canonical one.

use std::fmt;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};

use crate::b64;
use crate::canonical_json::{CanonicalJsonError, Object, Value};

/// The purpose field.
pub const CTX: &str = "ctx";
/// The signature field.
pub const SIG: &str = "sig";

/// Length of an Ed25519 public key.
pub const PUBLIC_KEY_BYTES: usize = 32;

/// An Ed25519 public key, as 32 bytes.
pub type PublicKey = [u8; PUBLIC_KEY_BYTES];

/// Why a signature is rejected. [`SignatureError::code`] gives the reason
/// code of `contracts/testvectors/signing/ed25519.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignatureError {
    /// The signed value is not an object.
    NotAnObject,
    /// `ctx` is missing or another purpose.
    WrongCtx,
    /// There is no `sig` string.
    MissingSig,
    /// `sig` is not 64 bytes of strict base64url.
    BadSigEncoding,
    /// The object is not canonical JSON.
    NotCanonical(CanonicalJsonError),
    /// The signature does not verify.
    BadSignature,
}

impl SignatureError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotAnObject => "not_an_object",
            Self::WrongCtx => "wrong_ctx",
            Self::MissingSig => "missing_sig",
            Self::BadSigEncoding => "bad_sig_encoding",
            Self::NotCanonical(error) => error.code(),
            Self::BadSignature => "bad_signature",
        }
    }
}

impl fmt::Display for SignatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for SignatureError {}

/// The bytes that are signed: the canonical JSON of `object` without `sig`.
pub fn signing_input(object: &Object) -> Result<Vec<u8>, CanonicalJsonError> {
    let mut unsigned = object.clone();
    unsigned.remove(SIG);
    Ok(Value::Object(unsigned).to_canonical()?.into_bytes())
}

/// Signs `object` with `key`, replacing any `sig` it already has. The object
/// must already have its `ctx`.
pub fn sign(object: &mut Object, key: &SigningKey) -> Result<(), CanonicalJsonError> {
    debug_assert!(
        object.get(CTX).and_then(Value::as_str).is_some(),
        "a signed object needs its ctx"
    );
    let signature = key.sign(&signing_input(object)?);
    object.insert(SIG.to_owned(), Value::String(b64::encode(&signature.to_bytes())));
    Ok(())
}

/// A strict verifying key, or `None` for bytes that are no point or not the
/// canonical encoding of their point.
pub fn verifying_key(public_key: &PublicKey) -> Option<VerifyingKey> {
    let key = VerifyingKey::from_bytes(public_key).ok()?;
    (key.to_edwards().compress().to_bytes() == *public_key).then_some(key)
}

/// Whether `sig` is strict base64url of 64 bytes.
pub fn sig_encoding_ok(sig: &str) -> bool {
    b64::decode_array::<64>(sig).is_some()
}

/// Checks the signature of `value` for the purpose `expected_ctx`, in the
/// order of signing.md.
pub fn verify(value: &Value, expected_ctx: &str, public_key: &PublicKey) -> Result<(), SignatureError> {
    let object = value.as_object().ok_or(SignatureError::NotAnObject)?;
    if object.get(CTX).and_then(Value::as_str) != Some(expected_ctx) {
        return Err(SignatureError::WrongCtx);
    }
    let sig = object
        .get(SIG)
        .and_then(Value::as_str)
        .ok_or(SignatureError::MissingSig)?;
    let sig = b64::decode_array::<64>(sig).ok_or(SignatureError::BadSigEncoding)?;
    let message = signing_input(object).map_err(SignatureError::NotCanonical)?;
    let key = verifying_key(public_key).ok_or(SignatureError::BadSignature)?;
    key.verify_strict(&message, &Signature::from_bytes(&sig))
        .map_err(|_| SignatureError::BadSignature)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(pairs: &[(&str, Value)]) -> Object {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect()
    }

    #[test]
    fn sign_then_verify() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let public = key.verifying_key().to_bytes();
        let mut obj = object(&[("ctx", "usir:test:v1".into()), ("n", 1.into()), ("sig", "old".into())]);
        sign(&mut obj, &key).unwrap();
        let value = Value::Object(obj.clone());
        assert_eq!(verify(&value, "usir:test:v1", &public), Ok(()));
        assert_eq!(verify(&value, "usir:other:v1", &public), Err(SignatureError::WrongCtx));
        obj.insert("n".into(), 2.into());
        assert_eq!(
            verify(&Value::Object(obj), "usir:test:v1", &public),
            Err(SignatureError::BadSignature)
        );
    }

    #[test]
    fn non_canonical_public_keys_are_refused() {
        // y = 2^255 − 19 + 2 is y = 2 written with y ≥ p; it is a point with a large order.
        let mut bytes = [0xff; 32];
        bytes[0] = 0xed + 2;
        bytes[31] = 0x7f;
        if let Ok(key) = VerifyingKey::from_bytes(&bytes) {
            assert_ne!(key.to_edwards().compress().to_bytes(), bytes);
        }
        assert!(verifying_key(&bytes).is_none());
    }
}
