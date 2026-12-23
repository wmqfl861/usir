// SPDX-License-Identifier: AGPL-3.0-only

//! Key-login signatures (contracts/formats/identity.md).
//!
//! The answer to a key challenge of `POST /_usir/client/v1/auth/key/verify`:
//! signed by the identity key (the root key at registration, the current key
//! afterwards), bound to the server's name. A second verification signs
//! something else ([`crate::key_reauth`]). The server checks the signature;
//! [`verify_key_login`] does the same checks so the client is tested against
//! the same vectors.

use std::fmt;

use usir_types::time::Timestamp;

use crate::b64;
use crate::canonical_json::Value;
use crate::seed::IdentityKey;
use crate::signed::{self, FirstCheck, has_fields, is_v1, object_with, ts_of};
use crate::signing::{self, PublicKey};

pub use crate::signed::MAX_SKEW_MS;

/// `ctx` of a key-login signature.
pub const LOGIN_CTX: &str = "usir:key-login:v1";
/// Bytes of a challenge.
pub const CHALLENGE_BYTES: usize = 32;

const FIELDS: [&str; 6] = ["challenge", "ctx", "server_name", "sig", "ts", "v"];

/// Why the app does not sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignError {
    /// Not a server name by account-id.md, or not in lower case. The name is
    /// the one the app determined itself, never the one a server reports.
    InvalidServerName,
    /// The clock is before 1970 or after 2^53 − 1 milliseconds.
    TsOutOfRange,
}

impl fmt::Display for SignError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidServerName => "not a lower-case server name",
            Self::TsOutOfRange => "ts out of range",
        })
    }
}

impl std::error::Error for SignError {}

pub(crate) fn check_signable(server_name: &str, ts: Timestamp) -> Result<(), SignError> {
    if !signed::signable_server_name(server_name) {
        return Err(SignError::InvalidServerName);
    }
    if !signed::is_ts(ts.as_millis()) {
        return Err(SignError::TsOutOfRange);
    }
    Ok(())
}

/// The signature object for `challenge` on `server_name`.
pub fn key_login(
    key: &IdentityKey,
    server_name: &str,
    challenge: &[u8; CHALLENGE_BYTES],
    ts: Timestamp,
) -> Result<Value, SignError> {
    check_signable(server_name, ts)?;
    let mut object = object_with(
        LOGIN_CTX,
        vec![
            ("server_name", server_name.into()),
            ("challenge", b64::encode(challenge).into()),
            ("ts", ts.as_millis().into()),
        ],
    );
    key.sign(&mut object).expect("a key-login signature is canonical JSON");
    Ok(Value::Object(object))
}

/// Why a key-login signature is refused. The server answers each of them
/// with `USIR_AUTH_KEY_SIGNATURE_INVALID`; [`KeyLoginError::code`] gives the
/// finer reason code of `contracts/testvectors/identity/key-login.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyLoginError {
    /// Not an object, outside the limits of canonical JSON, other fields, or
    /// a field of the wrong kind.
    Malformed,
    /// `ctx` is not `usir:key-login:v1`.
    WrongCtx,
    /// A later version of the format.
    UnsupportedVersion,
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
            Self::UnsupportedVersion => "unsupported_version",
            Self::BadSigEncoding => "bad_sig_encoding",
            Self::BadSignature => "bad_signature",
            Self::WrongServer => "wrong_server",
            Self::WrongChallenge => "wrong_challenge",
            Self::TsOutOfRange => "ts_out_of_range",
        }
    }
}

impl From<FirstCheck> for KeyLoginError {
    fn from(check: FirstCheck) -> Self {
        match check {
            FirstCheck::Malformed => Self::Malformed,
            FirstCheck::WrongCtx => Self::WrongCtx,
            FirstCheck::UnsupportedVersion => Self::UnsupportedVersion,
        }
    }
}

impl fmt::Display for KeyLoginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for KeyLoginError {}

/// Whether a server whose clock is at `there` takes what a phone signs whose
/// clock is at `here`.
pub fn is_in_time(here: Timestamp, there: Timestamp) -> bool {
    signed::within_skew(here.as_millis(), there.as_millis())
}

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
    let object = signed::first_checks(value, LOGIN_CTX)?;
    if !has_fields(object, &FIELDS, &[]) || !is_v1(object.get("v")) {
        return Err(Malformed);
    }
    let signed_server = object.get("server_name").and_then(Value::as_str).ok_or(Malformed)?;
    let signed_challenge = object
        .get("challenge")
        .and_then(Value::as_str)
        .and_then(b64::decode_array::<CHALLENGE_BYTES>)
        .ok_or(Malformed)?;
    let ts = ts_of(object.get("ts")).ok_or(Malformed)?;
    object.get("sig").and_then(Value::as_str).ok_or(Malformed)?;
    if !signed::sig_encoding_ok(object) {
        return Err(KeyLoginError::BadSigEncoding);
    }
    signing::verify(value, LOGIN_CTX, public_key).map_err(|_| KeyLoginError::BadSignature)?;
    if signed_server != server_name {
        return Err(KeyLoginError::WrongServer);
    }
    if signed_challenge != *challenge {
        return Err(KeyLoginError::WrongChallenge);
    }
    if !signed::within_skew(ts, now.as_millis()) {
        return Err(KeyLoginError::TsOutOfRange);
    }
    Ok(())
}

/// [`verify_key_login`] of JSON text, as a server reads a request body: text
/// that does not parse strictly (signing.md) is `malformed`.
pub fn verify_key_login_text(
    text: &str,
    public_key: &PublicKey,
    server_name: &str,
    challenge: &[u8; CHALLENGE_BYTES],
    now: Timestamp,
) -> Result<(), KeyLoginError> {
    let value = crate::canonical_json::parse(text).map_err(|_| KeyLoginError::Malformed)?;
    verify_key_login(&value, public_key, server_name, challenge, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::IdentitySeed;

    #[test]
    fn sign_and_check() {
        let key = IdentitySeed::from_bytes([3; 16]).identity_key();
        let now = Timestamp::from_millis(1_797_465_600_000);
        let login = key_login(&key, "hs1.usir.test", &[5; 32], now).unwrap();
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
        assert_eq!(
            check("hs1.usir.test", &[5; 32], i64::MIN),
            Err(KeyLoginError::TsOutOfRange)
        );
    }

    #[test]
    fn the_app_signs_only_lower_case_server_names() {
        let key = IdentitySeed::from_bytes([3; 16]).identity_key();
        let now = Timestamp::from_millis(1_797_465_600_000);
        assert_eq!(
            key_login(&key, "HS1.usir.test", &[5; 32], now),
            Err(SignError::InvalidServerName)
        );
        assert_eq!(
            key_login(&key, "hs1.usir.test", &[5; 32], Timestamp::from_millis(-1)),
            Err(SignError::TsOutOfRange)
        );
    }
}
