// SPDX-License-Identifier: AGPL-3.0-only

//! Proofs of possession of a new identity key (contracts/formats/identity.md).
//!
//! Submitted with a rotation statement to
//! `POST /_usir/client/v1/auth/key/rotate`: signed by the statement's
//! `new_key`, bound to the server's name, so the server knows that whoever
//! rotates holds the key they rotate to.

use std::fmt;

use usir_types::time::Timestamp;

use crate::canonical_json::Value;
use crate::declaration::{self, Rotation, RotationError};
use crate::key_login::{SignError, check_signable};
use crate::seed::IdentityKey;
use crate::signed::{self, FirstCheck, has_fields, is_v1, object_with, ts_of};
use crate::signing::{self, PublicKey};

/// `ctx` of a proof of possession.
pub const PROOF_CTX: &str = "usir:key-rotation-proof:v1";

const FIELDS: [&str; 6] = ["ctx", "rotation", "server_name", "sig", "ts", "v"];

/// Why the app does not write a proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProofWriteError {
    /// The server name or the time.
    Sign(SignError),
    /// The rotation statement fails its own checks.
    Rotation(RotationError),
    /// The rotation statement is to another key than the one signing.
    NotTheNewKey,
}

impl fmt::Display for ProofWriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sign(error) => error.fmt(f),
            Self::Rotation(error) => write!(f, "rotation statement: {error}"),
            Self::NotTheNewKey => f.write_str("the rotation is to another key"),
        }
    }
}

impl std::error::Error for ProofWriteError {}

/// The proof that the holder of `new` submits `rotation` to `server_name`.
pub fn rotation_proof(
    new: &IdentityKey,
    server_name: &str,
    rotation: &Value,
    ts: Timestamp,
) -> Result<Value, ProofWriteError> {
    check_signable(server_name, ts).map_err(ProofWriteError::Sign)?;
    let statement = declaration::verify_rotation(rotation).map_err(ProofWriteError::Rotation)?;
    if statement.new_key != new.public_key() {
        return Err(ProofWriteError::NotTheNewKey);
    }
    let mut object = object_with(
        PROOF_CTX,
        vec![
            ("server_name", server_name.into()),
            ("rotation", rotation.clone()),
            ("ts", ts.as_millis().into()),
        ],
    );
    new.sign(&mut object).expect("a proof of possession is canonical JSON");
    Ok(Value::Object(object))
}

/// Why a proof of possession is refused. [`RotationProofError::code`] gives
/// the reason code of `contracts/testvectors/identity/rotation-proof.json`;
/// the error codes of the answer are C3's (WP1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RotationProofError {
    /// Not an object, outside the limits of canonical JSON, other fields, or
    /// a field of the wrong kind.
    Malformed,
    /// `ctx` is not `usir:key-rotation-proof:v1`.
    WrongCtx,
    /// A later version of the format.
    UnsupportedVersion,
    /// The rotation statement fails one of its own checks.
    BadRotation(RotationError),
    /// `sig` is not 64 bytes of strict base64url.
    BadSigEncoding,
    /// Not signed by the rotation's `new_key`.
    BadSignature,
    /// Signed for another server.
    WrongServer,
    /// The rotation starts from another key than the account's current one.
    WrongPrevKey,
    /// `ts` is more than 10 minutes off.
    TsOutOfRange,
}

impl RotationProofError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::WrongCtx => "wrong_ctx",
            Self::UnsupportedVersion => "unsupported_version",
            Self::BadRotation(_) => "bad_rotation",
            Self::BadSigEncoding => "bad_sig_encoding",
            Self::BadSignature => "bad_signature",
            Self::WrongServer => "wrong_server",
            Self::WrongPrevKey => "wrong_prev_key",
            Self::TsOutOfRange => "ts_out_of_range",
        }
    }
}

impl From<FirstCheck> for RotationProofError {
    fn from(check: FirstCheck) -> Self {
        match check {
            FirstCheck::Malformed => Self::Malformed,
            FirstCheck::WrongCtx => Self::WrongCtx,
            FirstCheck::UnsupportedVersion => Self::UnsupportedVersion,
        }
    }
}

impl fmt::Display for RotationProofError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for RotationProofError {}

