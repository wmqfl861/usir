// SPDX-License-Identifier: AGPL-3.0-only

//! The key of the key identity on this phone, for whoever has neither a login
//! nor an archive: `usir-core` to sign up and to log in with it, while the app
//! starts, when the archive cannot be opened, and to log out.
//!
//! A [`DeviceIdentity`](crate::provider::DeviceIdentity) remembers what it
//! has read of the key. So the one of the account is gone when [`delete`] is
//! called, and made after [`StoredKey::store`].

use serde_json::Value as Json;
use usir_types::identity::{IdentityPublicKey, MnemonicLanguage, ReauthPurpose, codes as identity_codes};
use usir_types::{ErrorKind, Result, Rng, SecretStore, Timestamp, UserId, UsirError};
use zeroize::Zeroizing;

use crate::backup::body::{BackupIdentity, BackupSecrets, Front};
use crate::backup::codes as backup_codes;
use crate::mnemonic::{self, Language, MnemonicError, Typed};
use crate::own::{New, Own, OwnKey, SECRET_NAME, word_list};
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

    /// Every code of this module.
    pub const ALL: &[&str] = &[BACKUP_UNCHECKED, CLOCK_WRONG];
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
    /// says: the words do not tell which.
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

    /// The one on this phone; `None` when there is none. Fails as [`account`]
    /// does.
    pub async fn read(secrets: &dyn SecretStore) -> Result<Option<Self>> {
        let secret = secrets.get(SECRET_NAME).await?;
        secret.map(|secret| OwnKey::from_secret(&secret).map(Self)).transpose()
    }

    /// Whether this phone has it already. Fails with `KEY_IDENTITY_EXISTS`
    /// when it has another one, and with the errors of [`Self::read`].
    pub async fn is_here(&self, secrets: &dyn SecretStore) -> Result<bool> {
        match Self::read(secrets).await? {
            Some(here) if !here.is_same_as(self) => Err(key_identity_exists()),
            here => Ok(here.is_some()),
        }
    }

    /// Puts it into the secure storage. Of the same key, this takes the place
    /// of what was known.
    ///
    /// Never writes over another key, which could be the only one there is of
    /// somebody's account: fails as [`Self::is_here`] does.
    pub async fn store(&self, secrets: &dyn SecretStore) -> Result<()> {
        self.is_here(secrets).await?;
        secrets.put(SECRET_NAME, self.0.to_secret()).await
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

/// The account whose key is on this phone; `None` when there is no key.
///
/// Fails with `USIR_SECURITY_KEY_IDENTITY_UNREADABLE` when the key cannot be
/// read, and with `USIR_SECURITY_KEY_IDENTITY_NEWER` when a newer version of
/// the app stored it.
pub async fn account(secrets: &dyn SecretStore) -> Result<Option<UserId>> {
    Ok(StoredKey::read(secrets).await?.map(|key| key.0.own.user_id))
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
        let Some(secret) = secrets.get(SECRET_NAME).await? else {
            return Ok(());
        };
        let of_another = match OwnKey::from_secret(&secret) {
            Ok(key) => key.own.user_id != *account,
            // Only that an account without a key never had it can be told.
            Err(_) => contacts::root_id(account).is_none(),
        };
        if of_another {
            return Ok(());
        }
    }
    secrets.delete(SECRET_NAME).await
}

#[cfg(test)]
mod tests {
    use usir_testkit::block_on;
    use usir_testkit::platform::{MemorySecretStore, SeededRng};
    use usir_types::SecretBytes;

    use super::*;
    use crate::b64;
    use crate::canonical_json::Value;
    use crate::own::tests::rotated;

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

    /// A phone with `secret` where the key of a key identity is.
    async fn phone(secret: &[u8]) -> MemorySecretStore {
        let secrets = MemorySecretStore::new();
        let secret = SecretBytes::new(secret.to_vec());
        secrets.put(SECRET_NAME, secret).await.unwrap();
        secrets
    }

