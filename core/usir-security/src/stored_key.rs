// SPDX-License-Identifier: AGPL-3.0-only

//! The key of the key identity on this phone, for whoever has neither a login
//! nor an archive: `usir-core` to sign up and to log in with it, while the app
//! starts, when the archive cannot be opened, and to log out.
//!
//! A [`DeviceIdentity`](crate::provider::DeviceIdentity) remembers what it
//! has read of the key. So the one of the account is gone when [`delete`] is
//! called, and made after [`StoredKey::store`].

use serde_json::Value as Json;
use usir_types::error_codes::{USIR_AUTH_KEY_ROTATION_INVALID, USIR_AUTH_KEY_SIGNATURE_INVALID};
use usir_types::identity::{IdentityPublicKey, MnemonicLanguage, ReauthPurpose, codes as identity_codes};
#[cfg(any(doc, test))]
use usir_types::secret_store::codes as store_codes;
use usir_types::{ErrorKind, Result, Rng, SecretStore, ServerApi, Timestamp, UserId, UsirError};
use zeroize::Zeroizing;

use crate::backup::body::{BackupIdentity, BackupSecrets, Front};
use crate::backup::codes as backup_codes;
use crate::mnemonic::{self, Language, MnemonicError, Typed};
use crate::own::{self, New, Own, OwnKey, Public, word_list};
use crate::seed::IdentitySeed;
use crate::{contacts, key_login, key_reauth};

/// Error codes of a key that has not logged in yet, besides those in
/// [`usir_types::identity::codes`].
pub mod codes {
    /// The user has not shown yet that they have a backup of the new key
    /// (`Conflict`).
    pub const BACKUP_UNCHECKED: &str = "USIR_SECURITY_BACKUP_UNCHECKED";
    /// The clock of this phone is more than ten minutes away from the
    /// server's, which does not take what the key signs then (`Conflict`).
    pub const CLOCK_WRONG: &str = "USIR_SECURITY_CLOCK_WRONG";
    /// The words are right, but their key has replaced another one, and the
    /// server shows nothing that this phone could tell the account by
    /// (`NotFound`). A key file or a backup from after the replacement says
    /// it.
    pub const KEY_HISTORY_MISSING: &str = "USIR_SECURITY_KEY_HISTORY_MISSING";

    /// Every code of this module.
    pub const ALL: &[&str] = &[BACKUP_UNCHECKED, CLOCK_WRONG, KEY_HISTORY_MISSING];
}

/// A key identity with its key, as the secure storage of this phone has it or
/// is to get it.
///
/// Whoever has one has the account. So nobody keeps it: it is read, used and
/// dropped, which wipes the key.
#[derive(Debug)]
pub struct StoredKey(pub(crate) OwnKey);

impl StoredKey {
    /// A new key identity for an account on the server called `server_name`.
    /// The user is shown its words in `language` until they have a backup.
    /// `rng` must be a secure random source.
    ///
    /// Fails with `InvalidInput` when `server_name` is no server name, or not
    /// in lower case.
    pub fn generate(server_name: &str, language: MnemonicLanguage, rng: &dyn Rng) -> Result<Self> {
        let mut key = unrotated(IdentitySeed::generate(rng), server_name)?;
        key.new = Some(New {
            language,
            backed_up: false,
        });
        Ok(Self(key))
    }

    /// The key identity on the server called `server_name` whose mnemonic
    /// this is, as the user typed it. Whether the server has it, only a login
    /// shows. One that has replaced its key is another account than this
    /// says: the words do not tell which, but [`Self::of_account`] does.
    ///
    /// Fails with `InvalidInput`: one of the `USIR_SECURITY_MNEMONIC_*`
    /// codes when it is no mnemonic, and as [`Self::generate`] does.
    pub fn from_mnemonic(mnemonic: &str, server_name: &str) -> Result<Self> {
        let (_, seed) = mnemonic::parse(mnemonic).map_err(|error| {
            let code = match error {
                MnemonicError::WrongWordCount => identity_codes::MNEMONIC_WORD_COUNT,
                MnemonicError::UnknownWord => identity_codes::MNEMONIC_UNKNOWN_WORD,
                MnemonicError::BadChecksum => identity_codes::MNEMONIC_CHECKSUM,
            };
            UsirError::new(ErrorKind::InvalidInput, code, "the mnemonic cannot be read")
        })?;
        unrotated(seed, server_name).map(Self)
    }