/// Checks a proof of possession as the server does, in the order of
/// identity.md, for an account whose current key is `current_key`. The
/// server's own bookkeeping (a `new_key` it already knows, a full chain, a
/// second statement for one key) is not checked here.
pub fn verify_rotation_proof(
    value: &Value,
    server_name: &str,
    current_key: &PublicKey,
    now: Timestamp,
) -> Result<Rotation, RotationProofError> {
    use RotationProofError::Malformed;
    let object = signed::first_checks(value, PROOF_CTX)?;
    if !has_fields(object, &FIELDS, &[]) || !is_v1(object.get("v")) {
        return Err(Malformed);
    }
    let signed_server = object.get("server_name").and_then(Value::as_str).ok_or(Malformed)?;
    let rotation = object
        .get("rotation")
        .filter(|r| r.as_object().is_some())
        .ok_or(Malformed)?;
    let ts = ts_of(object.get("ts")).ok_or(Malformed)?;
    object.get("sig").and_then(Value::as_str).ok_or(Malformed)?;
    let statement = declaration::verify_rotation(rotation).map_err(RotationProofError::BadRotation)?;
    if !signed::sig_encoding_ok(object) {
        return Err(RotationProofError::BadSigEncoding);
    }
    signing::verify(value, PROOF_CTX, &statement.new_key).map_err(|_| RotationProofError::BadSignature)?;
    if signed_server != server_name {
        return Err(RotationProofError::WrongServer);
    }
    if statement.prev_key != *current_key {
        return Err(RotationProofError::WrongPrevKey);
    }
    if !signed::within_skew(ts, now.as_millis()) {
        return Err(RotationProofError::TsOutOfRange);
    }
    Ok(statement)
}

/// [`verify_rotation_proof`] of JSON text, as the server reads the request
/// body: text that does not parse strictly (signing.md), the rotation
/// statement inside included, is `malformed`.
pub fn verify_rotation_proof_text(
    text: &str,
    server_name: &str,
    current_key: &PublicKey,
    now: Timestamp,
) -> Result<Rotation, RotationProofError> {
    let value = crate::canonical_json::parse(text).map_err(|_| RotationProofError::Malformed)?;
    verify_rotation_proof(&value, server_name, current_key, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::IdentitySeed;

    fn key(byte: u8) -> IdentityKey {
        IdentitySeed::from_bytes([byte; 16]).identity_key()
    }

    #[test]
    fn prove_and_check() {
        let (old, new) = (key(1), key(2));
        let now = Timestamp::from_millis(1_797_555_600_000);
        let rotation = declaration::rotation_statement(&old, &new.public_key(), now).unwrap();
        let proof = rotation_proof(&new, "hs1.usir.test", &rotation, now).unwrap();
        let verified = verify_rotation_proof(&proof, "hs1.usir.test", &old.public_key(), now).unwrap();
        assert_eq!(
            (verified.prev_key, verified.new_key),
            (old.public_key(), new.public_key())
        );
        assert_eq!(
            verify_rotation_proof(&proof, "hs1.usir.test", &new.public_key(), now),
            Err(RotationProofError::WrongPrevKey)
        );
        assert_eq!(
            verify_rotation_proof(&proof, "hs2.usir.test", &old.public_key(), now),
            Err(RotationProofError::WrongServer)
        );
    }

    #[test]
    fn a_duplicate_key_inside_the_rotation_is_malformed() {
        let (old, new) = (key(1), key(2));
        let now = Timestamp::from_millis(1_797_555_600_000);
        let rotation = declaration::rotation_statement(&old, &new.public_key(), now).unwrap();
        let proof = rotation_proof(&new, "hs1.usir.test", &rotation, now).unwrap();
        let text = proof.to_canonical().unwrap();
        let check = |text: &str| verify_rotation_proof_text(text, "hs1.usir.test", &old.public_key(), now);
        assert!(check(&text).is_ok());
        let new_key = crate::b64::encode(&new.public_key());
        let field = format!("\"new_key\":\"{new_key}\"");
        assert_eq!(text.matches(&field).count(), 1);
        let doubled = text.replace(
            &field,
            &format!("\"new_key\":\"{}\",{field}", crate::b64::encode(&key(3).public_key())),
        );
        assert_eq!(check(&doubled), Err(RotationProofError::Malformed));
    }

    #[test]
    fn only_the_new_key_proves() {
        let (old, new) = (key(1), key(2));
        let now = Timestamp::from_millis(1_797_555_600_000);
        let rotation = declaration::rotation_statement(&old, &new.public_key(), now).unwrap();
        assert_eq!(
            rotation_proof(&old, "hs1.usir.test", &rotation, now),
            Err(ProofWriteError::NotTheNewKey)
        );
        let mut broken = rotation.as_object().unwrap().clone();
        broken.insert("ts".to_owned(), 0.into());
        assert_eq!(
            rotation_proof(&new, "hs1.usir.test", &Value::Object(broken), now),
            Err(ProofWriteError::Rotation(RotationError::BadSignature))
        );
    }
}
