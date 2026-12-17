// SPDX-License-Identifier: AGPL-3.0-only

//! Second-verification signatures (contracts/formats/identity.md).
//!
//! Confirms with the identity key an action that cannot be undone, for
//! `POST /_usir/client/v1/auth/reauth/verify`: signed by the current key over
//! the `reauth_id` of `reauth/start` and its purpose, bound to the server's
//! name. Its `ctx` is not that of a login, so neither kind of signature passes
//! for the other.

use std::fmt;

use usir_types::time::Timestamp;

use crate::b64;
use crate::canonical_json::Value;
use crate::key_login::{SignError, check_signable};
use crate::seed::IdentityKey;
use crate::signed::{self, FirstCheck, has_fields, is_v1, object_with, ts_of};
use crate::signing::{self, PublicKey};

/// `ctx` of a second-verification signature.
pub const REAUTH_CTX: &str = "usir:key-reauth:v1";
/// Bytes of a `reauth_id`.
pub const REAUTH_ID_BYTES: usize = 32;

const FIELDS: [&str; 7] = ["ctx", "purpose", "reauth_id", "server_name", "sig", "ts", "v"];

/// What a second verification confirms: the purposes of `reauth/start` (C3).
/// The app explains the purpose to the user before signing and signs no
/// other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReauthPurpose {
    /// Matrix user-interactive authentication: removing a device or resetting
    /// cross-signing.
    MatrixUia,
    /// Deleting the account.
    Deactivate,
}

impl ReauthPurpose {
    /// Every purpose, in the order of C3.
    pub const ALL: [Self; 2] = [Self::MatrixUia, Self::Deactivate];

    /// The name in C3 and in the signature.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MatrixUia => "matrix_uia",
            Self::Deactivate => "deactivate",
        }
    }

    /// The purpose of a C3 name, or `None` for one the app does not know.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == name)
    }
}

/// The signature object confirming `purpose` for `reauth_id` on `server_name`.
pub fn key_reauth(
    key: &IdentityKey,
    server_name: &str,
    reauth_id: &[u8; REAUTH_ID_BYTES],
    purpose: ReauthPurpose,
    ts: Timestamp,
) -> Result<Value, SignError> {
    check_signable(server_name, ts)?;
    let mut object = object_with(
        REAUTH_CTX,
        vec![
            ("server_name", server_name.into()),
            ("reauth_id", b64::encode(reauth_id).into()),
            ("purpose", purpose.as_str().into()),
            ("ts", ts.as_millis().into()),
        ],
    );
    key.sign(&mut object)
        .expect("a second-verification signature is canonical JSON");
    Ok(Value::Object(object))
}

/// Why a second-verification signature is refused. The server answers each of
/// them with `USIR_AUTH_KEY_SIGNATURE_INVALID`; [`KeyReauthError::code`]
/// gives the finer reason code of `contracts/testvectors/identity/key-reauth.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyReauthError {
    /// Not an object, outside the limits of canonical JSON, other fields, or
    /// a field of the wrong kind.
    Malformed,
    /// `ctx` is not `usir:key-reauth:v1`, for example a login signature.
    WrongCtx,
    /// A later version of the format.
    UnsupportedVersion,
    /// `sig` is not 64 bytes of strict base64url.
    BadSigEncoding,
    /// The signature does not verify with the account's current key.
    BadSignature,
    /// Signed for another server.
    WrongServer,
    /// Not the `reauth_id` the server issued for this account.
    WrongReauthId,
    /// Another purpose than the one of `reauth/start`.
    WrongPurpose,
    /// `ts` is more than 10 minutes off.
    TsOutOfRange,
}

impl KeyReauthError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::WrongCtx => "wrong_ctx",
            Self::UnsupportedVersion => "unsupported_version",
            Self::BadSigEncoding => "bad_sig_encoding",
            Self::BadSignature => "bad_signature",
            Self::WrongServer => "wrong_server",
            Self::WrongReauthId => "wrong_reauth_id",
            Self::WrongPurpose => "wrong_purpose",
            Self::TsOutOfRange => "ts_out_of_range",
        }
    }
}

impl From<FirstCheck> for KeyReauthError {
    fn from(check: FirstCheck) -> Self {
        match check {
            FirstCheck::Malformed => Self::Malformed,
            FirstCheck::WrongCtx => Self::WrongCtx,
            FirstCheck::UnsupportedVersion => Self::UnsupportedVersion,
        }
    }
}

impl fmt::Display for KeyReauthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for KeyReauthError {}