    /// The key identity in the backup or key file that begins with `front`.
    /// Fails with `NotFound` [`NO_KEY`](backup_codes::NO_KEY) when it has
    /// none.
    pub fn from_backup(front: &Front) -> Result<Self> {
        let Some(identity) = &front.identity else {
            return Err(UsirError::new(
                ErrorKind::NotFound,
                backup_codes::NO_KEY,
                "there is no key of a key identity in the backup",
            ));
        };
        Ok(Self(OwnKey {
            own: Own {
                user_id: front.user_id.clone(),
                chain: identity.chain.clone(),
            },
            seed: IdentitySeed::from_bytes(*identity.seed.expose()),
            new: None,
        }))
    }

    /// The same key as the one of the account that this phone knows by it,
    /// which the 12 words do not tell of a key that replaced another: the
    /// present key of the account here, or the one that is about to replace
    /// that, once the server may have it. Stays as it is when this phone does
    /// not know it. Fails as [`account`] does.
    pub async fn as_known_here(self, secrets: &dyn SecretStore) -> Result<Self> {
        let Some(here) = Public::read(secrets).await? else {
            return Ok(self);
        };
        let key = self.0.own.chain.current_key();
        let next = here.next.filter(|next| next.submitted).map(|next| next.chain);
        let chain = [Some(here.own.chain), next].into_iter().flatten();
        let known = chain.rev().find(|chain| chain.current_key() == key);
        Ok(match known {
            Some(chain) if here.own.user_id.server_name() == Some(self.server_name()) => {
                let user_id = here.own.user_id;
                let own = Own { user_id, chain };
                Self(OwnKey { own, ..self.0 })
            }
            _ => self,
        })
    }

    /// The key that is about to replace the one on this phone, once the server
    /// may have it; `None` when none is. If the server lets the user in with
    /// it, it is the present one, and [`Self::store`] puts it in its place.
    /// Fails as [`Self::read`] does.
    pub async fn read_submitted(secrets: &dyn SecretStore) -> Result<Option<Self>> {
        let next = Public::read(secrets).await?.and_then(|here| here.next);
        match next.is_some_and(|next| next.submitted) {
            true => Ok(OwnKey::read_next(secrets).await?.map(Self)),
            false => Ok(None),
        }
    }

    /// The one on this phone; `None` when there is none. Fails as [`account`]
    /// does, also when that knows whose key it is but nobody can read the key
    /// itself any more; and with [`LOCKED`](store_codes::LOCKED) while the
    /// phone is locked.
    pub async fn read(secrets: &dyn SecretStore) -> Result<Option<Self>> {
        Ok(OwnKey::read(secrets).await?.map(Self))
    }

    /// Whether this phone has a key of the account already which this one may
    /// take the place of: it is the present key, be it that nobody can read it
    /// any more, or the one of [`Self::read_submitted`], or it has replaced
    /// the present one elsewhere. Fails with `KEY_IDENTITY_EXISTS` when the
    /// phone has another one, and as [`account`] does.
    pub async fn is_here(&self, secrets: &dyn SecretStore) -> Result<bool> {
        match Public::read(secrets).await? {
            Some(here) if !here.gives_way_to(&self.0.own) => Err(key_identity_exists()),
            here => Ok(here.is_some()),
        }
    }

    /// Puts it into the secure storage, where it can be read only while the
    /// phone is unlocked, as the present key of its account. Of the same key,
    /// this takes the place of what was known, and that of
    /// [`Self::read_submitted`] that of the key which it replaces. So does one
    /// that has replaced the key here on another phone: the server must have
    /// let the user in with it. Another key that waits to replace this one
    /// still does, but the user has to show again that they have a backup of
    /// it: they may have thrown that away since.
    ///
    /// Never writes over another key, which could be the only one there is of
    /// somebody's account: fails as [`Self::is_here`] does. Fails with
    /// [`LOCKED`](store_codes::LOCKED) while the phone is locked, and changes
    /// nothing then.
    pub async fn store(&self, secrets: &dyn SecretStore) -> Result<()> {
        self.is_here(secrets).await?;
        self.0.store(secrets).await
    }

    /// Whether `other` is the same key of the same account.
    pub fn is_same_as(&self, other: &Self) -> bool {
        self.0.own == other.0.own
    }

    /// The account.
    pub fn user_id(&self) -> &UserId {
        &self.0.own.user_id
    }

    /// The name of its server, which goes into what the key signs.
    pub fn server_name(&self) -> &str {
        self.0.own.server_name()
    }

    /// The key that the server knows the account by.
    pub fn public_key(&self) -> IdentityPublicKey {
        self.0.own.current_key()
    }

    /// Whether the account has replaced its key before. What a server would
    /// register for the present one is another account.
    pub fn is_rotated(&self) -> bool {
        self.0.own.is_rotated()
    }

