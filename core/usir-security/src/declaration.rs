// SPDX-License-Identifier: AGPL-3.0-only

//! Identity declarations, key rotation statements and the rotation chain
//! (contracts/formats/identity.md).
//!
//! A declaration binds a key identity to the account's Matrix cross-signing
//! master key. It is signed twice: by that master key (`master_sig`), so only
//! whoever holds it can bind it, and then by the current identity key
//! (`sig`, which covers `master_sig`). Its chain holds every rotation
//! statement from the root key on, each signed by the key it replaces.
//! Contacts keep, per root ID, the longest chain they have seen and compare
//! every new one with it ([`compare_chains`]).
//!
//! The writers here check what they write: a rotation to the same key, a time
//! out of range or a declaration that would not pass its own checks is an
//! error, never a signature.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD_INDIFFERENT;
use ed25519_dalek::{Signature, Signer as _, SigningKey};
use usir_types::time::Timestamp;
use zeroize::Zeroizing;

use crate::account_id::{self, AccountIdError, AccountKind};
use crate::b64;
use crate::canonical_json::{Object, Value};
use crate::seed::IdentityKey;
use crate::signed::{self, FirstCheck, has_fields, is_v1, key_of, object_with, sig_encoding_ok, ts_of};
use crate::signing::{self, PublicKey};

/// `ctx` of an identity declaration.
pub const DECLARATION_CTX: &str = "usir:identity-declaration:v1";
/// `ctx` of a key rotation statement.
pub const ROTATION_CTX: &str = "usir:key-rotation:v1";
/// The most rotation statements a chain may hold.
pub const MAX_CHAIN: usize = 64;
/// A rotation statement's `ts` is midnight UTC of the day it was made.
pub const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// The cross-signing master key's signature of a declaration.
pub const MASTER_SIG: &str = "master_sig";

const DECLARATION_FIELDS: [&str; 10] = [
    "chain",
    "cross_signing_master_key",
    "ctx",
    "current_key",
    MASTER_SIG,
    "root_key",
    "sig",
    "ts",
    "user_id",
    "v",
];
/// The optional field of a declaration. Version 1 defines no keys in it.
const DECLARATION_OPTIONAL: [&str; 1] = ["ext"];
const ROTATION_FIELDS: [&str; 6] = ["ctx", "new_key", "prev_key", "sig", "ts", "v"];

/// Why a rotation statement or a declaration is not written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// A rotation from a key to itself.
    SameKey,
    /// A time before 1970 or after 2^53 − 1 milliseconds.
    TsOutOfRange,
    /// More than 64 rotation statements: the chain is full, and only a new
    /// key identity helps.
    ChainTooLong,
    /// No account ID of a key identity on this server name.
    AccountId(AccountIdError),
    /// What would be written fails its own checks, for example a chain that
    /// does not lead from the root key to the current key.
    Invalid(DeclarationError),
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SameKey => f.write_str("a rotation to the same key"),
            Self::TsOutOfRange => f.write_str("ts out of range"),
            Self::ChainTooLong => f.write_str("the rotation chain is full"),
            Self::AccountId(error) => write!(f, "account ID: {error}"),
            Self::Invalid(error) => write!(f, "would not verify: {error}"),
        }
    }
}

impl std::error::Error for WriteError {}

// ---------------------------------------------------------------------------
// Rotation statements