/// Checks a second-verification signature as the server does, in the order
/// of identity.md, against what the server stored at `reauth/start`. Whether
/// the `reauth_id` was already used or has expired is the server's own
/// bookkeeping and not checked here.
pub fn verify_key_reauth(
    value: &Value,
    public_key: &PublicKey,
    server_name: &str,
    reauth_id: &[u8; REAUTH_ID_BYTES],
    purpose: ReauthPurpose,
    now: Timestamp,
) -> Result<(), KeyReauthError> {
    use KeyReauthError::Malformed;
    let object = signed::first_checks(value, REAUTH_CTX)?;
    if !has_fields(object, &FIELDS, &[]) || !is_v1(object.get("v")) {
        return Err(Malformed);
    }
    let signed_server = object.get("server_name").and_then(Value::as_str).ok_or(Malformed)?;
    let signed_id = object
        .get("reauth_id")
        .and_then(Value::as_str)
        .and_then(b64::decode_array::<REAUTH_ID_BYTES>)
        .ok_or(Malformed)?;
    let signed_purpose = object.get("purpose").and_then(Value::as_str).ok_or(Malformed)?;
    let ts = ts_of(object.get("ts")).ok_or(Malformed)?;
    object.get("sig").and_then(Value::as_str).ok_or(Malformed)?;
    if !signed::sig_encoding_ok(object) {
        return Err(KeyReauthError::BadSigEncoding);
    }
    signing::verify(value, REAUTH_CTX, public_key).map_err(|_| KeyReauthError::BadSignature)?;
    if signed_server != server_name {
        return Err(KeyReauthError::WrongServer);
    }
    if signed_id != *reauth_id {
        return Err(KeyReauthError::WrongReauthId);
    }
    if signed_purpose != purpose.as_str() {
        return Err(KeyReauthError::WrongPurpose);
    }
    if !signed::within_skew(ts, now.as_millis()) {
        return Err(KeyReauthError::TsOutOfRange);
    }
    Ok(())
}

/// [`verify_key_reauth`] of JSON text, as a server reads a request body.
pub fn verify_key_reauth_text(
    text: &str,
    public_key: &PublicKey,
    server_name: &str,
    reauth_id: &[u8; REAUTH_ID_BYTES],
    purpose: ReauthPurpose,
    now: Timestamp,
) -> Result<(), KeyReauthError> {
    let value = crate::canonical_json::parse(text).map_err(|_| KeyReauthError::Malformed)?;
    verify_key_reauth(&value, public_key, server_name, reauth_id, purpose, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key_login::{KeyLoginError, key_login, verify_key_login};
    use crate::seed::IdentitySeed;

    #[test]
    fn sign_and_check() {
        let key = IdentitySeed::from_bytes([3; 16]).identity_key();
        let now = Timestamp::from_millis(1_797_465_600_000);
        let reauth = key_reauth(&key, "hs1.usir.test", &[5; 32], ReauthPurpose::Deactivate, now).unwrap();
        let check = |purpose| verify_key_reauth(&reauth, &key.public_key(), "hs1.usir.test", &[5; 32], purpose, now);
        assert_eq!(check(ReauthPurpose::Deactivate), Ok(()));
        assert_eq!(check(ReauthPurpose::MatrixUia), Err(KeyReauthError::WrongPurpose));
        assert_eq!(
            verify_key_reauth(
                &reauth,
                &key.public_key(),
                "hs1.usir.test",
                &[6; 32],
                ReauthPurpose::Deactivate,
                now
            ),
            Err(KeyReauthError::WrongReauthId)
        );
    }

    #[test]
    fn logins_and_second_verifications_do_not_pass_for_each_other() {
        let key = IdentitySeed::from_bytes([3; 16]).identity_key();
        let now = Timestamp::from_millis(1_797_465_600_000);
        let login = key_login(&key, "hs1.usir.test", &[5; 32], now).unwrap();
        let reauth = key_reauth(&key, "hs1.usir.test", &[5; 32], ReauthPurpose::MatrixUia, now).unwrap();
        assert_eq!(
            verify_key_reauth(
                &login,
                &key.public_key(),
                "hs1.usir.test",
                &[5; 32],
                ReauthPurpose::MatrixUia,
                now
            ),
            Err(KeyReauthError::WrongCtx)
        );
        assert_eq!(
            verify_key_login(&reauth, &key.public_key(), "hs1.usir.test", &[5; 32], now),
            Err(KeyLoginError::WrongCtx)
        );
    }

    #[test]
    fn purposes_by_name() {
        for purpose in ReauthPurpose::ALL {
            assert_eq!(ReauthPurpose::parse(purpose.as_str()), Some(purpose));
        }
        assert_eq!(ReauthPurpose::parse("login"), None);
    }
}