    /// Whether this phone made it, and as far as it knows no server has the
    /// account yet.
    pub fn is_new(&self) -> bool {
        self.0.new.is_some()
    }

    /// Whether the user has a backup of it. One that is not new has: it came
    /// from there, or the account would not have been registered.
    pub fn is_backed_up(&self) -> bool {
        self.0.new.is_none_or(|new| new.backed_up)
    }

    /// The user has shown that they have a backup.
    pub fn set_backed_up(&mut self) {
        if let Some(new) = &mut self.0.new {
            new.backed_up = true;
        }
    }

    /// The server has let the user in, so it has the account.
    pub fn set_registered(&mut self) {
        self.0.new = None;
    }

    /// The 12 words, for the user to write down; `None` once they have a
    /// backup.
    pub fn words(&self) -> Option<Zeroizing<Vec<String>>> {
        let new = self.0.new.filter(|new| !new.backed_up)?;
        Some(mnemonic::words(&self.0.seed, word_list(new.language)))
    }

    /// Whether `typed` are the words at `positions`, which count from 1, in
    /// that order. Each may be written as in [`Self::from_mnemonic`], and come
    /// from either word list.
    pub fn has_words(&self, positions: &[usize], typed: &[String]) -> bool {
        let lists = [Language::English, Language::ChineseSimplified].map(|list| mnemonic::words(&self.0.seed, list));
        let is_right = |(position, typed): (&usize, &String)| {
            let typed = Typed::new(typed);
            let place = position.checked_sub(1);
            let right =
                |words: &Zeroizing<Vec<String>>| place.and_then(|place| words.get(place)) == typed.words.first();
            typed.words.len() == 1 && lists.iter().any(right)
        };
        positions.len() == typed.len() && positions.iter().zip(typed).all(is_right)
    }

    /// What the key signs to log in with `challenge` of its server
    /// (contracts/formats/identity.md, "密钥登录的签名").
    pub fn sign_login(&self, challenge: &[u8; 32], now: Timestamp) -> Result<Json> {
        key_login::key_login(&self.0.seed.identity_key(), self.server_name(), challenge, now)
            .map(|signature| signature.to_json())
            .map_err(|error| UsirError::internal(format!("no key-login signature: {error}")))
    }

    /// What the key signs for a second verification that is for `purpose`,
    /// over the `reauth_id` of its server (contracts/formats/identity.md,
    /// "二次验证的签名").
    pub fn sign_reauth(&self, reauth_id: &[u8; 32], purpose: ReauthPurpose, now: Timestamp) -> Result<Json> {
        key_reauth::key_reauth(&self.0.seed.identity_key(), self.server_name(), reauth_id, purpose, now)
            .map(|signature| signature.to_json())
            .map_err(|error| UsirError::internal(format!("no second-verification signature: {error}")))
    }

    /// What a key file of it is made of (contracts/formats/backup.md,
    /// "密钥文件").
    pub fn key_file(&self, now: Timestamp) -> Front {
        Front {
            user_id: self.user_id().clone(),
            created: now,
            identity: Some(BackupIdentity {
                seed: IdentitySeed::from_bytes(*self.0.seed.expose()),
                chain: self.0.own.chain.clone(),
                declaration: None,
            }),
            secrets: BackupSecrets::default(),
        }
    }

    /// Whether the backup or key file that begins with `front` has this key.
    pub fn is_in(&self, front: &Front) -> bool {
        let identity = front.identity.as_ref();
        front.user_id == *self.user_id() && identity.is_some_and(|identity| identity.seed == self.0.seed)
    }
}

/// Why `server` did not take a signature that a key made when the clock of
/// this phone was at `now`: `error`, or [`CLOCK_WRONG`](codes::CLOCK_WRONG)
/// when that is the reason.
pub fn why_refused(error: UsirError, server: &dyn ServerApi, now: Timestamp) -> UsirError {
    let is_off = |there| !key_login::is_in_time(now, there);
    match error.code.as_str() {
        USIR_AUTH_KEY_SIGNATURE_INVALID | USIR_AUTH_KEY_ROTATION_INVALID
            if server.server_time().is_some_and(is_off) =>
        {
            UsirError::new(
                ErrorKind::Conflict,
                codes::CLOCK_WRONG,
                "the clock of this phone is too far from the server's",
            )
        }
        _ => error,
    }
}

/// The key identity of `seed` on `server_name`, which never replaced its key.
fn unrotated(seed: IdentitySeed, server_name: &str) -> Result<OwnKey> {
    OwnKey::unrotated(seed, server_name)
        .map_err(|error| UsirError::invalid_input(format!("no account ID on this server name: {error}")))
}

