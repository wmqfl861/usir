// SPDX-License-Identifier: AGPL-3.0-only

//! This device's key identity in the platform's secure storage: the seed of
//! its current key, its account and its rotation chain, in one secret, so
//! that they never get out of step.
//!
//! The secret is a version byte, the 16 bytes of the seed, and then the
//! account ID and the chain as canonical JSON, and for a key that was made
//! here and has not logged in yet the field `new` ([`New`]). The seed is not
//! part of the JSON: reading it would leave copies in memory that nothing
//! wipes.

use usir_types::crypto::{RecoveryPassphrase, RecoverySecret};
use usir_types::identity::{IdentityPublicKey, MnemonicLanguage, OwnKeyIdentity, codes};
use usir_types::{ErrorKind, Result, SecretBytes, UserId, UsirError};

use crate::account_id::{self, AccountIdError};
use crate::canonical_json::{self, Object, Value};
use crate::mnemonic::Language;
use crate::own_chain::{self, OwnChain};
use crate::seed::{IdentitySeed, SEED_BYTES};
use crate::signed::has_fields;
use crate::{b64, contacts};

/// The name of the secret in the platform's secure storage.
pub(crate) const SECRET_NAME: &str = "identity.key";

const VERSION: u8 = 1;
const FIELDS: [&str; 2] = ["chain", "user_id"];
const NEW: &str = "new";
const NEW_FIELDS: [&str; 2] = ["backed_up", "language"];

/// The public part of this device's key identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Own {
    pub(crate) user_id: UserId,
    pub(crate) chain: OwnChain,
}

impl Own {
    /// The server name in the account ID, which signatures name.
    pub(crate) fn server_name(&self) -> &str {
        self.user_id
            .server_name()
            .expect("a key identity's account ID has a server name")
    }

    /// The key was rotated: the chain is not empty.
    pub(crate) fn is_rotated(&self) -> bool {
        !self.chain.statements().is_empty()
    }

    pub(crate) fn current_key(&self) -> IdentityPublicKey {
        IdentityPublicKey::new(b64::encode(&self.chain.current_key()))
    }

    pub(crate) fn identity(&self) -> OwnKeyIdentity {
        OwnKeyIdentity {
            user_id: self.user_id.clone(),
            root_key: IdentityPublicKey::new(b64::encode(&self.chain.root_key())),
            current_key: self.current_key(),
            rotations: u32::try_from(self.chain.statements().len()).expect("a chain has at most 64 rotations"),
        }
    }
}

/// What there is to know about a key that this phone made, until its account
/// is on this phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct New {
    /// The words that the user is shown.
    pub(crate) language: MnemonicLanguage,
    /// The user has shown that they have a backup of it.
    pub(crate) backed_up: bool,
}

impl New {
    fn to_json(self) -> Value {
        Value::Object(Object::from([
            ("backed_up".to_owned(), Value::Bool(self.backed_up)),
            ("language".to_owned(), Value::from(word_list(self.language).name())),
        ]))
    }

    fn from_json(json: &Value) -> Option<Self> {
        let object = json.as_object().filter(|object| has_fields(object, &NEW_FIELDS, &[]))?;
        let Value::Bool(backed_up) = *object.get("backed_up")? else {
            return None;
        };
        let name = object.get("language")?.as_str()?;
        let language = [MnemonicLanguage::English, MnemonicLanguage::ChineseSimplified]
            .into_iter()
            .find(|language| word_list(*language).name() == name)?;
        Some(Self { language, backed_up })
    }
}

/// The word list of the mnemonics in `language`.
pub(crate) fn word_list(language: MnemonicLanguage) -> Language {
    match language {
        MnemonicLanguage::English => Language::English,
        MnemonicLanguage::ChineseSimplified => Language::ChineseSimplified,
    }
}

/// This device's key identity with its seed. Read from the secure storage
/// only to sign or to open secret storage, and dropped right after, which
/// wipes the seed.
#[derive(Debug)]
pub(crate) struct OwnKey {
    pub(crate) own: Own,
    pub(crate) seed: IdentitySeed,
    /// `None` once the account has been on this phone, and for a key that
    /// came from a backup.
    pub(crate) new: Option<New>,
}

impl OwnKey {
    /// The key identity of `seed` on `server_name`, which never rotated its
    /// key.
    pub(crate) fn unrotated(seed: IdentitySeed, server_name: &str) -> std::result::Result<Self, AccountIdError> {
        let root_key = seed.identity_key().public_key();
        let user_id = account_id::user_id(&account_id::key_localpart(&root_key), server_name)?;
        let own = Own {
            user_id: UserId::new(user_id),
            chain: OwnChain::unrotated(root_key),
        };
        Ok(Self { own, seed, new: None })
    }

    /// What opens the account's secret storage: the passphrase that the
    /// current seed derives.
    pub(crate) fn recovery(&self) -> Result<RecoverySecret> {
        let mut passphrase = self.seed.recovery_passphrase();
        RecoveryPassphrase::new(std::mem::take(&mut *passphrase)).map(RecoverySecret::Passphrase)
    }

