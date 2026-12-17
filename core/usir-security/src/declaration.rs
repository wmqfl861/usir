// SPDX-License-Identifier: AGPL-3.0-only

//! Identity declarations, key rotation statements and the rotation chain
//! (contracts/formats/identity.md).
//!
//! A declaration binds a key identity to the account's Matrix cross-signing
//! master key and is signed by the current identity key. Its chain holds every
//! rotation statement from the root key on, each signed by the key it
//! replaces. Contacts keep, per root ID, the longest chain they have seen and
//! compare every new one with it ([`compare_chains`]).

use std::fmt;

use usir_types::time::Timestamp;

use crate::account_id::{self, AccountIdError, AccountKind};
use crate::b64;
use crate::canonical_json::{MAX_SAFE_INTEGER, Object, Value};
use crate::seed::IdentityKey;
use crate::signing::{self, PublicKey};

/// `ctx` of an identity declaration.
pub const DECLARATION_CTX: &str = "usir:identity-declaration:v1";
/// `ctx` of a key rotation statement.
pub const ROTATION_CTX: &str = "usir:key-rotation:v1";
/// The most rotation statements a chain may hold.
pub const MAX_CHAIN: usize = 64;

const DECLARATION_FIELDS: [&str; 9] = [
    "chain",
    "cross_signing_master_key",
    "ctx",
    "current_key",
    "root_key",
    "sig",
    "ts",
    "user_id",
    "v",
];
const ROTATION_FIELDS: [&str; 6] = ["ctx", "new_key", "prev_key", "sig", "ts", "v"];

fn has_exactly(object: &Object, fields: &[&str]) -> bool {
    object.len() == fields.len() && fields.iter().all(|f| object.contains_key(*f))
}

fn is_v1(value: Option<&Value>) -> bool {
    value.and_then(Value::as_integer) == Some(1)
}

fn ts_of(value: Option<&Value>) -> Option<i64> {
    value
        .and_then(Value::as_integer)
        .filter(|ts| (0..=MAX_SAFE_INTEGER).contains(ts))
}

fn key_of(value: Option<&Value>) -> Option<PublicKey> {
    b64::decode_array::<32>(value?.as_str()?)
}

fn object_with(ctx: &str, pairs: Vec<(&str, Value)>) -> Object {
    let mut object = Object::new();
    object.insert("v".to_owned(), Value::Integer(1));
    object.insert("ctx".to_owned(), Value::from(ctx));
    for (key, value) in pairs {
        object.insert(key.to_owned(), value);
    }
    object
}

// ---------------------------------------------------------------------------
// Rotation statements

/// A rotation statement from `prev` to `new_key`, signed by `prev`.
pub fn rotation_statement(prev: &IdentityKey, new_key: &PublicKey, ts: Timestamp) -> Value {
    let mut object = object_with(
        ROTATION_CTX,
        vec![
            ("prev_key", b64::encode(&prev.public_key()).into()),
            ("new_key", b64::encode(new_key).into()),
            ("ts", ts.as_millis().into()),
        ],
    );
    prev.sign(&mut object).expect("a rotation statement is canonical JSON");
    Value::Object(object)
}

/// A rotation statement that passed its checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rotation {
    /// The key that signed it and is replaced.
    pub prev_key: PublicKey,
    /// The key that replaces it.
    pub new_key: PublicKey,
    /// When it was made; only for display.
    pub ts: Timestamp,
}

/// Why a single rotation statement is refused. [`RotationError::code`] gives
/// the reason code of `contracts/testvectors/identity/declarations.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RotationError {
    /// Not an object, other fields, or a field of the wrong kind.
    Malformed,
    /// `ctx` is not `usir:key-rotation:v1`.
    WrongCtx,
    /// `sig` is not 64 bytes of strict base64url.
    BadSigEncoding,
    /// The signature of `prev_key` does not verify.
    BadSignature,
}

impl RotationError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::WrongCtx => "wrong_ctx",
            Self::BadSigEncoding => "bad_sig_encoding",
            Self::BadSignature => "bad_signature",
        }
    }
}