/// `KEY_IDENTITY_EXISTS`: this phone has a key that is not to be lost.
pub fn key_identity_exists() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        identity_codes::KEY_IDENTITY_EXISTS,
        "this device already holds a key identity",
    )
}

/// The account whose key is on this phone; `None` when there is no key. Can
/// be told while the phone is locked too, and does not say whether the key
/// itself can be read.
///
/// Fails with `USIR_SECURITY_KEY_IDENTITY_UNREADABLE` when nobody can read
/// what is stored any more, and with `USIR_SECURITY_KEY_IDENTITY_NEWER` when
/// a newer version of the app stored it.
pub async fn account(secrets: &dyn SecretStore) -> Result<Option<UserId>> {
    Ok(Public::read(secrets).await?.map(|public| public.own.user_id))
}

/// Deletes the key of `account` from this phone once the user has logged out
/// of it. `None` when nobody knows any more which account was here: whatever
/// key there is goes.
///
/// So does a key that cannot be read, or that a newer version of the app
/// stored: no key stays behind. Only the key of another account does, which
/// the user has made and not registered yet. Does nothing when there is no
/// key, so that it can be called again.
pub async fn delete(secrets: &dyn SecretStore, account: Option<&UserId>) -> Result<()> {
    if let Some(account) = account {
        let of_another = match self::account(secrets).await {
            Ok(owner) => owner.is_some_and(|owner| owner != *account),
            // Only that an account without a key never had it can be told.
            Err(error) if own::is_unusable(&error) => contacts::root_id(account).is_none(),
            Err(error) => return Err(error),
        };
        if of_another {
            return Ok(());
        }
    }
    own::delete(secrets).await
}

#[cfg(test)]
mod tests {
    use usir_testkit::block_on;
    use usir_testkit::platform::{MemorySecretStore, SeededRng};
    use usir_types::SecretBytes;

    use super::*;
    use crate::b64;
    use crate::canonical_json::Value;
    use crate::own::tests::{phone_with, rotated, successor};
    use crate::own::{SECOND_SEED_NAME, SECRET_NAME, SEED_NAME};

    const ALICE: &str = "@uaaaaaaaaaaaaaaaa:hs1.usir.test";

    const SERVER: &str = "hs1.usir.test";

    fn key(seed: u64) -> OwnKey {
        OwnKey::unrotated(IdentitySeed::generate(&SeededRng::new(seed)), SERVER).unwrap()
    }

    fn new_key(seed: u64, language: MnemonicLanguage) -> StoredKey {
        StoredKey::generate(SERVER, language, &SeededRng::new(seed)).unwrap()
    }

    async fn stored(secrets: &MemorySecretStore) -> StoredKey {
        StoredKey::read(secrets).await.unwrap().unwrap()
    }