    async fn has_key(secrets: &MemorySecretStore) -> bool {
        secrets.get(SECRET_NAME).await.unwrap().is_some()
    }

    #[test]
    fn the_key_tells_whose_it_is() {
        block_on(async {
            assert_eq!(account(&MemorySecretStore::new()).await.unwrap(), None);
            let key = key(1);
            let secret = key.to_secret();
            let secrets = phone(secret.expose()).await;
            assert_eq!(account(&secrets).await.unwrap(), Some(key.own.user_id));

            let cut = &secret.expose()[..secret.expose().len() - 1];
            let error = account(&phone(cut).await).await.unwrap_err();
            assert_eq!(error.code, identity_codes::KEY_IDENTITY_UNREADABLE);
            let error = account(&phone(&[2; 40]).await).await.unwrap_err();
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

            for (secret, code) in [
                (&[1; 9][..], identity_codes::KEY_IDENTITY_UNREADABLE),
                (&[2; 40], identity_codes::KEY_IDENTITY_NEWER),
            ] {
                let secrets = phone(secret).await;
                assert_eq!(other.store(&secrets).await.unwrap_err().code, code);
                assert_eq!(secrets.get(SECRET_NAME).await.unwrap().unwrap().expose(), secret);
            }
        });
    }

    #[test]
    fn what_a_new_key_says_of_itself_is_read_strictly() {
        let good = new_key(1, MnemonicLanguage::ChineseSimplified).0.to_secret();
        let text = String::from_utf8_lossy(&good.expose()[17..]).into_owned();
        let new = r#""new":{"backed_up":false,"language":"chinese_simplified"}"#;
        assert!(text.contains(new), "{text}");
        for other in [
            r#""new":{"backed_up":false,"language":"klingon"}"#,
            r#""new":{"backed_up":0,"language":"english"}"#,
            r#""new":{"backed_up":false}"#,
            r#""new":{"backed_up":false,"language":"english","later":1}"#,
            r#""new":true"#,
            r#""newer":{"backed_up":false,"language":"english"}"#,
        ] {
            let secret = [&good.expose()[..17], text.replace(new, other).as_bytes()].concat();
            let error = OwnKey::from_secret(&SecretBytes::new(secret)).unwrap_err();
            assert_eq!(error.code, identity_codes::KEY_IDENTITY_UNREADABLE, "{other}");
        }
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
        block_on(async {
            for (here, other) in [(&now, &before), (&before, &now)] {
                let secrets = phone(here.0.to_secret().expose()).await;
                let error = other.store(&secrets).await.unwrap_err();
                assert_eq!(error.code, identity_codes::KEY_IDENTITY_EXISTS);
                assert!(stored(&secrets).await.is_same_as(here));
            }
        });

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
            let secret = own.to_secret();
            let cut = &secret.expose()[..20];
            for readable_or_not in [secret.expose(), cut, &[2; 40]] {
                for account in [Some(&own_id), None] {
                    let secrets = phone(readable_or_not).await;
                    delete(&secrets, account).await.unwrap();
                    assert!(!has_key(&secrets).await);
                    // There is nothing left to do.
                    delete(&secrets, account).await.unwrap();
                }
            }
            // The one that waits to be registered stays.
            let secrets = phone(other.to_secret().expose()).await;
            delete(&secrets, Some(&own_id)).await.unwrap();
            assert_eq!(account(&secrets).await.unwrap(), Some(other.own.user_id));
        });
    }

    #[test]
    fn an_account_without_a_key_takes_none_along() {
        block_on(async {
            let alice = UserId::new(ALICE);
            let secret = key(1).to_secret();
            for of_another in [secret.expose(), &secret.expose()[..20], &[2; 40]] {
                let secrets = phone(of_another).await;
                delete(&secrets, Some(&alice)).await.unwrap();
                assert!(has_key(&secrets).await);
            }
        });
    }
}
