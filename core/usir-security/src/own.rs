// SPDX-License-Identifier: AGPL-3.0-only

//! This device's key identity in the platform's secure storage. It is in two
//! secrets, which are needed at different times:
//!
//! - [`SEED_NAME`]: the seed of the current key. Whoever has it has the
//!   account, and only what the user does in the app needs it. So it can be
//!   read only while the phone is unlocked
//!   ([`SecretAccess::WhileUnlocked`]). A version byte and the 16 bytes;
//!   reading it out of JSON would leave copies in memory that nothing wipes.
//! - [`SECRET_NAME`]: what the servers know as well ([`Public`]). Messages
//!   come in while the phone is locked too, and what they mean depends on
//!   whose phone this is. A version byte, and then canonical JSON: the
//!   account ID, the current key and the rotation chain, and for a key that
//!   was made here and has not logged in yet the field `new` ([`New`]).
//!
//! The public part says that there is a key identity here, and whose. It is
//! stored after the seed and deleted after it. So a seed alone is nobody's:
//! the app was stopped before anybody could use it.

use usir_types::crypto::{RecoveryPassphrase, RecoverySecret};
use usir_types::identity::{IdentityPublicKey, MnemonicLanguage, OwnKeyIdentity, codes};
use usir_types::secret_store::codes as store_codes;
use usir_types::{ErrorKind, Result, SecretAccess, SecretBytes, SecretStore, UserId, UsirError};

use crate::account_id::{self, AccountIdError};
use crate::canonical_json::{self, Object, Value};
use crate::mnemonic::Language;
use crate::own_chain::{self, OwnChain};
use crate::seed::{IdentitySeed, SEED_BYTES};
use crate::signed::has_fields;
use crate::{b64, contacts};

/// The name of the public part in the platform's secure storage.
pub(crate) const SECRET_NAME: &str = "identity.key";
/// The name of the seed there.
pub(crate) const SEED_NAME: &str = "identity.seed";

/// In version 1 the seed was in front of the JSON. No phone of a user has it:
/// that was before the first release.
const VERSION: u8 = 2;
const SEED_VERSION: u8 = 1;
const FIELDS: [&str; 3] = ["chain", "key", "user_id"];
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

    /// The key identity on this device; `None` when there is none.
    ///
    /// Fails with `KEY_IDENTITY_UNREADABLE` when nobody can read it any more,
    /// with `KEY_IDENTITY_NEWER` when a later version of the app stored it,
    /// and with [`LOCKED`](store_codes::LOCKED) while the phone is locked.
    /// Whatever else the secure storage fails with may pass as well.
    pub(crate) async fn read(secrets: &dyn SecretStore) -> Result<Option<Self>> {
        let Some(Public { own, new }) = Public::read(secrets).await? else {
            return Ok(None);
        };
        let seed = read_seed(secrets).await?;
        let seed = seed.filter(|seed| seed.identity_key().public_key() == own.chain.current_key());
        let seed = seed.ok_or_else(unreadable)?;
        Ok(Some(Self { own, seed, new }))
    }

    /// Stores it in place of what there is.
    pub(crate) async fn store(&self, secrets: &dyn SecretStore) -> Result<()> {
        match Public::read(secrets).await? {
            Some(_) => store_seed(secrets, &self.seed).await?,
            // Whatever seed there may be is nobody's.
            None => put_seed(secrets, &self.seed).await?,
        }
        let public = Public {
            own: self.own.clone(),
            new: self.new,
        };
        secrets.put(SECRET_NAME, public.to_secret()).await
    }
}

/// What there is to know about this device's key identity without its seed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Public {
    pub(crate) own: Own,
    pub(crate) new: Option<New>,
}

impl Public {
    /// Reads it, also while the phone is locked; `None` when there is no key
    /// identity here. Says nothing about whether the seed can be read, and
    /// fails as [`OwnKey::read`] does.
    pub(crate) async fn read(secrets: &dyn SecretStore) -> Result<Option<Self>> {
        let secret = get(secrets, SECRET_NAME).await?;
        secret.map(|secret| Self::from_secret(&secret)).transpose()
    }