impl fmt::Display for RotationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for RotationError {}

/// The structure of a rotation statement without its ctx value and signature.
fn rotation_shape(value: &Value) -> Option<Rotation> {
    let object = value.as_object()?;
    if !has_exactly(object, &ROTATION_FIELDS) || !is_v1(object.get("v")) {
        return None;
    }
    object.get("ctx")?.as_str()?;
    object.get("sig")?.as_str()?;
    let prev_key = key_of(object.get("prev_key"))?;
    let new_key = key_of(object.get("new_key"))?;
    let ts = ts_of(object.get("ts"))?;
    (prev_key != new_key).then_some(Rotation {
        prev_key,
        new_key,
        ts: Timestamp::from_millis(ts),
    })
}

fn sig_encoding_ok(object: &Object) -> bool {
    object
        .get("sig")
        .and_then(Value::as_str)
        .is_some_and(signing::sig_encoding_ok)
}

/// Checks one rotation statement on its own, for example one sent to the
/// server or to a contact.
pub fn verify_rotation(value: &Value) -> Result<Rotation, RotationError> {
    let object = value.as_object().ok_or(RotationError::Malformed)?;
    if object.get("ctx").and_then(Value::as_str) != Some(ROTATION_CTX) {
        return Err(RotationError::WrongCtx);
    }
    let rotation = rotation_shape(value).ok_or(RotationError::Malformed)?;
    if !sig_encoding_ok(object) {
        return Err(RotationError::BadSigEncoding);
    }
    signing::verify(value, ROTATION_CTX, &rotation.prev_key).map_err(|_| RotationError::BadSignature)?;
    Ok(rotation)
}

// ---------------------------------------------------------------------------
// Declarations

/// An identity declaration signed by `current`. `chain` holds the rotation
/// statements from `root_key` to `current`, oldest first.
pub fn declaration(
    current: &IdentityKey,
    root_key: &PublicKey,
    chain: Vec<Value>,
    server_name: &str,
    master_key: &PublicKey,
    ts: Timestamp,
) -> Result<Value, AccountIdError> {
    let user_id = account_id::user_id(&account_id::key_localpart(root_key), server_name)?;
    let mut object = object_with(
        DECLARATION_CTX,
        vec![
            ("root_key", b64::encode(root_key).into()),
            ("current_key", b64::encode(&current.public_key()).into()),
            ("chain", Value::Array(chain)),
            ("user_id", user_id.into()),
            ("cross_signing_master_key", b64::encode(master_key).into()),
            ("ts", ts.as_millis().into()),
        ],
    );
    current.sign(&mut object).expect("a declaration is canonical JSON");
    Ok(Value::Object(object))
}

/// A declaration that passed every check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedDeclaration {
    /// The account.
    pub user_id: String,
    /// The root ID: the 32 characters of the account ID.
    pub root_id: String,
    /// The keys of the chain: the root key, then every new key, so the last
    /// one is the current key.
    pub keys: Vec<PublicKey>,
    /// The Matrix cross-signing master key it binds.
    pub cross_signing_master_key: PublicKey,
    /// When it was made; only for display.
    pub ts: Timestamp,
}

impl VerifiedDeclaration {
    /// The root key.
    pub fn root_key(&self) -> PublicKey {
        self.keys[0]
    }

    /// The current key.
    pub fn current_key(&self) -> PublicKey {
        *self.keys.last().expect("a chain has its root key")
    }
}

/// Why a declaration is refused. [`DeclarationError::code`] gives the reason
/// code of `contracts/testvectors/identity/declarations.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeclarationError {
    /// Not an object, other fields, or a field of the wrong kind.
    Malformed,
    /// `ctx` is not `usir:identity-declaration:v1`.
    WrongCtx,
    /// More than 64 rotation statements.
    ChainTooLong,
    /// `sig` is not 64 bytes of strict base64url.
    BadSigEncoding,
    /// Not the account it was fetched for.
    UserIdMismatch,
    /// The account ID does not come from `root_key`.
    RootKeyMismatch,
    /// The chain does not lead from `root_key` to `current_key`.
    ChainBroken,
    /// A key appears twice in the chain.
    ChainRepeatsKey,
    /// A rotation statement's signature does not verify.
    ChainBadSignature,
    /// The declaration's signature does not verify with `current_key`.
    BadSignature,
    /// The account uses another cross-signing master key.
    MasterKeyMismatch,
}