/// A rotation statement from `prev` to `new_key`, signed by `prev`. Its `ts`
/// is midnight UTC of the day of `now`: the chain is public, and the exact
/// time of a rotation is nobody's business.
pub fn rotation_statement(prev: &IdentityKey, new_key: &PublicKey, now: Timestamp) -> Result<Value, WriteError> {
    if prev.public_key() == *new_key {
        return Err(WriteError::SameKey);
    }
    let now = now.as_millis();
    if !signed::is_ts(now) {
        return Err(WriteError::TsOutOfRange);
    }
    let mut object = object_with(
        ROTATION_CTX,
        vec![
            ("prev_key", b64::encode(&prev.public_key()).into()),
            ("new_key", b64::encode(new_key).into()),
            ("ts", (now - now % DAY_MS).into()),
        ],
    );
    prev.sign(&mut object).expect("a rotation statement is canonical JSON");
    Ok(Value::Object(object))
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
    /// Not an object, outside the limits of canonical JSON, other fields, or
    /// a field of the wrong kind.
    Malformed,
    /// `ctx` is not `usir:key-rotation:v1`.
    WrongCtx,
    /// A later version of the format: ask the user to update the app.
    UnsupportedVersion,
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
            Self::UnsupportedVersion => "unsupported_version",
            Self::BadSigEncoding => "bad_sig_encoding",
            Self::BadSignature => "bad_signature",
        }
    }
}

