// SPDX-License-Identifier: AGPL-3.0-only

//! Key-login signatures (contracts/formats/identity.md).
//!
//! The answer to a key challenge of `POST /_usir/client/v1/auth/key/verify`,
//! and to the `reauth_id` of a second verification: signed by the identity key
//! (the root key at registration, the current key afterwards), bound to the
//! server's name. The server checks it; [`verify_key_login`] does the same
//! checks so the client is tested against the same vectors.

use std::fmt;

use usir_types::time::Timestamp;

use crate::b64;
use crate::canonical_json::{MAX_SAFE_INTEGER, Object, Value};
use crate::seed::IdentityKey;
use crate::signing::{self, PublicKey};

/// `ctx` of a key-login signature.
pub const LOGIN_CTX: &str = "usir:key-login:v1";
/// Bytes of a challenge or a `reauth_id`.
pub const CHALLENGE_BYTES: usize = 32;
/// How far `ts` may be from the server's clock, inclusive.
pub const MAX_SKEW_MS: i64 = 10 * 60 * 1000;

const FIELDS: [&str; 6] = ["challenge", "ctx", "server_name", "sig", "ts", "v"];

/// The signature object for `challenge` on `server_name`.
pub fn key_login(key: &IdentityKey, server_name: &str, challenge: &[u8; CHALLENGE_BYTES], ts: Timestamp) -> Value {
    let mut object = Object::new();
    object.insert("v".to_owned(), Value::Integer(1));
    object.insert("ctx".to_owned(), LOGIN_CTX.into());
    object.insert("server_name".to_owned(), server_name.into());
    object.insert("challenge".to_owned(), b64::encode(challenge).into());
    object.insert("ts".to_owned(), ts.as_millis().into());
    key.sign(&mut object).expect("a key-login signature is canonical JSON");
    Value::Object(object)
}

/// Why a key-login signature is refused. The server answers each of them
/// with `USIR_AUTH_KEY_SIGNATURE_INVALID`; [`KeyLoginError::code`] gives the
/// finer reason code of `contracts/testvectors/identity/key-login.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyLoginError {
    /// Not an object, other fields, or a field of the wrong kind.
    Malformed,
    /// `ctx` is not `usir:key-login:v1`.
    WrongCtx,
    /// `sig` is not 64 bytes of strict base64url.
    BadSigEncoding,
    /// The signature does not verify with the account's key.
    BadSignature,
    /// Signed for another server.
    WrongServer,
    /// Not the challenge the server issued.
    WrongChallenge,
    /// `ts` is more than 10 minutes off.
    TsOutOfRange,
}

impl KeyLoginError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::WrongCtx => "wrong_ctx",
            Self::BadSigEncoding => "bad_sig_encoding",
            Self::BadSignature => "bad_signature",
            Self::WrongServer => "wrong_server",
            Self::WrongChallenge => "wrong_challenge",
            Self::TsOutOfRange => "ts_out_of_range",
        }
    }
}

impl fmt::Display for KeyLoginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for KeyLoginError {}

/// Checks a key-login signature as the server does, in the order of
/// identity.md. Whether the challenge was already used is the server's own
/// bookkeeping and not checked here.
pub fn verify_key_login(
    value: &Value,
    public_key: &PublicKey,
    server_name: &str,
    challenge: &[u8; CHALLENGE_BYTES],
    now: Timestamp,
) -> Result<(), KeyLoginError> {
    use KeyLoginError::Malformed;
    let object = value.as_object().ok_or(Malformed)?;
    if object.get("ctx").and_then(Value::as_str) != Some(LOGIN_CTX) {
        return Err(KeyLoginError::WrongCtx);
    }
    let shape_ok = object.len() == FIELDS.len()
        && FIELDS.iter().all(|f| object.contains_key(*f))
        && object.get("v").and_then(Value::as_integer) == Some(1);
    if !shape_ok {
        return Err(Malformed);
    }
    let signed_server = object.get("server_name").and_then(Value::as_str).ok_or(Malformed)?;
    let signed_challenge = object
        .get("challenge")
        .and_then(Value::as_str)
        .and_then(b64::decode_array::<CHALLENGE_BYTES>)
        .ok_or(Malformed)?;
    let ts = object
        .get("ts")
        .and_then(Value::as_integer)
        .filter(|ts| (0..=MAX_SAFE_INTEGER).contains(ts))
        .ok_or(Malformed)?;
    let sig = object.get("sig").and_then(Value::as_str).ok_or(Malformed)?;
    if !signing::sig_encoding_ok(sig) {
        return Err(KeyLoginError::BadSigEncoding);
    }
    signing::verify(value, LOGIN_CTX, public_key).map_err(|_| KeyLoginError::BadSignature)?;
    if signed_server != server_name {
        return Err(KeyLoginError::WrongServer);
    }
    if signed_challenge != *challenge {
        return Err(KeyLoginError::WrongChallenge);
    }
    if (ts - now.as_millis()).abs() > MAX_SKEW_MS {
        return Err(KeyLoginError::TsOutOfRange);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::IdentitySeed;

    #[test]
    fn sign_and_check() {
        let key = IdentitySeed::from_bytes([3; 16]).identity_key();
        let now = Timestamp::from_millis(1_797_465_600_000);
        let login = key_login(&key, "hs1.usir.test", &[5; 32], now);
        let check = |server: &str, challenge: &[u8; 32], at: i64| {
            verify_key_login(&login, &key.public_key(), server, challenge, Timestamp::from_millis(at))
        };
        assert_eq!(check("hs1.usir.test", &[5; 32], now.as_millis() + MAX_SKEW_MS), Ok(()));
        assert_eq!(
            check("hs2.usir.test", &[5; 32], now.as_millis()),
            Err(KeyLoginError::WrongServer)
        );
        assert_eq!(
            check("hs1.usir.test", &[6; 32], now.as_millis()),
            Err(KeyLoginError::WrongChallenge)
        );
        assert_eq!(
            check("hs1.usir.test", &[5; 32], now.as_millis() - MAX_SKEW_MS - 1),
            Err(KeyLoginError::TsOutOfRange)
        );
    }
}