impl DeclarationError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::WrongCtx => "wrong_ctx",
            Self::ChainTooLong => "chain_too_long",
            Self::BadSigEncoding => "bad_sig_encoding",
            Self::UserIdMismatch => "user_id_mismatch",
            Self::RootKeyMismatch => "root_key_mismatch",
            Self::ChainBroken => "chain_broken",
            Self::ChainRepeatsKey => "chain_repeats_key",
            Self::ChainBadSignature => "chain_bad_signature",
            Self::BadSignature => "bad_signature",
            Self::MasterKeyMismatch => "master_key_mismatch",
        }
    }
}

impl fmt::Display for DeclarationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for DeclarationError {}

struct Shape<'a> {
    object: &'a Object,
    user_id: &'a str,
    root_id: &'a str,
    root_key: PublicKey,
    current_key: PublicKey,
    master_key: PublicKey,
    ts: i64,
    chain: Vec<Rotation>,
}

fn declaration_shape(object: &Object) -> Result<Shape<'_>, DeclarationError> {
    use DeclarationError::Malformed;
    if !has_exactly(object, &DECLARATION_FIELDS) || !is_v1(object.get("v")) {
        return Err(Malformed);
    }
    let root_key = key_of(object.get("root_key")).ok_or(Malformed)?;
    let current_key = key_of(object.get("current_key")).ok_or(Malformed)?;
    let master_key = key_of(object.get("cross_signing_master_key")).ok_or(Malformed)?;
    let user_id = object.get("user_id").and_then(Value::as_str).ok_or(Malformed)?;
    let parsed = account_id::parse(user_id).map_err(|_| Malformed)?;
    if parsed.kind != AccountKind::Key {
        return Err(Malformed);
    }
    let ts = ts_of(object.get("ts")).ok_or(Malformed)?;
    object.get("sig").and_then(Value::as_str).ok_or(Malformed)?;
    let items = object.get("chain").and_then(Value::as_array).ok_or(Malformed)?;
    if items.len() > MAX_CHAIN {
        return Err(DeclarationError::ChainTooLong);
    }
    let chain = items
        .iter()
        .map(rotation_shape)
        .collect::<Option<Vec<_>>>()
        .ok_or(Malformed)?;
    Ok(Shape {
        object,
        user_id,
        root_id: parsed.id_part,
        root_key,
        current_key,
        master_key,
        ts,
        chain,
    })
}

/// Checks a declaration fetched from the profile of `expected_user_id`,
/// whose cross-signing master key is `actual_master_key`, in the order of
/// identity.md.
pub fn verify_declaration(
    value: &Value,
    expected_user_id: &str,
    actual_master_key: &PublicKey,
) -> Result<VerifiedDeclaration, DeclarationError> {
    let object = value.as_object().ok_or(DeclarationError::Malformed)?;
    if object.get("ctx").and_then(Value::as_str) != Some(DECLARATION_CTX) {
        return Err(DeclarationError::WrongCtx);
    }
    let shape = declaration_shape(object)?;
    if !sig_encoding_ok(shape.object) {
        return Err(DeclarationError::BadSigEncoding);
    }
    if shape.user_id != expected_user_id {
        return Err(DeclarationError::UserIdMismatch);
    }
    if shape.root_id != account_id::root_id(&shape.root_key) {
        return Err(DeclarationError::RootKeyMismatch);
    }
    let mut keys = vec![shape.root_key];
    let items = object.get("chain").and_then(Value::as_array).unwrap_or_default();
    for (rotation, item) in shape.chain.iter().zip(items) {
        if Some(&rotation.prev_key) != keys.last() {
            return Err(DeclarationError::ChainBroken);
        }
        if keys.contains(&rotation.new_key) {
            return Err(DeclarationError::ChainRepeatsKey);
        }
        signing::verify(item, ROTATION_CTX, &rotation.prev_key).map_err(|_| DeclarationError::ChainBadSignature)?;
        keys.push(rotation.new_key);
    }
    if keys.last() != Some(&shape.current_key) {
        return Err(DeclarationError::ChainBroken);
    }
    signing::verify(value, DECLARATION_CTX, &shape.current_key).map_err(|_| DeclarationError::BadSignature)?;
    if shape.master_key != *actual_master_key {
        return Err(DeclarationError::MasterKeyMismatch);
    }
    Ok(VerifiedDeclaration {
        user_id: shape.user_id.to_owned(),
        root_id: shape.root_id.to_owned(),
        keys,
        cross_signing_master_key: shape.master_key,
        ts: Timestamp::from_millis(shape.ts),
    })
}