impl From<FirstCheck> for RotationError {
    fn from(check: FirstCheck) -> Self {
        match check {
            FirstCheck::Malformed => Self::Malformed,
            FirstCheck::WrongCtx => Self::WrongCtx,
            FirstCheck::UnsupportedVersion => Self::UnsupportedVersion,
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
fn rotation_shape(object: &Object) -> Option<Rotation> {
    if !has_fields(object, &ROTATION_FIELDS, &[]) || !is_v1(object.get("v")) {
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

/// Checks one rotation statement on its own, for example one sent to a
/// contact or carried by a proof of possession, in the order of identity.md.
pub fn verify_rotation(value: &Value) -> Result<Rotation, RotationError> {
    let object = signed::first_checks(value, ROTATION_CTX)?;
    let rotation = rotation_shape(object).ok_or(RotationError::Malformed)?;
    if !sig_encoding_ok(object) {
        return Err(RotationError::BadSigEncoding);
    }
    signing::verify(value, ROTATION_CTX, &rotation.prev_key).map_err(|_| RotationError::BadSignature)?;
    Ok(rotation)
}

// ---------------------------------------------------------------------------
// The cross-signing master key

/// The account's Matrix cross-signing master key, which signs `master_sig`.
/// Read it from secret storage (`m.cross_signing.master`) only to sign a
/// declaration and drop it right after. Wiped when dropped (by
/// `ed25519_dalek`); `Debug` shows only the public key. Not `Clone`: there
/// is one copy of the private key to wipe.
pub struct MasterSigningKey(SigningKey);

impl MasterSigningKey {
    /// The key from its 32-byte Ed25519 private key.
    pub fn from_bytes(private_key: &[u8; 32]) -> Self {
        Self(SigningKey::from_bytes(private_key))
    }

    /// The key from the secret `m.cross_signing.master` of Matrix secret
    /// storage: the 32-byte private key in standard base64, which Matrix
    /// writes without padding and reads with or without. `None` for anything
    /// else, such as another length or other characters.
    pub fn from_secret(secret: &str) -> Option<Self> {
        let mut bytes = Zeroizing::new([0u8; 48]);
        let len = STANDARD_NO_PAD_INDIFFERENT.decode_slice(secret, bytes.as_mut()).ok()?;
        let private_key: &[u8; 32] = bytes.get(..len)?.try_into().ok()?;
        Some(Self::from_bytes(private_key))
    }

    /// The public key, to compare with the account's cross-signing master key
    /// before signing.
    pub fn public_key(&self) -> PublicKey {
        self.0.verifying_key().to_bytes()
    }
}

impl fmt::Debug for MasterSigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MasterSigningKey({})", b64::encode(&self.public_key()))
    }
}

/// What `master_sig` signs: the canonical JSON of the declaration without
/// `sig` and `master_sig`.
fn master_signing_input(object: &Object) -> Option<Vec<u8>> {
    let mut unsigned = object.clone();
    unsigned.remove(signing::SIG);
    unsigned.remove(MASTER_SIG);
    Value::Object(unsigned).to_canonical().ok().map(String::into_bytes)
}

// ---------------------------------------------------------------------------
// Declarations

/// An identity declaration signed by `master`, then by `current`. `chain`
/// holds the rotation statements from `root_key` to `current`, oldest first.
/// `account_master_key` is the cross-signing master key the account
/// publishes, as the server returns it and the SDK reports holding it: a
/// `master` with another public key is refused before anything is signed.
/// `ts` must be later than that of the declaration it replaces (identity.md);
/// the caller keeps track of that one. The result passes
/// [`verify_declaration`] for its own account and `account_master_key`, or
/// is an error.
pub fn declaration(
    current: &IdentityKey,
    root_key: &PublicKey,
    chain: Vec<Value>,
    server_name: &str,
    master: &MasterSigningKey,
    account_master_key: &PublicKey,
    ts: Timestamp,
) -> Result<Value, WriteError> {
    let user_id =
        account_id::user_id(&account_id::key_localpart(root_key), server_name).map_err(WriteError::AccountId)?;
    if !signed::is_ts(ts.as_millis()) {
        return Err(WriteError::TsOutOfRange);
    }
    if chain.len() > MAX_CHAIN {
        return Err(WriteError::ChainTooLong);
    }
    if master.public_key() != *account_master_key {
        return Err(WriteError::Invalid(DeclarationError::MasterKeyMismatch));
    }
    let mut object = object_with(
        DECLARATION_CTX,
        vec![
            ("root_key", b64::encode(root_key).into()),
            ("current_key", b64::encode(&current.public_key()).into()),
            ("chain", Value::Array(chain)),
            ("user_id", user_id.as_str().into()),
            ("cross_signing_master_key", b64::encode(account_master_key).into()),
            ("ts", ts.as_millis().into()),
        ],
    );
    let message = master_signing_input(&object).ok_or(WriteError::Invalid(DeclarationError::Malformed))?;
    let master_sig = master.0.sign(&message);
    object.insert(MASTER_SIG.to_owned(), b64::encode(&master_sig.to_bytes()).into());
    current
        .sign(&mut object)
        .map_err(|_| WriteError::Invalid(DeclarationError::Malformed))?;
    let value = Value::Object(object);
    verify_declaration(&value, &user_id, account_master_key).map_err(WriteError::Invalid)?;
    Ok(value)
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
    /// When it was made. Of two declarations with the same chain, the one
    /// with the larger `ts` is newer.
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

/// Why a declaration is refused, or an own chain
/// ([`own_chain`](crate::own_chain)), which goes through some of the same
/// checks. [`DeclarationError::code`] gives the reason code of
/// `contracts/testvectors/identity/declarations.json` and `own-chain.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeclarationError {
    /// Not an object, outside the limits of canonical JSON, other fields, or
    /// a field of the wrong kind, in the declaration or in its chain.
    Malformed,
    /// `ctx` is not `usir:identity-declaration:v1`.
    WrongCtx,
    /// A later version of the format, of the declaration or of a statement in
    /// its chain: ask the user to update the app, and do not show the contact
    /// as an impostor.
    UnsupportedVersion,
    /// More than 64 rotation statements.
    ChainTooLong,
    /// `sig` or `master_sig` is not 64 bytes of strict base64url.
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
    /// `master_sig` does not verify with `cross_signing_master_key`: the
    /// declaration names a master key that did not sign it.
    BadMasterSig,
    /// The account uses another cross-signing master key.
    MasterKeyMismatch,
}

impl DeclarationError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::WrongCtx => "wrong_ctx",
            Self::UnsupportedVersion => "unsupported_version",
            Self::ChainTooLong => "chain_too_long",
            Self::BadSigEncoding => "bad_sig_encoding",
            Self::UserIdMismatch => "user_id_mismatch",
            Self::RootKeyMismatch => "root_key_mismatch",
            Self::ChainBroken => "chain_broken",
            Self::ChainRepeatsKey => "chain_repeats_key",
            Self::ChainBadSignature => "chain_bad_signature",
            Self::BadSignature => "bad_signature",
            Self::BadMasterSig => "bad_master_sig",
            Self::MasterKeyMismatch => "master_key_mismatch",
        }
    }
}