    fn typed(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    /// What is stored about a key identity besides its seed.
    async fn public(secrets: &MemorySecretStore) -> Vec<u8> {
        let secret = secrets.get(SECRET_NAME).await.unwrap();
        secret.unwrap().expose().to_vec()
    }

    /// A phone with `key`, about which something else is stored.
    async fn phone(key: &OwnKey, public: &[u8]) -> MemorySecretStore {
        let secrets = phone_with(key).await;
        let public = SecretBytes::new(public.to_vec());
        secrets.put(SECRET_NAME, public).await.unwrap();
        secrets
    }

    #[test]
    fn the_key_tells_whose_it_is() {
        block_on(async {
            assert_eq!(account(&MemorySecretStore::new()).await.unwrap(), None);
            let key = key(1);
            let secrets = phone_with(&key).await;
            let user = Some(key.own.user_id.clone());
            assert_eq!(account(&secrets).await.unwrap(), user);
            // Also when the key itself cannot be read.
            secrets.set_locked(true);
            assert_eq!(account(&secrets).await.unwrap(), user);
            secrets.set_locked(false);
            secrets.lose(SEED_NAME);
            assert_eq!(account(&secrets).await.unwrap(), user);

            let written = public(&secrets).await;
            let cut = &written[..written.len() - 1];
            let error = account(&phone(&key, cut).await).await.unwrap_err();
            assert_eq!(error.code, identity_codes::KEY_IDENTITY_UNREADABLE);
            let error = account(&phone(&key, &[3; 40]).await).await.unwrap_err();
            assert_eq!(
                (error.kind, error.code.as_str()),
                (ErrorKind::Unsupported, identity_codes::KEY_IDENTITY_NEWER)
            );
        });
    }

    #[test]
    fn a_new_key_shows_its_words_until_there_is_a_backup() {
        block_on(async {
            for language in [MnemonicLanguage::English, MnemonicLanguage::ChineseSimplified] {
                let secrets = MemorySecretStore::new();
                let key = new_key(1, language);
                assert!(!key.is_here(&secrets).await.unwrap());
                key.store(&secrets).await.unwrap();
                assert!(key.is_here(&secrets).await.unwrap());
                let mut key = stored(&secrets).await;
                assert!((key.is_new(), key.is_backed_up()) == (true, false));
                let words = key.words().unwrap();
                assert_eq!(words.len(), 12);
                assert_eq!(words[0].is_ascii(), language == MnemonicLanguage::English);
                let restored = StoredKey::from_mnemonic(&words.join(" "), SERVER).unwrap();
                assert!(restored.is_same_as(&key));
                assert_eq!(restored.user_id(), key.user_id());
                // The user has these from somewhere.
                assert!((restored.is_new(), restored.is_backed_up()) == (false, true));
                assert!(restored.words().is_none());

                key.set_backed_up();
                key.store(&secrets).await.unwrap();
                let mut key = stored(&secrets).await;
                assert!((key.is_new(), key.is_backed_up()) == (true, true));
                assert!(key.words().is_none());

                key.set_registered();
                key.store(&secrets).await.unwrap();
                let key = stored(&secrets).await;
                assert!((key.is_new(), key.is_backed_up()) == (false, true));
                assert!(key.words().is_none());
            }
        });
    }

    #[test]
    fn a_key_is_never_written_over() {
        block_on(async {
            let secrets = MemorySecretStore::new();
            let first = new_key(1, MnemonicLanguage::English);
            first.store(&secrets).await.unwrap();
            let other = new_key(2, MnemonicLanguage::English);
            let exists = (ErrorKind::Conflict, identity_codes::KEY_IDENTITY_EXISTS);
            let error = other.store(&secrets).await.unwrap_err();
            assert_eq!((error.kind, error.code.as_str()), exists);
            let error = other.is_here(&secrets).await.unwrap_err();
            assert_eq!((error.kind, error.code.as_str()), exists);
            // Nor the same key on another server, which is another account.
            let elsewhere = first.words().unwrap().join(" ");
            let elsewhere = StoredKey::from_mnemonic(&elsewhere, "hs2.usir.test").unwrap();
            assert!(elsewhere.store(&secrets).await.is_err());
            assert!(stored(&secrets).await.is_same_as(&first));

            for (written, code) in [
                (&[1; 9][..], identity_codes::KEY_IDENTITY_UNREADABLE),
                (&[3; 40], identity_codes::KEY_IDENTITY_NEWER),
            ] {
                let secrets = phone(&first.0, written).await;
                let seed = secrets.get(SEED_NAME).await.unwrap();
                for key in [&other, &first] {
                    assert_eq!(key.store(&secrets).await.unwrap_err().code, code);
                }
                assert_eq!(public(&secrets).await, written);
                assert_eq!(secrets.get(SEED_NAME).await.unwrap(), seed);
            }
        });
    }

    /// The words of a key that replaced another do not say whose it is, but
    /// this phone does when the account is here. The one that is about to
    /// replace that comes to its place with them, with a key file or from this
    /// phone itself, but not before the server may have it.
    #[test]
    fn a_key_that_was_submitted_takes_its_place() {
        block_on(async {
            let words = |key: &StoredKey| mnemonic::words(&key.0.seed, Language::English).join(" ");
            let current = StoredKey(rotated());
            let next = StoredKey(successor(&current.0, 5));
            let file = next.key_file(Timestamp::from_millis(1));
            let next_key = next.0.own.chain.current_key();
            for (is_lost, brings) in [
                (false, "nothing"),
                (false, "words"),
                (true, "words"),
                (false, "file"),
                (true, "file"),
            ] {
                let secrets = phone_with(&current.0).await;
                let known = StoredKey::from_mnemonic(&words(&current), SERVER).unwrap();
                assert!(!known.is_same_as(&current));
                let known = known.as_known_here(&secrets).await.unwrap();
                assert!(known.is_same_as(&current) && known.is_here(&secrets).await.unwrap());
                let elsewhere = StoredKey::from_mnemonic(&words(&current), "hs2.usir.test").unwrap();
                let elsewhere = elsewhere.as_known_here(&secrets).await.unwrap();
                assert!(elsewhere.is_here(&secrets).await.is_err());

                next.0.store_as_next(&secrets).await.unwrap();
                assert!(StoredKey::read_submitted(&secrets).await.unwrap().is_none());
                let brought = || async {
                    let key = match brings {
                        "words" => StoredKey::from_mnemonic(&words(&next), SERVER).unwrap(),
                        "file" => StoredKey::from_backup(&file).unwrap(),
                        _ => return StoredKey::read_submitted(&secrets).await.unwrap(),
                    };
                    Some(key.as_known_here(&secrets).await.unwrap())
                };
                if let ("words", Some(key)) = (brings, brought().await) {
                    let error = key.store(&secrets).await.unwrap_err();
                    assert_eq!(error.code, identity_codes::KEY_IDENTITY_EXISTS);
                }

                let is_submitted = own::change_next(&secrets, &next_key, |next| next.submitted = true).await;
                assert!(is_submitted.unwrap());
                if is_lost {
                    secrets.lose(SECOND_SEED_NAME);
                    let error = StoredKey::read_submitted(&secrets).await.unwrap_err();
                    assert_eq!(error.code, identity_codes::KEY_IDENTITY_UNREADABLE);
                }
                let mut key = brought().await.unwrap();
                assert!(key.is_same_as(&next) && key.is_here(&secrets).await.unwrap());
                assert!(stored(&secrets).await.is_same_as(&current));
                key.set_registered();
                key.store(&secrets).await.unwrap();
                let key = stored(&secrets).await;
                assert!(key.is_same_as(&next) && !key.is_new());
                assert!(StoredKey::read_submitted(&secrets).await.unwrap().is_none());
                // What the other opened is still there.
                assert!(Public::read(&secrets).await.unwrap().unwrap().unfinished);
                assert_eq!(secrets.names(), [SECRET_NAME, SECOND_SEED_NAME]);
            }
        });
    }

    /// The user has replaced the key on another phone since, and has the
    /// present one along. An earlier one does not take its place, nor does one
    /// that somebody else made with an earlier one, nor that of another
    /// account.
    #[test]
    fn a_later_key_of_the_account_takes_its_place() {
        block_on(async {
            let first = OwnKey::unrotated(IdentitySeed::from_bytes([1; 16]), SERVER).unwrap();
            let [second, fork] = [5, 6].map(|byte| StoredKey(successor(&first, byte)));
            let third = StoredKey(successor(&second.0, 7));
            let first = StoredKey(first);
            for (here, brought, gives_way) in [
                (&first, &second, true),
                (&first, &third, true),
                (&second, &third, true),
                (&second, &second, true),
                (&second, &first, false),
                (&third, &first, false),
                (&second, &fork, false),
                (&fork, &third, false),
            ] {
                let secrets = phone_with(&here.0).await;
                let stored = brought.store(&secrets).await;
                match gives_way {
                    true => stored.unwrap(),
                    false => assert_eq!(stored.unwrap_err().code, identity_codes::KEY_IDENTITY_EXISTS),
                }
                assert_eq!(brought.is_here(&secrets).await.is_ok(), gives_way);
                let there = if gives_way { brought } else { here };
                assert!(self::stored(&secrets).await.is_same_as(there));
                assert_eq!(secrets.names().len(), 2);
            }
        });
    }

    /// Nobody can read the key any more, but whose it was is known. Whoever
    /// has the words puts it back.
    #[test]
    fn a_lost_key_comes_back_with_its_words() {
        block_on(async {
            let secrets = MemorySecretStore::new();
            let mut key = new_key(1, MnemonicLanguage::English);
            let words = key.words().unwrap().join(" ");
            key.set_registered();
            key.store(&secrets).await.unwrap();
            secrets.lose(SEED_NAME);
            let error = StoredKey::read(&secrets).await.unwrap_err();
            assert_eq!(error.code, identity_codes::KEY_IDENTITY_UNREADABLE);

            let other = new_key(2, MnemonicLanguage::English);
            let error = other.store(&secrets).await.unwrap_err();
            assert_eq!(error.code, identity_codes::KEY_IDENTITY_EXISTS);
            let again = StoredKey::from_mnemonic(&words, SERVER).unwrap();
            assert!(again.is_here(&secrets).await.unwrap());
            again.store(&secrets).await.unwrap();
            assert!(stored(&secrets).await.is_same_as(&key));
        });
    }

    #[test]
    fn a_locked_phone_gives_no_key_and_takes_none() {
        block_on(async {
            let empty = MemorySecretStore::new();
            empty.set_locked(true);
            let key = new_key(1, MnemonicLanguage::English);
            assert!(StoredKey::read(&empty).await.unwrap().is_none());
            let error = key.store(&empty).await.unwrap_err();
            assert_eq!(
                (error.kind, &*error.code),
                (ErrorKind::Unavailable, store_codes::LOCKED)
            );
            assert_eq!(empty.names(), [""; 0]);

            let secrets = phone_with(&key.0).await;
            secrets.set_locked(true);
            assert!(key.is_here(&secrets).await.unwrap());
            for error in [
                StoredKey::read(&secrets).await.unwrap_err(),
                key.store(&secrets).await.unwrap_err(),
            ] {
                assert_eq!(error.code, store_codes::LOCKED);
            }
            // Logging out does not wait for the user.
            delete(&secrets, Some(key.user_id())).await.unwrap();
            assert_eq!(secrets.names(), [""; 0]);
        });
    }

    #[test]
    fn what_a_new_key_says_of_itself_is_read_strictly() {
        block_on(async {
            let StoredKey(key) = new_key(1, MnemonicLanguage::ChineseSimplified);
            let good = public(&phone_with(&key).await).await;
            let good = String::from_utf8(good).unwrap();
            let new = r#""new":{"backed_up":false,"language":"chinese_simplified"}"#;
            assert!(good.contains(new), "{good}");
            for other in [
                r#""new":{"backed_up":false,"language":"klingon"}"#,
                r#""new":{"backed_up":0,"language":"english"}"#,
                r#""new":{"backed_up":false}"#,
                r#""new":{"backed_up":false,"language":"english","later":1}"#,
                r#""new":true"#,
                r#""newer":{"backed_up":false,"language":"english"}"#,
            ] {
                let secrets = phone(&key, good.replace(new, other).as_bytes()).await;
                let error = StoredKey::read(&secrets).await.unwrap_err();
                assert_eq!(error.code, identity_codes::KEY_IDENTITY_UNREADABLE, "{other}");
            }
        });
    }

    #[test]
    fn a_word_counts_at_its_place_however_it_is_written() {
        let seed = IdentitySeed::from_bytes([0; 16]);
        let key = StoredKey(unrotated(seed, SERVER).unwrap());
        // "abandon" eleven times, then "about"; 的 eleven times, then 在.
        let right = |positions: &[usize], words: &[&str]| key.has_words(positions, &typed(words));
        assert!(right(&[2, 6, 12], &["abandon", "abandon", "about"]));
        assert!(right(&[2, 6, 12], &["的", "的", "在"]));
        assert!(right(&[2, 6, 12], &[" Abandon ", "ＡＢＡＮＤＯＮ", "ABOUT\n"]));
        assert!(!right(&[2, 6, 11], &["abandon", "abandon", "about"]));
        assert!(!right(&[2, 6, 12], &["abandon", "about", "abandon"]));
        assert!(!right(&[2, 6, 12], &["abandon", "abandon", "abou"]));
        assert!(!right(&[2, 6, 12], &["abandon", "abandon", ""]));
        assert!(!right(&[2, 6, 12], &["abandon", "abandon", "about about"]));
        assert!(!right(&[2, 6, 12], &["abandon", "abandon"]));
        assert!(!right(&[2, 6], &["abandon", "abandon", "about"]));
        assert!(!right(&[0, 6, 12], &["abandon", "abandon", "about"]));
        assert!(!right(&[2, 6, 13], &["abandon", "abandon", "about"]));
        assert!(!right(&[13, 14, 15], &["", "", ""]));
    }

    #[test]
    fn words_that_are_no_mnemonic_say_why() {
        for (words, code) in [
            ("abandon abandon", identity_codes::MNEMONIC_WORD_COUNT),
            (
                "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon klingon",
                identity_codes::MNEMONIC_UNKNOWN_WORD,
            ),
            (
                "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon",
                identity_codes::MNEMONIC_CHECKSUM,
            ),
        ] {
            let error = StoredKey::from_mnemonic(words, SERVER).unwrap_err();
            assert_eq!((error.kind, error.code.as_str()), (ErrorKind::InvalidInput, code));
        }
        let words = new_key(1, MnemonicLanguage::English).words().unwrap().join(" ");
        for server in ["", "HS1.usir.test", "https://hs1.usir.test", "hs1 usir"] {
            for error in [
                StoredKey::from_mnemonic(&words, server).unwrap_err(),
                StoredKey::generate(server, MnemonicLanguage::English, &SeededRng::new(1)).unwrap_err(),
            ] {
                assert_eq!(error.kind, ErrorKind::InvalidInput, "{server}");
            }
        }
    }

    #[test]
    fn a_key_file_has_the_key() {
        let key = new_key(1, MnemonicLanguage::English);
        let front = key.key_file(Timestamp::from_millis(7));
        assert_eq!((&front.user_id, front.created.as_millis()), (key.user_id(), 7));
        assert!(front.secrets == BackupSecrets::default());
        assert!(key.is_in(&front));
        assert!(!new_key(2, MnemonicLanguage::English).is_in(&front));
        let read = StoredKey::from_backup(&front).unwrap();
        assert!(read.is_same_as(&key) && !read.is_new());

        // The same key can be that of an account elsewhere.
        let other = Front {
            user_id: UserId::new(key.user_id().as_str().replace("hs1", "hs2")),
            ..key.key_file(Timestamp::from_millis(7))
        };
        assert!(!key.is_in(&other));
        let without = Front {
            identity: None,
            ..front
        };
        assert!(!key.is_in(&without));
        let error = StoredKey::from_backup(&without).unwrap_err();
        assert_eq!(
            (error.kind, error.code.as_str()),
            (ErrorKind::NotFound, backup_codes::NO_KEY)
        );
    }

    #[test]
    fn a_key_that_was_replaced_is_another() {
        let now = StoredKey(rotated());
        let before = StoredKey(OwnKey::unrotated(IdentitySeed::from_bytes([1; 16]), SERVER).unwrap());
        assert_eq!(now.user_id(), before.user_id());
        assert!(now.is_rotated() && !before.is_rotated());
        assert!(!now.is_same_as(&before) && !before.is_same_as(&now));

        let file = |key: &StoredKey| key.key_file(Timestamp::from_millis(7));
        assert!(now.is_in(&file(&now)) && before.is_in(&file(&before)));
        assert!(!now.is_in(&file(&before)) && !before.is_in(&file(&now)));
        // The file has the earlier keys as well.
        assert!(StoredKey::from_backup(&file(&now)).unwrap().is_same_as(&now));
    }

    #[test]
    fn it_signs_for_its_server() {
        let key = new_key(1, MnemonicLanguage::English);
        let now = Timestamp::from_millis(1_797_465_600_000);
        let login = key.sign_login(&[5; 32], now).unwrap();
        let login = Value::from_json(&login).unwrap();
        let public_key = b64::decode_array(key.public_key().as_str()).unwrap();
        let check = |server: &str| key_login::verify_key_login(&login, &public_key, server, &[5; 32], now);
        assert_eq!(check(SERVER), Ok(()));
        assert!(check("hs2.usir.test").is_err());
        assert_eq!(key.server_name(), SERVER);
        assert!(!key.is_rotated());
    }

    #[test]
    fn its_codes_are_the_apps_own() {
        for code in codes::ALL {
            assert!(code.starts_with("USIR_SECURITY_"), "{code}");
            assert!(
                usir_types::error_codes::ALL.iter().all(|info| info.code != *code),
                "{code}"
            );
        }
    }

    #[test]
    fn logging_out_leaves_no_key_of_the_account() {
        block_on(async {
            let (own, other) = (key(1), key(2));
            let own_id = own.own.user_id.clone();
            let whole = public(&phone_with(&own).await).await;
            for readable_or_not in [&whole[..], &whole[..20], &[3; 40]] {
                for account in [Some(&own_id), None] {
                    let secrets = phone(&own, readable_or_not).await;
                    delete(&secrets, account).await.unwrap();
                    assert_eq!(secrets.names(), [""; 0]);
                    // There is nothing left to do.
                    delete(&secrets, account).await.unwrap();
                }
            }
            // It was stopped halfway when it stored the key, or deleted it.
            for left in [SECRET_NAME, SEED_NAME] {
                for account in [Some(&own_id), None] {
                    let secrets = phone_with(&own).await;
                    secrets.delete(left).await.unwrap();
                    delete(&secrets, account).await.unwrap();
                    assert_eq!(secrets.names(), [""; 0]);
                }
            }
            // The one that waits to be registered stays.
            let secrets = phone_with(&other).await;
            delete(&secrets, Some(&own_id)).await.unwrap();
            assert!(stored(&secrets).await.is_same_as(&StoredKey(other)));
        });
    }

    #[test]
    fn an_account_without_a_key_takes_none_along() {
        block_on(async {
            let alice = UserId::new(ALICE);
            let whole = public(&phone_with(&key(1)).await).await;
            for of_another in [&whole[..], &whole[..20], &[3; 40]] {
                let secrets = phone(&key(1), of_another).await;
                delete(&secrets, Some(&alice)).await.unwrap();
                assert_eq!(secrets.names(), [SECRET_NAME, SEED_NAME]);
            }
        });
    }
}