// ---------------------------------------------------------------------------
// The rotation chain

/// How a verified chain compares with the longest one known for its root ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainComparison {
    /// Nothing known yet: keep this chain.
    New,
    /// The known chain.
    Same,
    /// The known chain and more: the contact rotated; keep this one.
    Extended,
    /// The start of the known chain: warn, not the contact.
    Shorter,
    /// Neither starts the other: warn, not the contact.
    Forked,
}

impl ChainComparison {
    /// The result code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Same => "same",
            Self::Extended => "extended",
            Self::Shorter => "shorter",
            Self::Forked => "forked",
        }
    }

    /// Whether the declaration counts as the contact's own.
    pub fn is_trusted(self) -> bool {
        matches!(self, Self::New | Self::Same | Self::Extended)
    }
}

/// Compares the keys of a verified chain ([`VerifiedDeclaration::keys`]) with
/// those of the longest chain known for the same root ID.
pub fn compare_chains(known: Option<&[PublicKey]>, seen: &[PublicKey]) -> ChainComparison {
    let Some(known) = known else {
        return ChainComparison::New;
    };
    if seen == known {
        ChainComparison::Same
    } else if seen.starts_with(known) {
        ChainComparison::Extended
    } else if known.starts_with(seen) {
        ChainComparison::Shorter
    } else {
        ChainComparison::Forked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::IdentitySeed;

    fn key(byte: u8) -> IdentityKey {
        IdentitySeed::from_bytes([byte; 16]).identity_key()
    }

    #[test]
    fn create_rotate_and_verify() {
        let (root, next) = (key(1), key(2));
        let master = [9u8; 32];
        let t = Timestamp::from_millis(1_797_465_600_000);
        let rotation = rotation_statement(&root, &next.public_key(), t);
        assert_eq!(verify_rotation(&rotation).map(|r| r.new_key), Ok(next.public_key()));
        let decl = declaration(&next, &root.public_key(), vec![rotation], "hs1.usir.test", &master, t).unwrap();
        let user_id = account_id::user_id(&account_id::key_localpart(&root.public_key()), "hs1.usir.test").unwrap();
        let verified = verify_declaration(&decl, &user_id, &master).unwrap();
        assert_eq!(verified.keys, vec![root.public_key(), next.public_key()]);
        assert_eq!(verified.current_key(), next.public_key());
        assert_eq!(
            verify_declaration(&decl, &user_id, &[8; 32]),
            Err(DeclarationError::MasterKeyMismatch)
        );
    }

    #[test]
    fn comparisons() {
        let (a, b, c) = ([1u8; 32], [2u8; 32], [3u8; 32]);
        assert_eq!(compare_chains(None, &[a]), ChainComparison::New);
        assert_eq!(compare_chains(Some(&[a, b]), &[a, b]), ChainComparison::Same);
        assert_eq!(compare_chains(Some(&[a]), &[a, b]), ChainComparison::Extended);
        assert_eq!(compare_chains(Some(&[a, b]), &[a]), ChainComparison::Shorter);
        assert_eq!(compare_chains(Some(&[a, b]), &[a, c]), ChainComparison::Forked);
        assert!(!ChainComparison::Shorter.is_trusted());
    }
}