impl From<FirstCheck> for DeclarationError {
    fn from(check: FirstCheck) -> Self {
        match check {
            FirstCheck::Malformed => Self::Malformed,
            FirstCheck::WrongCtx => Self::WrongCtx,
            FirstCheck::UnsupportedVersion => Self::UnsupportedVersion,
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
    if !has_fields(object, &DECLARATION_FIELDS, &DECLARATION_OPTIONAL) || !is_v1(object.get("v")) {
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
    object.get(MASTER_SIG).and_then(Value::as_str).ok_or(Malformed)?;
    let items = object.get("chain").and_then(Value::as_array).ok_or(Malformed)?;
    if object.get("ext").is_some_and(|ext| ext.as_object().is_none()) {
        return Err(Malformed);
    }
    let chain = chain_shape(items)?;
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

/// The length of a chain and the structure of its statements: steps 5 and 6
/// of a declaration, step 4 of an own chain.
pub(crate) fn chain_shape(items: &[Value]) -> Result<Vec<Rotation>, DeclarationError> {
    if items.len() > MAX_CHAIN {
        return Err(DeclarationError::ChainTooLong);
    }
    let mut chain = Vec::with_capacity(items.len());
    for item in items {
        let item = item.as_object().ok_or(DeclarationError::Malformed)?;
        if signed::newer_version(item) {
            return Err(DeclarationError::UnsupportedVersion);
        }
        chain.push(rotation_shape(item).ok_or(DeclarationError::Malformed)?);
    }
    Ok(chain)
}

/// Follows a chain from `root_key`: every statement starts at the key before
/// it, leads to a new one and is signed by the key it replaces (step 10 of a
/// declaration, step 6 of an own chain). `chain` is the [`chain_shape`] of
/// `items`. The keys from `root_key` on.
pub(crate) fn follow_chain(
    root_key: PublicKey,
    chain: &[Rotation],
    items: &[Value],
) -> Result<Vec<PublicKey>, DeclarationError> {
    let mut keys = vec![root_key];
    for (rotation, item) in chain.iter().zip(items) {
        if Some(&rotation.prev_key) != keys.last() {
            return Err(DeclarationError::ChainBroken);
        }
        if keys.contains(&rotation.new_key) {
            return Err(DeclarationError::ChainRepeatsKey);
        }
        signing::verify(item, ROTATION_CTX, &rotation.prev_key).map_err(|_| DeclarationError::ChainBadSignature)?;
        keys.push(rotation.new_key);
    }
    Ok(keys)
}

/// A declaration of `expected_user_id` that its current key signed, before
/// anything is said about the cross-signing master key.
struct SignedByCurrent<'a> {
    shape: Shape<'a>,
    keys: Vec<PublicKey>,
    master_sig: [u8; 64],
}

/// Steps 1 to 12 of the order of checks.
fn verify_signed_by_current<'a>(
    value: &'a Value,
    expected_user_id: &str,
) -> Result<SignedByCurrent<'a>, DeclarationError> {
    let object = signed::first_checks(value, DECLARATION_CTX)?;
    let shape = declaration_shape(object)?;
    let master_sig = object
        .get(MASTER_SIG)
        .and_then(Value::as_str)
        .and_then(b64::decode_array::<64>);
    let Some(master_sig) = master_sig.filter(|_| sig_encoding_ok(shape.object)) else {
        return Err(DeclarationError::BadSigEncoding);
    };
    if shape.user_id != expected_user_id {
        return Err(DeclarationError::UserIdMismatch);
    }
    if shape.root_id != account_id::root_id(&shape.root_key) {
        return Err(DeclarationError::RootKeyMismatch);
    }
    let items = object.get("chain").and_then(Value::as_array).unwrap_or_default();
    let keys = follow_chain(shape.root_key, &shape.chain, items)?;
    if keys.last() != Some(&shape.current_key) {
        return Err(DeclarationError::ChainBroken);
    }
    signing::verify(value, DECLARATION_CTX, &shape.current_key).map_err(|_| DeclarationError::BadSignature)?;
    Ok(SignedByCurrent {
        shape,
        keys,
        master_sig,
    })
}

/// The chain of a declaration of `expected_user_id` that its current key
/// signed: the statements, and the keys from the root key on. Whatever the
/// declaration says about the cross-signing master key does not matter.
pub(crate) fn signed_chain<'a>(
    value: &'a Value,
    expected_user_id: &str,
) -> Result<(&'a [Value], Vec<PublicKey>), DeclarationError> {
    let SignedByCurrent { shape, keys, .. } = verify_signed_by_current(value, expected_user_id)?;
    let items = shape.object.get("chain").and_then(Value::as_array).unwrap_or_default();
    Ok((items, keys))
}

