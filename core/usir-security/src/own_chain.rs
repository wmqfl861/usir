// SPDX-License-Identifier: AGPL-3.0-only

//! This device's own rotation chain: writing the secret that holds it, and
//! reading it back on a phone restored with the mnemonic
//! (contracts/formats/identity.md, "自己的链从哪里读、怎么核对").
//!
//! Such a phone takes its chain, in this order, from what it already has
//! (also what came with the seed in a key file, a backup file or a
//! migration), from the secret [`IDENTITY_CHAIN_SECRET`], from the transition
//! secret of a rotation (`org.usir.key_rotation`, which C2 reads and writes:
//! it keeps the old backup keys and hands over only the chain), and from the
//! declaration its current key signed. Passing the checks here says that
//! every step was signed by the key before it, not that the chain is this
//! identity's: whoever holds a retired key can make another one that ends
//! with the same current key. So a chain from anywhere else is not used,
//! whatever the checks say.

use crate::account_id::{self, AccountKind};
use crate::canonical_json::{self, Object, Value};
use crate::declaration::{self, DeclarationError};
use crate::signed::{has_fields, is_v1, newer_version};
use crate::signing::PublicKey;

/// The secret of Matrix secret storage that holds the chain of an identity
/// that rotated its key, under the key that its current seed's passphrase
/// opens.
pub const IDENTITY_CHAIN_SECRET: &str = "org.usir.identity_chain";

const FIELDS: [&str; 2] = ["chain", "v"];

/// An own chain that passed its checks, from the root key to the device's
/// current key. Empty for an identity that never rotated its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnChain {
    statements: Vec<Value>,
    keys: Vec<PublicKey>,
}

impl OwnChain {
    /// The chain of an identity that never rotated its key: `root_key` is
    /// its current key.
    pub fn unrotated(root_key: PublicKey) -> Self {
        Self {
            statements: Vec::new(),
            keys: vec![root_key],
        }
    }

    /// The rotation statements, oldest first, as the declaration holds them.
    pub fn statements(&self) -> &[Value] {
        &self.statements
    }

    /// The root key, then every new key.
    pub fn keys(&self) -> &[PublicKey] {
        &self.keys
    }

    /// The root key, which gives the account ID.
    pub fn root_key(&self) -> PublicKey {
        self.keys[0]
    }

    /// The current key.
    pub fn current_key(&self) -> PublicKey {
        *self.keys.last().expect("a chain has its root key")
    }

    /// The text of the secret [`IDENTITY_CHAIN_SECRET`] for this chain:
    /// canonical JSON, which [`read_identity_chain`] reads back. `None` for
    /// an identity that never rotated its key, which has no such secret.
    pub fn to_secret(&self) -> Option<String> {
        if self.statements.is_empty() {
            return None;
        }
        let mut object = Object::new();
        object.insert("v".to_owned(), Value::Integer(1));
        object.insert("chain".to_owned(), Value::Array(self.statements.clone()));
        let text = Value::Object(object).to_canonical();
        Some(text.expect("a chain that passed its checks is canonical JSON"))
    }
}

/// Checks `chain`, the array of rotation statements in a transition secret, a
/// key file or a backup file, for the key identity `user_id` whose current
/// key on this device is `current_key`: steps 4 to 7 of identity.md. An empty
/// one is [`DeclarationError::Malformed`]: an identity that never rotated has
/// none of these.
pub fn verify_own_chain(chain: &Value, user_id: &str, current_key: &PublicKey) -> Result<OwnChain, DeclarationError> {
    // Built from JSON the SDK read, it may still go beyond canonical JSON.
    if !chain.is_canonical() {
        return Err(DeclarationError::Malformed);
    }
    let items = chain.as_array().ok_or(DeclarationError::Malformed)?;
    let rotations = declaration::chain_shape(items)?;
    let root_key = rotations.first().ok_or(DeclarationError::Malformed)?.prev_key;
    let of_this_account = account_id::parse(user_id)
        .is_ok_and(|id| id.kind == AccountKind::Key && id.id_part == account_id::root_id(&root_key));
    if !of_this_account {
        return Err(DeclarationError::RootKeyMismatch);
    }
    let keys = declaration::follow_chain(root_key, &rotations, items)?;
    if keys.last() != Some(current_key) {
        return Err(DeclarationError::ChainBroken);
    }
    Ok(OwnChain {
        statements: items.to_vec(),
        keys,
    })
}