    fn to_secret(&self) -> SecretBytes {
        let mut object = Object::from([
            ("user_id".to_owned(), Value::from(self.own.user_id.as_str())),
            ("key".to_owned(), Value::from(self.own.current_key().as_str())),
            ("chain".to_owned(), Value::Array(self.own.chain.statements().to_vec())),
        ]);
        object.extend(self.new.map(|new| (NEW.to_owned(), new.to_json())));
        let text = Value::Object(object)
            .to_canonical()
            .expect("a chain that passed its checks is canonical JSON");
        SecretBytes::new([&[VERSION], text.as_bytes()].concat())
    }

    /// Reads the secret back, checking that its parts belong together.
    fn from_secret(secret: &SecretBytes) -> Result<Self> {
        let text = of_version(secret, VERSION)?;
        Self::parse(text).ok_or_else(unreadable)
    }

    fn parse(text: &[u8]) -> Option<Self> {
        let public = canonical_json::parse(std::str::from_utf8(text).ok()?).ok()?;
        let object = public
            .as_object()
            .filter(|object| has_fields(object, &FIELDS, &[NEW]))?;
        let new = match object.get(NEW) {
            Some(new) => Some(New::from_json(new)?),
            None => None,
        };
        let user_id = UserId::new(object.get("user_id")?.as_str()?);
        let current_key = b64::decode_array(object.get("key")?.as_str()?)?;
        let chain = object.get("chain")?;
        let chain = if chain.as_array()?.is_empty() {
            let of_this_key = contacts::root_id(&user_id)? == account_id::root_id(&current_key);
            of_this_key.then(|| OwnChain::unrotated(current_key))?
        } else {
            own_chain::verify_own_chain(chain, user_id.as_str(), &current_key).ok()?
        };
        let own = Own { user_id, chain };
        Some(Self { own, new })
    }
}

/// The seed on this device; `None` when there is none. Fails as
/// [`OwnKey::read`] does.
async fn read_seed(secrets: &dyn SecretStore) -> Result<Option<IdentitySeed>> {
    let secret = get(secrets, SEED_NAME).await?;
    secret.map(|secret| seed_from_secret(&secret)).transpose()
}

/// Makes `seed` the one of the key identity on this device. When it is that
/// already, it is not written again: it can be the only copy that there is.
pub(crate) async fn store_seed(secrets: &dyn SecretStore, seed: &IdentitySeed) -> Result<()> {
    match read_seed(secrets).await {
        Ok(Some(stored)) if stored == *seed => Ok(()),
        Err(error) if error.code != codes::KEY_IDENTITY_UNREADABLE => Err(error),
        _ => put_seed(secrets, seed).await,
    }
}

async fn put_seed(secrets: &dyn SecretStore, seed: &IdentitySeed) -> Result<()> {
    // At its full size at once, so that growing leaves no copy behind.
    let mut bytes = Vec::with_capacity(1 + SEED_BYTES);
    bytes.push(SEED_VERSION);
    bytes.extend_from_slice(seed.expose());
    let secret = SecretBytes::new(bytes);
    secrets
        .put_with_access(SEED_NAME, secret, SecretAccess::WhileUnlocked)
        .await
}

/// Deletes the key identity, whatever can be read of it.
pub(crate) async fn delete(secrets: &dyn SecretStore) -> Result<()> {
    secrets.delete(SEED_NAME).await?;
    secrets.delete(SECRET_NAME).await
}

pub(crate) fn seed_from_secret(secret: &SecretBytes) -> Result<IdentitySeed> {
    let seed = of_version(secret, SEED_VERSION)?;
    let seed = seed.try_into().map_err(|_| unreadable())?;
    Ok(IdentitySeed::from_bytes(seed))
}