/// The keys of the chain and the `ts` of a declaration of
/// `expected_user_id` that its current key signed, whatever master key it
/// binds: what the `ts` of a later one goes by.
pub(crate) fn signed_ts(value: &Value, expected_user_id: &str) -> Result<(Vec<PublicKey>, i64), DeclarationError> {
    let SignedByCurrent { shape, keys, .. } = verify_signed_by_current(value, expected_user_id)?;
    Ok((keys, shape.ts))
}

/// Every check of a declaration but the last: that the account uses the
/// cross-signing master key it binds is for the caller to compare.
pub(crate) fn verify_but_master_key(
    value: &Value,
    expected_user_id: &str,
) -> Result<VerifiedDeclaration, DeclarationError> {
    let SignedByCurrent {
        shape,
        keys,
        master_sig,
    } = verify_signed_by_current(value, expected_user_id)?;
    let master_ok = signing::verifying_key(&shape.master_key)
        .zip(master_signing_input(shape.object))
        .is_some_and(|(key, message)| key.verify_strict(&message, &Signature::from_bytes(&master_sig)).is_ok());
    if !master_ok {
        return Err(DeclarationError::BadMasterSig);
    }
    Ok(VerifiedDeclaration {
        user_id: shape.user_id.to_owned(),
        root_id: shape.root_id.to_owned(),
        keys,
        cross_signing_master_key: shape.master_key,
        ts: Timestamp::from_millis(shape.ts),
    })
}

/// Checks a declaration fetched from the profile of `expected_user_id`,
/// whose cross-signing master key is `actual_master_key`, in the order of
/// identity.md. Where the JSON text is at hand, use
/// [`verify_declaration_text`], which also refuses duplicate keys.
pub fn verify_declaration(
    value: &Value,
    expected_user_id: &str,
    actual_master_key: &PublicKey,
) -> Result<VerifiedDeclaration, DeclarationError> {
    let declaration = verify_but_master_key(value, expected_user_id)?;
    if declaration.cross_signing_master_key != *actual_master_key {
        return Err(DeclarationError::MasterKeyMismatch);
    }
    Ok(declaration)
}

