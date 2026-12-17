// SPDX-License-Identifier: AGPL-3.0-only

//! The common signing method of contracts/formats/signing.md, verifying side:
//! Ed25519 over the canonical JSON of the object without its `sig` field. The
//! object's `ctx` names the purpose and is checked first, so a signature made
//! for one purpose is never accepted for another.
//!
//! Verification is strict (`verify_strict`): S below the group order, neither
//! the public key nor R of small order, and no cofactor. The shared test
//! vectors of contracts/testvectors/signing/ed25519.json pin this down.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::Value;

use crate::canonical;

/// Length of an unpadded base64url Ed25519 signature (64 bytes).
const SIG_CHARS: usize = 86;

/// Why a signed object is refused, in the words of the test vectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SignatureError {
    #[error("not a JSON object")]
    NotObject,
    #[error("ctx is not the expected purpose")]
    WrongCtx,
    #[error("sig is missing")]
    MissingSig,
    #[error("sig is not 64 bytes of unpadded base64url")]
    BadSigEncoding,
    #[error("the object is not canonical JSON")]
    NotCanonical,
    #[error("not an Ed25519 public key")]
    BadKey,
    #[error("the signature does not verify")]
    BadSignature,
}

/// Unpadded base64url, strictly: no padding, no `+` or `/`, no stray bits.
pub fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    if !text
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    URL_SAFE_NO_PAD.decode(text).ok()
}

/// A public key as signing.md writes it: 32 bytes of unpadded base64url.
pub fn decode_public_key(text: &str) -> Result<VerifyingKey, SignatureError> {
    let bytes: [u8; 32] = b64url_decode(text)
        .and_then(|b| b.try_into().ok())
        .ok_or(SignatureError::BadKey)?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| SignatureError::BadKey)
}

/// Checks a signed object, in the order of signing.md.
pub fn verify(
    object: &Value,
    expected_ctx: &str,
    key: &VerifyingKey,
) -> Result<(), SignatureError> {
    let map = object.as_object().ok_or(SignatureError::NotObject)?;
    if map.get("ctx").and_then(Value::as_str) != Some(expected_ctx) {
        return Err(SignatureError::WrongCtx);
    }
    let sig = match map.get("sig") {
        None => return Err(SignatureError::MissingSig),
        Some(Value::String(sig)) if sig.len() == SIG_CHARS => sig,
        Some(_) => return Err(SignatureError::BadSigEncoding),
    };
    let sig: [u8; 64] = b64url_decode(sig)
        .and_then(|b| b.try_into().ok())
        .ok_or(SignatureError::BadSigEncoding)?;
    let mut unsigned = map.clone();
    unsigned.remove("sig");
    let input = canonical::to_canonical(&Value::Object(unsigned))
        .map_err(|_| SignatureError::NotCanonical)?;
    key.verify_strict(&input, &Signature::from_bytes(&sig))
        .map_err(|_| SignatureError::BadSignature)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vectors() -> Value {
        let text = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../contracts/testvectors/signing/ed25519.json"
        ));
        serde_json::from_str(text).expect("test vectors")
    }

    /// The shared test vectors: every case gets the verdict they give.
    #[test]
    fn verifies_like_the_test_vectors() {
        let vectors = vectors();
        let cases = vectors["verify"].as_array().expect("verify cases");
        assert!(cases.len() >= 16);
        for case in cases {
            let id = case["id"].as_str().expect("id");
            let expected = case["result"].as_str().expect("result");
            let key = decode_public_key(case["public_key"].as_str().expect("key"));
            let object = match case.get("input") {
                Some(Value::String(input)) => canonical::parse_strict(input.as_bytes()),
                _ => Ok(case["object"].clone()),
            };
            let got = match (object, key) {
                (Err(_), _) => "float_not_allowed",
                (Ok(_), Err(_)) => "bad_key",
                (Ok(object), Ok(key)) => {
                    match verify(&object, case["expected_ctx"].as_str().expect("ctx"), &key) {
                        Ok(()) => "valid",
                        Err(SignatureError::WrongCtx) => "wrong_ctx",
                        Err(SignatureError::MissingSig) => "missing_sig",
                        Err(SignatureError::BadSigEncoding) => "bad_sig_encoding",
                        Err(SignatureError::BadSignature) => "bad_signature",
                        Err(e) => panic!("{id}: unexpected {e}"),
                    }
                }
            };
            assert_eq!(got, expected, "{id}");
        }
    }

    /// The signing cases verify too: the signing input is the canonical JSON
    /// without sig, whatever sig the object carried before.
    #[test]
    fn signed_objects_of_the_vectors_verify() {
        let vectors = vectors();
        for case in vectors["sign"].as_array().expect("sign cases") {
            let key_id = case["key"].as_str().expect("key");
            let key = vectors["keys"]
                .as_array()
                .expect("keys")
                .iter()
                .find(|k| k["id"] == key_id)
                .expect("key of the case");
            let key = decode_public_key(key["public_key"].as_str().expect("public key"))
                .expect("public key");
            let mut unsigned = case["signed"].as_object().expect("signed").clone();
            unsigned.remove("sig");
            let input = canonical::to_canonical(&Value::Object(unsigned)).expect("canonical");
            assert_eq!(
                input,
                case["signing_input"].as_str().expect("input").as_bytes(),
                "{}",
                case["id"]
            );
            verify(&case["signed"], "usir:test:v1", &key).expect("signed object verifies");
        }
    }

    #[test]
    fn base64url_is_strict() {
        assert_eq!(b64url_decode("AQID"), Some(vec![1, 2, 3]));
        assert_eq!(b64url_decode("AQI"), Some(vec![1, 2]));
        assert_eq!(b64url_decode("AQI="), None);
        assert_eq!(b64url_decode("AQJ"), None, "stray bits");
        assert_eq!(b64url_decode("+/8"), None);
        assert_eq!(b64url_decode("A"), None);
        assert!(decode_public_key("AQID").is_err());
    }
}