    /// The secret to store.
    pub(crate) fn to_secret(&self) -> SecretBytes {
        let mut public = Object::from([
            ("user_id".to_owned(), Value::from(self.own.user_id.as_str())),
            ("chain".to_owned(), Value::Array(self.own.chain.statements().to_vec())),
        ]);
        public.extend(self.new.map(|new| (NEW.to_owned(), new.to_json())));
        let public = Value::Object(public)
            .to_canonical()
            .expect("a chain that passed its checks is canonical JSON");
        // At its full size at once, so that growing leaves no copy behind.
        let mut bytes = Vec::with_capacity(1 + SEED_BYTES + public.len());
        bytes.push(VERSION);
        bytes.extend_from_slice(self.seed.expose());
        bytes.extend_from_slice(public.as_bytes());
        SecretBytes::new(bytes)
    }

    /// Reads the secret back, checking that its parts belong together.
    pub(crate) fn from_secret(secret: &SecretBytes) -> Result<Self> {
        let bytes = secret.expose();
        if bytes.first().is_some_and(|version| *version > VERSION) {
            return Err(UsirError::new(
                ErrorKind::Unsupported,
                codes::KEY_IDENTITY_NEWER,
                "a later version of the app stored the key identity",
            ));
        }
        Self::parse(bytes).ok_or_else(|| {
            UsirError::new(
                ErrorKind::Internal,
                codes::KEY_IDENTITY_UNREADABLE,
                "the stored key identity cannot be read",
            )
        })
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        let rest = bytes.strip_prefix(&[VERSION])?;
        let (seed, public) = rest.split_first_chunk::<SEED_BYTES>()?;
        let seed = IdentitySeed::from_bytes(*seed);
        let current_key = seed.identity_key().public_key();
        let public = canonical_json::parse(std::str::from_utf8(public).ok()?).ok()?;
        let object = public
            .as_object()
            .filter(|object| has_fields(object, &FIELDS, &[NEW]))?;
        let new = match object.get(NEW) {
            Some(new) => Some(New::from_json(new)?),
            None => None,
        };
        let user_id = UserId::new(object.get("user_id")?.as_str()?);
        let chain = object.get("chain")?;
        let chain = if chain.as_array()?.is_empty() {
            let of_this_key = contacts::root_id(&user_id)? == account_id::root_id(&current_key);
            of_this_key.then(|| OwnChain::unrotated(current_key))?
        } else {
            own_chain::verify_own_chain(chain, user_id.as_str(), &current_key).ok()?
        };
        Some(Self {
            own: Own { user_id, chain },
            seed,
            new,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::declaration;
    use usir_types::Timestamp;

    fn seed(byte: u8) -> IdentitySeed {
        IdentitySeed::from_bytes([byte; SEED_BYTES])
    }

    /// The key identity of the key 1 on `hs1.usir.test`, which has 2 now.
    pub(crate) fn rotated() -> OwnKey {
        let mut key = OwnKey::unrotated(seed(1), "hs1.usir.test").unwrap();
        let statement = declaration::rotation_statement(
            &seed(1).identity_key(),
            &seed(2).identity_key().public_key(),
            Timestamp::from_millis(1_797_465_600_000),
        )
        .unwrap();
        key.own.chain = own_chain::verify_own_chain(
            &Value::Array(vec![statement]),
            key.own.user_id.as_str(),
            &seed(2).identity_key().public_key(),
        )
        .unwrap();
        key.seed = seed(2);
        key
    }

    #[test]
    fn a_stored_key_identity_reads_back() {
        for key in [OwnKey::unrotated(seed(1), "hs1.usir.test:8448").unwrap(), rotated()] {
            let read = OwnKey::from_secret(&key.to_secret()).unwrap();
            assert_eq!(read.own, key.own);
            assert_eq!(read.seed.expose(), key.seed.expose());
        }
        assert_eq!(rotated().own.identity().rotations, 1);
    }

    #[test]
    fn a_stored_key_identity_whose_parts_do_not_belong_together_is_refused() {
        let good = rotated().to_secret();
        let with = |change: &dyn Fn(&mut Vec<u8>)| {
            let mut bytes = good.expose().to_vec();
            change(&mut bytes);
            OwnKey::from_secret(&SecretBytes::new(bytes)).map(|_| ())
        };
        assert!(with(&|_| {}).is_ok());
        // Another seed or account, a chain cut off, no JSON, and what no
        // version wrote.
        let other = OwnKey::unrotated(seed(3), "hs1.usir.test").unwrap().to_secret();
        type Change<'a> = &'a dyn Fn(&mut Vec<u8>);
        let changes: [Change<'_>; 6] = [
            &|bytes| bytes[1] ^= 1,
            &|bytes| bytes.splice(17.., other.expose()[17..].iter().copied()).for_each(drop),
            &|bytes| bytes.truncate(1 + SEED_BYTES),
            &|bytes| bytes.truncate(9),
            &|bytes| bytes.clear(),
            &|bytes| bytes[0] = 0,
        ];
        for change in changes {
            let error = with(change).unwrap_err();
            assert_eq!(
                (error.kind, error.code.as_str()),
                (ErrorKind::Internal, codes::KEY_IDENTITY_UNREADABLE)
            );
            // It says nothing about the content.
            assert_eq!(error.message, "the stored key identity cannot be read");
        }
        // A later version of the app wrote it.
        for version in [2, 255] {
            let error = with(&|bytes| bytes[0] = version).unwrap_err();
            assert_eq!(
                (error.kind, error.code.as_str()),
                (ErrorKind::Unsupported, codes::KEY_IDENTITY_NEWER)
            );
        }
    }

    #[test]
    fn debug_shows_no_seed() {
        let shown = format!("{:?}", rotated());
        assert!(!shown.contains(&b64::encode(seed(2).expose())), "{shown}");
        assert!(!shown.contains("[2, 2"), "{shown}");
    }
}