/// [`verify_declaration`] of JSON text: text that does not parse strictly
/// (signing.md) is `malformed`, the first step.
pub fn verify_declaration_text(
    text: &str,
    expected_user_id: &str,
    actual_master_key: &PublicKey,
) -> Result<VerifiedDeclaration, DeclarationError> {
    let value = crate::canonical_json::parse(text).map_err(|_| DeclarationError::Malformed)?;
    verify_declaration(&value, expected_user_id, actual_master_key)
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

    fn master(byte: u8) -> MasterSigningKey {
        MasterSigningKey::from_bytes(&[byte; 32])
    }

    #[test]
    fn create_rotate_and_verify() {
        let (root, next) = (key(1), key(2));
        let master = master(9);
        let t = Timestamp::from_millis(1_797_465_600_000);
        let rotation = rotation_statement(&root, &next.public_key(), t).unwrap();
        assert_eq!(verify_rotation(&rotation).map(|r| r.new_key), Ok(next.public_key()));
        let decl = declaration(
            &next,
            &root.public_key(),
            vec![rotation],
            "hs1.usir.test",
            &master,
            &master.public_key(),
            t,
        )
        .unwrap();
        let user_id = account_id::user_id(&account_id::key_localpart(&root.public_key()), "hs1.usir.test").unwrap();
        let verified = verify_declaration(&decl, &user_id, &master.public_key()).unwrap();
        assert_eq!(verified.keys, vec![root.public_key(), next.public_key()]);
        assert_eq!(verified.current_key(), next.public_key());
        assert_eq!(verified.cross_signing_master_key, master.public_key());
        assert_eq!(
            verify_declaration(&decl, &user_id, &[8; 32]),
            Err(DeclarationError::MasterKeyMismatch)
        );
    }

    #[test]
    fn only_the_named_master_key_binds_it() {
        let (root, mallory) = (key(1), key(3));
        let (alice_master, mallory_master) = (master(9), master(10));
        let t = Timestamp::from_millis(1_797_465_600_000);
        let user_id = account_id::user_id(&account_id::key_localpart(&root.public_key()), "hs1.usir.test").unwrap();
        let decl = declaration(
            &root,
            &root.public_key(),
            vec![],
            "hs1.usir.test",
            &alice_master,
            &alice_master.public_key(),
            t,
        )
        .unwrap();
        let resigned = |master_sig: &str, by: &IdentityKey| {
            let mut object = decl.as_object().unwrap().clone();
            object.insert(MASTER_SIG.to_owned(), master_sig.into());
            by.sign(&mut object).unwrap();
            Value::Object(object)
        };
        // Signed by the root key, but master_sig is another key's: the name is not enough.
        let other = MasterSigningKey::from_bytes(&[10; 32])
            .0
            .sign(&master_signing_input(decl.as_object().unwrap()).unwrap());
        let other = b64::encode(&other.to_bytes());
        assert_eq!(
            verify_declaration(&resigned(&other, &root), &user_id, &alice_master.public_key()),
            Err(DeclarationError::BadMasterSig)
        );
        // A master_sig that is the declaration's own sig: valid encoding, wrong key.
        let own_sig = decl.as_object().unwrap()["sig"].as_str().unwrap().to_owned();
        assert_eq!(
            verify_declaration(&resigned(&own_sig, &root), &user_id, &alice_master.public_key()),
            Err(DeclarationError::BadMasterSig)
        );
        // Changing master_sig without signing again breaks sig, which comes first.
        let mut object = decl.as_object().unwrap().clone();
        object.insert(MASTER_SIG.to_owned(), other.as_str().into());
        assert_eq!(
            verify_declaration(&Value::Object(object), &user_id, &alice_master.public_key()),
            Err(DeclarationError::BadSignature)
        );
        // Nobody else's key signs for Alice's account; the writer refuses a master key
        // that is not the account's before it signs.
        assert_eq!(
            declaration(
                &mallory,
                &root.public_key(),
                vec![],
                "hs1.usir.test",
                &mallory_master,
                &alice_master.public_key(),
                t
            ),
            Err(WriteError::Invalid(DeclarationError::MasterKeyMismatch))
        );
    }

    #[test]
    fn master_keys_from_secret_storage() {
        let private = [7u8; 32];
        let public = MasterSigningKey::from_bytes(&private).public_key();
        let standard = base64::engine::general_purpose::STANDARD.encode(private);
        assert!(standard.ends_with('='));
        let unpadded = standard.trim_end_matches('=');
        for secret in [unpadded, standard.as_str()] {
            assert_eq!(
                MasterSigningKey::from_secret(secret).map(|k| k.public_key()),
                Some(public)
            );
        }
        let short = base64::engine::general_purpose::STANDARD_NO_PAD.encode([7u8; 31]);
        let long = base64::engine::general_purpose::STANDARD_NO_PAD.encode([7u8; 33]);
        let url_safe = b64::encode(&[0xfb; 32]);
        assert!(url_safe.contains('-') || url_safe.contains('_'));
        for secret in [short.as_str(), long.as_str(), url_safe.as_str(), "", " "] {
            assert!(MasterSigningKey::from_secret(secret).is_none(), "{secret:?}");
        }
        let with_space = format!("{unpadded} ");
        assert!(MasterSigningKey::from_secret(&with_space).is_none());
        let shown = format!("{:?}", MasterSigningKey::from_bytes(&private));
        assert_eq!(shown, format!("MasterSigningKey({})", b64::encode(&public)));
    }

    #[test]
    fn writers_refuse_what_would_not_verify() {
        let (root, next) = (key(1), key(2));
        let t = Timestamp::from_millis(1_797_465_600_000);
        assert_eq!(
            rotation_statement(&root, &root.public_key(), t),
            Err(WriteError::SameKey)
        );
        assert_eq!(
            rotation_statement(&root, &next.public_key(), Timestamp::from_millis(-1)),
            Err(WriteError::TsOutOfRange)
        );
        let late = Timestamp::from_millis(1_797_465_600_000 + 13 * 3_600_000 + 1);
        let rotation = rotation_statement(&root, &next.public_key(), late).unwrap();
        assert_eq!(verify_rotation(&rotation).unwrap().ts, t);
        let master = master(9);
        let account_master = master.public_key();
        // The chain does not lead to the key that signs.
        assert_eq!(
            declaration(
                &next,
                &root.public_key(),
                vec![],
                "hs1.usir.test",
                &master,
                &account_master,
                t
            ),
            Err(WriteError::Invalid(DeclarationError::ChainBroken))
        );
        assert!(matches!(
            declaration(
                &root,
                &root.public_key(),
                vec![],
                "bad server",
                &master,
                &account_master,
                t
            ),
            Err(WriteError::AccountId(_))
        ));
        assert_eq!(
            declaration(
                &root,
                &root.public_key(),
                vec![],
                "hs1.usir.test",
                &master,
                &account_master,
                Timestamp::from_millis(1 << 53)
            ),
            Err(WriteError::TsOutOfRange)
        );
    }

    #[test]
    fn versions_and_limits_come_first() {
        let root = key(1);
        let master = master(9);
        let t = Timestamp::from_millis(1_797_465_600_000);
        let decl = declaration(
            &root,
            &root.public_key(),
            vec![],
            "hs1.usir.test",
            &master,
            &master.public_key(),
            t,
        )
        .unwrap();
        let user_id = account_id::user_id(&account_id::key_localpart(&root.public_key()), "hs1.usir.test").unwrap();
        let with = |field: &str, value: Value| {
            let mut object = decl.as_object().unwrap().clone();
            object.insert(field.to_owned(), value);
            Value::Object(object)
        };
        let check = |value: &Value| verify_declaration(value, &user_id, &master.public_key()).err();
        assert_eq!(check(&with("v", 2.into())), Some(DeclarationError::UnsupportedVersion));
        assert_eq!(check(&with("v", 0.into())), Some(DeclarationError::Malformed));
        // Out of range anywhere, even where no check looks, is malformed and comes first.
        let huge = Value::Object([("n".to_owned(), Value::Integer(1 << 53))].into_iter().collect());
        assert_eq!(check(&with("ext", huge)), Some(DeclarationError::Malformed));
        let wrong_ctx_and_huge = {
            let mut object = with("ts", Value::Integer(i64::MAX)).as_object().unwrap().clone();
            object.insert("ctx".to_owned(), "other".into());
            Value::Object(object)
        };
        assert_eq!(check(&wrong_ctx_and_huge), Some(DeclarationError::Malformed));
        // ext is signed: adding one breaks the signature, and it must be an object.
        assert_eq!(
            check(&with("ext", Value::Object(Object::new()))),
            Some(DeclarationError::BadSignature)
        );
        assert_eq!(check(&with("ext", Value::Null)), Some(DeclarationError::Malformed));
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