/// Reads the text of the secret [`IDENTITY_CHAIN_SECRET`] in the order of
/// identity.md. Any error means the same as no such secret, except that one
/// with [`DeclarationError::UnsupportedVersion`] is neither rewritten nor
/// deleted: a newer app wrote it.
pub fn read_identity_chain(secret: &str, user_id: &str, current_key: &PublicKey) -> Result<OwnChain, DeclarationError> {
    use DeclarationError::Malformed;
    let value = canonical_json::parse(secret).map_err(|_| Malformed)?;
    let object = value.as_object().filter(|_| value.is_canonical()).ok_or(Malformed)?;
    if newer_version(object) {
        return Err(DeclarationError::UnsupportedVersion);
    }
    if !has_fields(object, &FIELDS, &[]) || !is_v1(object.get("v")) {
        return Err(Malformed);
    }
    verify_own_chain(object.get("chain").ok_or(Malformed)?, user_id, current_key)
}

/// The own chain from the account's declaration in its profile, when the
/// device's current key signed it: steps 1 to 12 of a declaration. The
/// cross-signing master key it names does not matter; it changes when
/// cross-signing is reset, and the chain stays the same.
pub fn chain_of_declaration(
    declaration: &Value,
    user_id: &str,
    current_key: &PublicKey,
) -> Result<OwnChain, DeclarationError> {
    let (statements, keys) = declaration::signed_chain(declaration, user_id)?;
    if keys.last() != Some(current_key) {
        return Err(DeclarationError::ChainBroken);
    }
    Ok(OwnChain {
        statements: statements.to_vec(),
        keys,
    })
}

#[cfg(test)]
mod tests {
    use usir_types::time::Timestamp;

    use super::*;
    use crate::declaration::rotation_statement;
    use crate::seed::IdentitySeed;

    fn key(byte: u8) -> crate::seed::IdentityKey {
        IdentitySeed::from_bytes([byte; 16]).identity_key()
    }

    fn account(root: &PublicKey) -> String {
        account_id::user_id(&account_id::key_localpart(root), "hs1.usir.test").unwrap()
    }

    #[test]
    fn an_identity_that_never_rotated_has_no_secret() {
        let root = key(1).public_key();
        let chain = OwnChain::unrotated(root);
        assert_eq!((chain.root_key(), chain.current_key()), (root, root));
        assert!(chain.statements().is_empty());
        assert_eq!(chain.to_secret(), None);
        let empty = r#"{"chain":[],"v":1}"#;
        assert_eq!(
            read_identity_chain(empty, &account(&root), &root),
            Err(DeclarationError::Malformed)
        );
    }

    #[test]
    fn a_chain_is_read_only_for_the_key_identity_it_starts_from() {
        let (root, second) = (key(1), key(2));
        let now = Timestamp::from_millis(1_797_465_600_000);
        let statement = rotation_statement(&root, &second.public_key(), now).unwrap();
        let chain = Value::Array(vec![statement]);
        let read = |user_id: &str| verify_own_chain(&chain, user_id, &second.public_key());
        let got = read(&account(&root.public_key())).unwrap();
        assert_eq!(got.keys(), [root.public_key(), second.public_key()]);
        for other in [
            account(&second.public_key()).as_str(),
            "@uaaaaaaaaaaaaaaaa:hs1.usir.test",
            "@somebody:elsewhere.test",
            "",
        ] {
            assert_eq!(read(other), Err(DeclarationError::RootKeyMismatch), "{other}");
        }
    }
}