/// The secret called `name`. When nobody will ever read it again, that is
/// said as of one that is damaged.
async fn get(secrets: &dyn SecretStore, name: &str) -> Result<Option<SecretBytes>> {
    secrets.get(name).await.map_err(|error| match &*error.code {
        store_codes::LOST => unreadable(),
        _ => error,
    })
}

/// What `secret` has after the byte that says `version`.
fn of_version(secret: &SecretBytes, version: u8) -> Result<&[u8]> {
    match secret.expose().split_first() {
        Some((written, rest)) if *written == version => Ok(rest),
        Some((written, _)) if *written > version => Err(UsirError::new(
            ErrorKind::Unsupported,
            codes::KEY_IDENTITY_NEWER,
            "a later version of the app stored the key identity",
        )),
        _ => Err(unreadable()),
    }
}

/// Whether `error` says that this version of the app will never read what is
/// stored as the key identity. Everything else that reading it fails with may
/// pass.
pub(crate) fn is_unusable(error: &UsirError) -> bool {
    [codes::KEY_IDENTITY_UNREADABLE, codes::KEY_IDENTITY_NEWER].contains(&&*error.code)
}

fn unreadable() -> UsirError {
    UsirError::new(
        ErrorKind::Internal,
        codes::KEY_IDENTITY_UNREADABLE,
        "the stored key identity cannot be read",
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use usir_testkit::block_on;
    use usir_testkit::platform::MemorySecretStore;
    use usir_types::Timestamp;

    use super::*;
    use crate::declaration;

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

    /// A phone on which `key` was stored.
    pub(crate) async fn phone_with(key: &OwnKey) -> MemorySecretStore {
        let secrets = MemorySecretStore::new();
        key.store(&secrets).await.unwrap();
        secrets
    }

    fn unrotated(byte: u8) -> OwnKey {
        OwnKey::unrotated(seed(byte), "hs1.usir.test:8448").unwrap()
    }

    /// What reading the key identity, and its public part alone, fail with.
    async fn errors(secrets: &MemorySecretStore) -> [Option<UsirError>; 2] {
        [OwnKey::read(secrets).await.err(), Public::read(secrets).await.err()]
    }

    async fn change(secrets: &MemorySecretStore, name: &str, change: impl FnOnce(&mut Vec<u8>)) {
        let mut bytes = secrets.get(name).await.unwrap().unwrap().expose().to_vec();
        change(&mut bytes);
        let access = secrets.access(name).unwrap();
        let changed = secrets.put_with_access(name, SecretBytes::new(bytes), access);
        changed.await.unwrap();
    }

    #[test]
    fn a_stored_key_identity_reads_back() {
        block_on(async {
            for key in [unrotated(1), rotated()] {
                let secrets = phone_with(&key).await;
                let read = OwnKey::read(&secrets).await.unwrap().unwrap();
                assert_eq!(read.own, key.own);
                assert_eq!(read.seed.expose(), key.seed.expose());
                let public = Public::read(&secrets).await.unwrap().unwrap();
                assert_eq!((public.own, public.new), (key.own, key.new));
            }
            assert_eq!(rotated().own.identity().rotations, 1);
        });
    }

    /// Whose key it is can be told on a locked phone as well, and nothing of
    /// the seed is where that can be read.
    #[test]
    fn a_locked_phone_keeps_only_the_seed_to_itself() {
        block_on(async {
            let key = rotated();
            let secrets = phone_with(&key).await;
            assert_eq!(secrets.names(), [SECRET_NAME, SEED_NAME]);
            assert_eq!(secrets.access(SECRET_NAME), Some(SecretAccess::AfterFirstUnlock));
            assert_eq!(secrets.access(SEED_NAME), Some(SecretAccess::WhileUnlocked));
            let public = secrets.get(SECRET_NAME).await.unwrap().unwrap();
            let text = String::from_utf8_lossy(public.expose()).into_owned();
            assert!(!text.contains(&b64::encode(key.seed.expose())), "{text}");
            assert!(
                !public
                    .expose()
                    .windows(SEED_BYTES)
                    .any(|part| part == key.seed.expose())
            );

            secrets.set_locked(true);
            let [whole, public] = errors(&secrets).await;
            assert_eq!(whole.unwrap().code, store_codes::LOCKED);
            assert!(public.is_none());
            // Storing it changes nothing then.
            let error = unrotated(1).store(&secrets).await.unwrap_err();
            assert_eq!(error.code, store_codes::LOCKED);
            secrets.set_locked(false);
            assert_eq!(OwnKey::read(&secrets).await.unwrap().unwrap().own, key.own);
        });
    }

    #[test]
    fn a_stored_key_identity_whose_parts_do_not_belong_together_is_refused() {
        let unreadable = (ErrorKind::Internal, codes::KEY_IDENTITY_UNREADABLE);
        let newer = (ErrorKind::Unsupported, codes::KEY_IDENTITY_NEWER);
        block_on(async {
            let other = phone_with(&unrotated(3)).await;
            let other = other.get(SECRET_NAME).await.unwrap().unwrap();
            type Change<'a> = &'a dyn Fn(&mut Vec<u8>);
            // Another account, a chain cut off, no JSON, what no version
            // wrote, one from before there were two secrets, and a later
            // version of the app.
            let changes: [(Change<'_>, _); 7] = [
                (&|bytes| *bytes = other.expose().to_vec(), unreadable),
                (&|bytes| bytes.truncate(40), unreadable),
                (&|bytes| bytes.truncate(1), unreadable),
                (&|bytes| bytes.clear(), unreadable),
                (&|bytes| bytes[0] = 0, unreadable),
                (&|bytes| bytes[0] = 1, unreadable),
                (&|bytes| bytes[0] = 3, newer),
            ];
            for (n, (changed, expected)) in changes.into_iter().enumerate() {
                let secrets = phone_with(&rotated()).await;
                change(&secrets, SECRET_NAME, changed).await;
                let [whole, public] = errors(&secrets).await;
                let whole = whole.unwrap();
                assert_eq!((whole.kind, whole.code.as_str()), expected, "change {n}");
                // The public part of another key identity is fine by itself.
                assert_eq!(
                    public.map(|error| error.code),
                    (n > 0).then_some(whole.code),
                    "change {n}"
                );
            }

            // The account of another key, although nothing was replaced.
            let secrets = phone_with(&unrotated(3)).await;
            let [own, other] = [3, 4].map(|byte| unrotated(byte).own.user_id);
            change(&secrets, SECRET_NAME, |bytes| {
                let text = String::from_utf8(std::mem::take(bytes)).unwrap();
                *bytes = text.replace(own.as_str(), other.as_str()).into_bytes();
            })
            .await;
            let codes = errors(&secrets).await.map(|error| error.unwrap().code);
            assert_eq!(codes, [codes::KEY_IDENTITY_UNREADABLE; 2]);

            // Another seed, or none that this version reads.
            let changes: [(Change<'_>, _); 6] = [
                (&|bytes| bytes[1] ^= 1, unreadable),
                (&|bytes| bytes.truncate(16), unreadable),
                (&|bytes| bytes.push(2), unreadable),
                (&|bytes| bytes.clear(), unreadable),
                (&|bytes| bytes[0] = 0, unreadable),
                (&|bytes| bytes[0] = 2, newer),
            ];
            for (n, (changed, expected)) in changes.into_iter().enumerate() {
                let secrets = phone_with(&rotated()).await;
                change(&secrets, SEED_NAME, changed).await;
                let [whole, public] = errors(&secrets).await;
                let whole = whole.unwrap();
                assert_eq!((whole.kind, whole.code.as_str()), expected, "seed {n}");
                assert!(public.is_none(), "seed {n}");
                // It says nothing about the content.
                if expected == unreadable {
                    assert_eq!(whole.message, "the stored key identity cannot be read");
                }
            }
        });
    }

    /// Nobody can read one of the two any more, because the phone's hardware
    /// has lost its key, or it is gone.
    #[test]
    fn what_is_lost_for_good_is_unreadable() {
        block_on(async {
            for (name, whose) in [(SECRET_NAME, false), (SEED_NAME, true)] {
                let secrets = phone_with(&rotated()).await;
                secrets.lose(name);
                let [whole, public] = errors(&secrets).await;
                assert_eq!(whole.unwrap().code, codes::KEY_IDENTITY_UNREADABLE, "{name}");
                assert_eq!(public.is_none(), whose, "{name}");
            }
            let secrets = phone_with(&rotated()).await;
            secrets.delete(SEED_NAME).await.unwrap();
            let [whole, public] = errors(&secrets).await;
            assert_eq!(whole.unwrap().code, codes::KEY_IDENTITY_UNREADABLE);
            assert!(public.is_none());
        });
    }

    /// The app can be stopped between the two. What is there then is the key
    /// identity from before, or none.
    #[test]
    fn a_seed_alone_is_nobodys() {
        block_on(async {
            for left in [&[SEED_VERSION; 17][..], &[9; 40], &[]] {
                let secrets = MemorySecretStore::new();
                let access = SecretAccess::WhileUnlocked;
                let left = SecretBytes::new(left.to_vec());
                secrets.put_with_access(SEED_NAME, left, access).await.unwrap();
                assert!(OwnKey::read(&secrets).await.unwrap().is_none());
                unrotated(1).store(&secrets).await.unwrap();
                let read = OwnKey::read(&secrets).await.unwrap().unwrap();
                assert_eq!(read.own, unrotated(1).own);
            }
        });
    }

    /// A seed that is there is not written again, and one of a later version
    /// is not written over. One that nobody can read any more is replaced.
    #[test]
    fn the_seed_is_written_only_when_it_has_to_be() {
        struct Writes(MemorySecretStore, AtomicUsize);

        #[async_trait]
        impl SecretStore for Writes {
            async fn get(&self, name: &str) -> Result<Option<SecretBytes>> {
                self.0.get(name).await
            }

            async fn put_with_access(&self, name: &str, secret: SecretBytes, access: SecretAccess) -> Result<()> {
                self.1.fetch_add(usize::from(name == SEED_NAME), Ordering::Relaxed);
                self.0.put_with_access(name, secret, access).await
            }

            async fn delete(&self, name: &str) -> Result<()> {
                self.0.delete(name).await
            }
        }

        block_on(async {
            let key = rotated();
            let secrets = Writes(MemorySecretStore::new(), AtomicUsize::new(0));
            let written = || secrets.1.load(Ordering::Relaxed);
            key.store(&secrets).await.unwrap();
            assert_eq!(written(), 1);
            key.store(&secrets).await.unwrap();
            store_seed(&secrets, &key.seed).await.unwrap();
            assert_eq!(written(), 1);
            secrets.0.lose(SEED_NAME);
            store_seed(&secrets, &key.seed).await.unwrap();
            assert_eq!(written(), 2);
            assert!(OwnKey::read(&secrets).await.unwrap().is_some());
            change(&secrets.0, SEED_NAME, |bytes| bytes[0] = 2).await;
            let error = key.store(&secrets).await.unwrap_err();
            assert_eq!((error.code.as_str(), written()), (codes::KEY_IDENTITY_NEWER, 2));
        });
    }

    #[test]
    fn nothing_of_a_deleted_key_identity_stays() {
        block_on(async {
            for name in [None, Some(SECRET_NAME), Some(SEED_NAME)] {
                let secrets = phone_with(&rotated()).await;
                if let Some(name) = name {
                    secrets.lose(name);
                }
                delete(&secrets).await.unwrap();
                assert_eq!(secrets.names(), [""; 0]);
                delete(&secrets).await.unwrap();
            }
        });
    }

    #[test]
    fn debug_shows_no_seed() {
        let shown = format!("{:?}", rotated());
        assert!(!shown.contains(&b64::encode(seed(2).expose())), "{shown}");
        assert!(!shown.contains("[2, 2"), "{shown}");
    }
}
