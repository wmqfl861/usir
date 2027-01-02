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
//!
//! While the user replaces the key, there are two seeds. The next one waits
//! in the other of two places ([`Place`]), and what goes with it in the field
//! `next` of the public part ([`Next`]). Once the server has taken it, writing
//! the public part once makes it the current one ([`accept_next`]): at no
//! moment do the two parts not belong together, and the phone may be locked.
//! The field `unfinished` is there from that moment until the account has a
//! new encryption identity as well ([`finish_replacing`]).

use usir_types::crypto::{RecoveryPassphrase, RecoverySecret};
use usir_types::error_codes::USIR_AUTH_KEY_CHAIN_FULL;
use usir_types::identity::{IdentityPublicKey, MnemonicLanguage, OwnKeyIdentity, codes};
use usir_types::secret_store::codes as store_codes;
use usir_types::{ErrorKind, Result, SecretAccess, SecretBytes, SecretStore, Timestamp, UserId, UsirError};

use crate::account_id::{self, AccountIdError};
use crate::canonical_json::{self, Object, Value};
use crate::declaration::{self, DeclarationError};
use crate::mnemonic::Language;
use crate::own_chain::{self, OwnChain};
use crate::seed::{IdentitySeed, SEED_BYTES};
use crate::signed::has_fields;
use crate::signing::PublicKey;
use crate::{b64, contacts};

/// The name of the public part in the platform's secure storage.
pub(crate) const SECRET_NAME: &str = "identity.key";
/// The name of the seed there.
pub(crate) const SEED_NAME: &str = "identity.seed";
/// The other place for a seed.
pub(crate) const SECOND_SEED_NAME: &str = "identity.seed.2";

/// In version 1 the seed was in front of the JSON. No phone of a user has it:
/// that was before the first release.
const VERSION: u8 = 2;
const SEED_VERSION: u8 = 1;
const FIELDS: [&str; 3] = ["chain", "key", "user_id"];
const NEW: &str = "new";
const NEW_FIELDS: [&str; 2] = ["backed_up", "language"];
const NEXT: &str = "next";
const NEXT_FIELDS: [&str; 4] = ["backed_up", "language", "statement", "submitted"];
/// In which place the seed of the current key is, when that is the second.
const SEED: &str = "seed";
const UNFINISHED: &str = "unfinished";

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

    /// Whether `later` is the same account after its key was replaced, once or
    /// more often.
    pub(crate) fn is_followed_by(&self, later: &Self) -> bool {
        let (keys, later_keys) = (self.chain.keys(), later.chain.keys());
        self.user_id == later.user_id && later_keys.len() > keys.len() && later_keys.starts_with(keys)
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
    fn to_fields(self) -> Object {
        Object::from([
            ("backed_up".to_owned(), Value::Bool(self.backed_up)),
            ("language".to_owned(), Value::from(word_list(self.language).name())),
        ])
    }

    fn from_json(json: &Value) -> Option<Self> {
        let object = json.as_object().filter(|object| has_fields(object, &NEW_FIELDS, &[]))?;
        Self::from_fields(object)
    }

    fn from_fields(object: &Object) -> Option<Self> {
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

/// The key that is about to replace the current one, without its seed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Next {
    /// The chain up to this key. The current key has signed the last step, and
    /// does so only once: what is sent again is the same.
    pub(crate) chain: OwnChain,
    pub(crate) new: New,
    /// The server may have taken it. There is no way back then, and only the
    /// server says which of the two keys counts.
    pub(crate) submitted: bool,
}

impl Next {
    fn to_json(&self) -> Value {
        let mut object = self.new.to_fields();
        let statement = self.chain.statements().last().expect("the step to this key");
        object.insert("statement".to_owned(), statement.clone());
        object.insert("submitted".to_owned(), Value::Bool(self.submitted));
        Value::Object(object)
    }

    /// Reads what is to replace the current key of `own`.
    fn from_json(json: &Value, own: &Own) -> Option<Self> {
        let object = json
            .as_object()
            .filter(|object| has_fields(object, &NEXT_FIELDS, &[]))?;
        let Value::Bool(submitted) = *object.get("submitted")? else {
            return None;
        };
        let statement = object.get("statement")?;
        let new_key = declaration::verify_rotation(statement).ok()?.new_key;
        Some(Self {
            chain: extended(own, statement, &new_key).ok()?,
            new: New::from_fields(object)?,
            submitted,
        })
    }
}

/// The chain of `own` with one step more, `statement`, to `new_key`.
fn extended(own: &Own, statement: &Value, new_key: &PublicKey) -> std::result::Result<OwnChain, DeclarationError> {
    let steps = own.chain.statements().iter().chain([statement]).cloned();
    own_chain::verify_own_chain(&Value::Array(steps.collect()), own.user_id.as_str(), new_key)
}

/// Where the seed of a key is. The key that replaces another one is in the
/// other place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    First,
    Second,
}

impl Place {
    fn name(self) -> &'static str {
        match self {
            Self::First => SEED_NAME,
            Self::Second => SECOND_SEED_NAME,
        }
    }

    fn other(self) -> Self {
        match self {
            Self::First => Self::Second,
            Self::Second => Self::First,
        }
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

    /// The same key identity with the key of `seed` in place of this one, which
    /// signs that at `now`. The user is shown its words in `language` until
    /// they have a backup.
    ///
    /// Fails with [`USIR_AUTH_KEY_CHAIN_FULL`] when the key was replaced as
    /// often as that can be.
    pub(crate) fn successor(&self, seed: IdentitySeed, language: MnemonicLanguage, now: Timestamp) -> Result<Self> {
        let failed = |error: &dyn std::fmt::Display| UsirError::internal(format!("no step to a new key: {error}"));
        let new_key = seed.identity_key().public_key();
        let statement = declaration::rotation_statement(&self.seed.identity_key(), &new_key, now);
        let statement = statement.map_err(|error| failed(&error))?;
        let chain = extended(&self.own, &statement, &new_key).map_err(|error| match error {
            DeclarationError::ChainTooLong => UsirError::new(
                ErrorKind::Forbidden,
                USIR_AUTH_KEY_CHAIN_FULL,
                "the key was replaced as often as it can be",
            ),
            error => failed(&error),
        })?;
        Ok(Self {
            own: Own {
                user_id: self.own.user_id.clone(),
                chain,
            },
            seed,
            new: Some(New {
                language,
                backed_up: false,
            }),
        })
    }

    /// The key identity on this device; `None` when there is none.
    ///
    /// Fails with `KEY_IDENTITY_UNREADABLE` when nobody can read it any more,
    /// with `KEY_IDENTITY_NEWER` when a later version of the app stored it,
    /// and with [`LOCKED`](store_codes::LOCKED) while the phone is locked.
    /// Whatever else the secure storage fails with may pass as well.
    pub(crate) async fn read(secrets: &dyn SecretStore) -> Result<Option<Self>> {
        let Some(Public { own, new, place, .. }) = Public::read(secrets).await? else {
            return Ok(None);
        };
        Self::with_seed(secrets, place, own, new).await.map(Some)
    }

    /// The key that is about to replace the one on this device, which has
    /// [`Self::new`]; `None` when none is. Fails as [`Self::read`] does.
    pub(crate) async fn read_next(secrets: &dyn SecretStore) -> Result<Option<Self>> {
        let Some(Public { own, next, place, .. }) = Public::read(secrets).await? else {
            return Ok(None);
        };
        let Some(Next { chain, new, .. }) = next else {
            return Ok(None);
        };
        let user_id = own.user_id;
        let own = Own { user_id, chain };
        Self::with_seed(secrets, place.other(), own, Some(new)).await.map(Some)
    }

    async fn with_seed(secrets: &dyn SecretStore, place: Place, own: Own, new: Option<New>) -> Result<Self> {
        let seed = read_seed(secrets, place).await?;
        let seed = seed.filter(|seed| seed.identity_key().public_key() == own.chain.current_key());
        let seed = seed.ok_or_else(unreadable)?;
        Ok(Self { own, seed, new })
    }

    /// Stores it in place of what there is. Of the same key, a key that is
    /// about to replace it stays, as one without a backup as long as the
    /// server cannot have it. When it is that key itself, and has been
    /// submitted, it comes to its place ([`accept_next`]): the server has
    /// taken it. One that has replaced the key here on another phone goes into
    /// the other place first as well.
    pub(crate) async fn store(&self, secrets: &dyn SecretStore) -> Result<()> {
        let before = Public::read(secrets).await?;
        if let Some(before) = &before
            && before.has_submitted(&self.own)
        {
            put_missing_seed(secrets, before.place.other(), &self.seed).await?;
            accept_next(secrets, &self.own.chain.current_key()).await?;
            // It opens nothing any more, and when this fails it is nobody's.
            let _ = delete_replaced_seed(secrets).await;
            return Ok(());
        }
        if let Some(before) = &before
            && before.own.is_followed_by(&self.own)
        {
            return self.store_after(before, secrets).await;
        }
        let place = before.as_ref().map_or(Place::First, |before| before.place);
        match &before {
            Some(_) => put_missing_seed(secrets, place, &self.seed).await?,
            // Whatever seed there may be is nobody's.
            None => put_seed(secrets, place, &self.seed).await?,
        }
        let before = before.filter(|before| before.own == self.own);
        let unfinished = before.as_ref().is_some_and(|before| before.unfinished);
        let mut next = before.and_then(|before| before.next);
        if let Some(next) = next.as_mut().filter(|next| !next.submitted) {
            // The user has logged in again, perhaps on another phone before:
            // its words were good for nothing then, and may be gone.
            next.new.backed_up = false;
        }
        let public = Public {
            own: self.own.clone(),
            new: self.new,
            unfinished,
            next,
            place,
        };
        public.write(secrets).await
    }

    /// Stores it in place of `before`, an earlier key of its account, which the
    /// user has replaced on another phone.
    async fn store_after(&self, before: &Public, secrets: &dyn SecretStore) -> Result<()> {
        // The key that waits here was to replace that one too, and does not go
        // with this one.
        if before.next.is_some() {
            Public {
                next: None,
                ..before.clone()
            }
            .write(secrets)
            .await?;
        }
        let place = before.place.other();
        put_seed(secrets, place, &self.seed).await?;
        let public = Public {
            own: self.own.clone(),
            new: self.new,
            // Whatever goes with the account is new on this phone.
            unfinished: false,
            next: None,
            place,
        };
        public.write(secrets).await?;
        // It opens nothing any more, and when this fails it is nobody's.
        let _ = delete_replaced_seed(secrets).await;
        Ok(())
    }

    /// Has this key, a [successor](Self::successor) of the one on this device,
    /// wait there to replace it.
    pub(crate) async fn store_as_next(&self, secrets: &dyn SecretStore) -> Result<()> {
        let before = Public::read(secrets).await?.ok_or_else(|| wrong("a key to replace"))?;
        let new = self.new.ok_or_else(|| wrong("a new key"))?;
        let steps = self.own.chain.keys().split_last().map(|(_, keys)| keys);
        if before.own.user_id != self.own.user_id || steps != Some(before.own.chain.keys()) {
            return Err(wrong("a key that goes with the one it replaces"));
        }
        // Whatever seed there may be is nobody's: no key waits.
        if before.next.is_some() {
            return Err(wrong("one key at a time"));
        }
        put_seed(secrets, before.place.other(), &self.seed).await?;
        let next = Some(Next {
            chain: self.own.chain.clone(),
            new,
            submitted: false,
        });
        Public { next, ..before }.write(secrets).await
    }
}

/// What there is to know about this device's key identity without its seed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Public {
    pub(crate) own: Own,
    pub(crate) new: Option<New>,
    /// The key that is about to replace the current one. No key that is `new`
    /// itself has one.
    pub(crate) next: Option<Next>,
    /// The current key has taken the place of another one here, and the
    /// account's encryption identity is still the one from before. Whoever has
    /// the other key has that as well, so this device holds back everything
    /// that would go there, whatever else it has lost or cannot ask.
    pub(crate) unfinished: bool,
    /// Where the seed of the current key is.
    place: Place,
}

impl Public {
    /// Reads it, also while the phone is locked; `None` when there is no key
    /// identity here. Says nothing about whether the seed can be read, and
    /// fails as [`OwnKey::read`] does.
    pub(crate) async fn read(secrets: &dyn SecretStore) -> Result<Option<Self>> {
        let secret = get(secrets, SECRET_NAME).await?;
        secret.map(|secret| Self::from_secret(&secret)).transpose()
    }

    /// Whether `own` is the account here with the key that is about to replace
    /// the current one, and the server may have taken that.
    pub(crate) fn has_submitted(&self, own: &Own) -> bool {
        let next = self.next.as_ref().filter(|next| next.submitted);
        own.user_id == self.own.user_id && next.is_some_and(|next| next.chain == own.chain)
    }

    /// Whether `own` may take the place of the key here once the server lets
    /// the user in with it: it is that key, or one that replaces it.
    pub(crate) fn gives_way_to(&self, own: &Own) -> bool {
        self.own == *own || self.has_submitted(own) || self.own.is_followed_by(own)
    }

    fn to_secret(&self) -> SecretBytes {
        let mut object = Object::from([
            ("user_id".to_owned(), Value::from(self.own.user_id.as_str())),
            ("key".to_owned(), Value::from(self.own.current_key().as_str())),
            ("chain".to_owned(), Value::Array(self.own.chain.statements().to_vec())),
        ]);
        object.extend(self.new.map(|new| (NEW.to_owned(), Value::Object(new.to_fields()))));
        object.extend(self.next.as_ref().map(|next| (NEXT.to_owned(), next.to_json())));
        object.extend((self.place == Place::Second).then(|| (SEED.to_owned(), Value::Integer(2))));
        object.extend(self.unfinished.then(|| (UNFINISHED.to_owned(), Value::Bool(true))));
        let text = Value::Object(object)
            .to_canonical()
            .expect("a chain that passed its checks is canonical JSON");
        SecretBytes::new([&[VERSION], text.as_bytes()].concat())
    }

    async fn write(&self, secrets: &dyn SecretStore) -> Result<()> {
        secrets.put(SECRET_NAME, self.to_secret()).await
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
            .filter(|object| has_fields(object, &FIELDS, &[NEW, NEXT, SEED, UNFINISHED]))?;
        let new = match object.get(NEW) {
            Some(new) => Some(New::from_json(new)?),
            None => None,
        };
        let place = match object.get(SEED) {
            Some(Value::Integer(2)) => Place::Second,
            Some(_) => return None,
            None => Place::First,
        };
        let unfinished = match object.get(UNFINISHED) {
            Some(Value::Bool(true)) => true,
            Some(_) => return None,
            None => false,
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
        let next = match object.get(NEXT) {
            Some(_) if new.is_some() => return None,
            Some(next) => Some(Next::from_json(next, &own)?),
            None => None,
        };
        Some(Self {
            own,
            new,
            next,
            unfinished,
            place,
        })
    }
}

/// Changes what this device knows of the key `next` that is about to replace
/// the one it has. `false`, and nothing changes, when that is another key or
/// none by now. The phone may be locked.
pub(crate) async fn change_next(
    secrets: &dyn SecretStore,
    next: &PublicKey,
    change: impl FnOnce(&mut Next) + Send,
) -> Result<bool> {
    let Some((mut public, mut waits)) = waiting(secrets, next).await? else {
        return Ok(false);
    };
    change(&mut waits);
    public.next = Some(waits);
    public.write(secrets).await.map(|()| true)
}

/// Makes the key `next` the one of the key identity on this device, now that
/// the server has taken it: whoever has the one before is locked out. From now
/// on [`Public::unfinished`]. `false`, and nothing changes, when that is
/// another key or none by now, as when this was done before. The phone may be
/// locked.
pub(crate) async fn accept_next(secrets: &dyn SecretStore, next: &PublicKey) -> Result<bool> {
    let Some((mut public, waits)) = waiting(secrets, next).await? else {
        return Ok(false);
    };
    public.own.chain = waits.chain;
    public.place = public.place.other();
    public.unfinished = true;
    public.write(secrets).await.map(|()| true)
}

/// The account has the encryption identity that goes with the current key: it
/// is not [`Public::unfinished`] any more. The phone may be locked.
pub(crate) async fn finish_replacing(secrets: &dyn SecretStore) -> Result<()> {
    match Public::read(secrets).await? {
        Some(mut public) if public.unfinished => {
            public.unfinished = false;
            public.write(secrets).await
        }
        _ => Ok(()),
    }
}

/// Drops the key `next`, which is not to replace the one on this device any
/// more. `false`, and nothing changes, when that is another key or none.
pub(crate) async fn drop_next(secrets: &dyn SecretStore, next: &PublicKey) -> Result<bool> {
    let Some((public, _)) = waiting(secrets, next).await? else {
        return Ok(false);
    };
    public.write(secrets).await?;
    secrets.delete(public.place.other().name()).await.map(|()| true)
}

/// Deletes the seed of the key that was replaced, or of one that never took
/// its place. Does nothing while a key waits there.
pub(crate) async fn delete_replaced_seed(secrets: &dyn SecretStore) -> Result<()> {
    match Public::read(secrets).await? {
        Some(Public { next: None, place, .. }) => secrets.delete(place.other().name()).await,
        _ => Ok(()),
    }
}

/// The public part without the key `next`, which waits there, and that key.
async fn waiting(secrets: &dyn SecretStore, next: &PublicKey) -> Result<Option<(Public, Next)>> {
    let Some(mut public) = Public::read(secrets).await? else {
        return Ok(None);
    };
    let waits = public.next.take().filter(|waits| waits.chain.current_key() == *next);
    Ok(waits.map(|waits| (public, waits)))
}

/// The seed in `place`; `None` when there is none. Fails as [`OwnKey::read`]
/// does.
async fn read_seed(secrets: &dyn SecretStore, place: Place) -> Result<Option<IdentitySeed>> {
    let secret = get(secrets, place.name()).await?;
    secret.map(|secret| seed_from_secret(&secret)).transpose()
}

/// Makes `seed` the one of the current key on this device. When it is that
/// already, it is not written again: it can be the only copy that there is.
pub(crate) async fn store_seed(secrets: &dyn SecretStore, seed: &IdentitySeed) -> Result<()> {
    let public = Public::read(secrets).await?;
    let place = public.map_or(Place::First, |public| public.place);
    put_missing_seed(secrets, place, seed).await
}

/// Puts `seed` into `place`, unless it is there.
async fn put_missing_seed(secrets: &dyn SecretStore, place: Place, seed: &IdentitySeed) -> Result<()> {
    match read_seed(secrets, place).await {
        Ok(Some(stored)) if stored == *seed => Ok(()),
        Err(error) if error.code != codes::KEY_IDENTITY_UNREADABLE => Err(error),
        _ => put_seed(secrets, place, seed).await,
    }
}

async fn put_seed(secrets: &dyn SecretStore, place: Place, seed: &IdentitySeed) -> Result<()> {
    // At its full size at once, so that growing leaves no copy behind.
    let mut bytes = Vec::with_capacity(1 + SEED_BYTES);
    bytes.push(SEED_VERSION);
    bytes.extend_from_slice(seed.expose());
    let secret = SecretBytes::new(bytes);
    secrets
        .put_with_access(place.name(), secret, SecretAccess::WhileUnlocked)
        .await
}

/// Deletes the key identity, whatever can be read of it, and the key that was
/// to replace its own.
pub(crate) async fn delete(secrets: &dyn SecretStore) -> Result<()> {
    secrets.delete(SEED_NAME).await?;
    secrets.delete(SECOND_SEED_NAME).await?;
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

/// Whoever calls checks for `what` first.
fn wrong(what: &str) -> UsirError {
    UsirError::internal(format!("replacing the key takes {what}"))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use async_trait::async_trait;
    use usir_testkit::block_on;
    use usir_testkit::platform::MemorySecretStore;

    use super::*;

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

    /// The names of the secrets that are changed in a secure storage, where
    /// only so many changes work.
    struct Changes<'a> {
        store: &'a MemorySecretStore,
        made: Mutex<Vec<String>>,
        most: usize,
    }

    impl<'a> Changes<'a> {
        fn new(store: &'a MemorySecretStore) -> Self {
            Self::at_most(usize::MAX, store)
        }

        fn at_most(most: usize, store: &'a MemorySecretStore) -> Self {
            let made = Mutex::default();
            Self { store, made, most }
        }

        fn made(&self) -> Vec<String> {
            self.made.lock().unwrap().clone()
        }

        fn make(&self, name: &str) -> Result<()> {
            let mut made = self.made.lock().unwrap();
            if made.len() == self.most {
                return Err(UsirError::internal("the app was stopped"));
            }
            made.push(name.to_owned());
            Ok(())
        }
    }

    #[async_trait]
    impl SecretStore for Changes<'_> {
        async fn get(&self, name: &str) -> Result<Option<SecretBytes>> {
            self.store.get(name).await
        }

        async fn put_with_access(&self, name: &str, secret: SecretBytes, access: SecretAccess) -> Result<()> {
            self.make(name)?;
            self.store.put_with_access(name, secret, access).await
        }

        async fn delete(&self, name: &str) -> Result<()> {
            self.make(name)?;
            self.store.delete(name).await
        }
    }

    fn now() -> Timestamp {
        Timestamp::from_millis(1_797_465_600_000)
    }

    /// The key `byte`, which is to replace `key`.
    pub(crate) fn successor(key: &OwnKey, byte: u8) -> OwnKey {
        key.successor(seed(byte), MnemonicLanguage::English, now()).unwrap()
    }

    /// What a phone knows of the keys on it: the current one and the next.
    async fn both(secrets: &dyn SecretStore) -> [Option<PublicKey>; 2] {
        let of = |key: Option<OwnKey>| {
            key.map(|key| {
                assert_eq!(key.seed.identity_key().public_key(), key.own.chain.current_key());
                key.own.chain.current_key()
            })
        };
        [
            of(OwnKey::read(secrets).await.unwrap()),
            of(OwnKey::read_next(secrets).await.unwrap()),
        ]
    }

    fn public_key(byte: u8) -> PublicKey {
        seed(byte).identity_key().public_key()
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
    /// is not written over. One that nobody can read any more is replaced, and
    /// so is the one of another key.
    #[test]
    fn the_seed_is_written_only_when_it_has_to_be() {
        block_on(async {
            let key = rotated();
            let store = MemorySecretStore::new();
            let secrets = Changes::new(&store);
            let written = || secrets.made().iter().filter(|name| *name == SEED_NAME).count();
            key.store(&secrets).await.unwrap();
            assert_eq!(written(), 1);
            key.store(&secrets).await.unwrap();
            store_seed(&secrets, &key.seed).await.unwrap();
            assert_eq!(written(), 1);
            store.lose(SEED_NAME);
            store_seed(&secrets, &key.seed).await.unwrap();
            assert_eq!(written(), 2);
            assert!(OwnKey::read(&secrets).await.unwrap().is_some());
            change(&store, SEED_NAME, |bytes| bytes[1] ^= 1).await;
            store_seed(&secrets, &key.seed).await.unwrap();
            assert_eq!(written(), 3);
            assert!(OwnKey::read(&secrets).await.unwrap().is_some());
            change(&store, SEED_NAME, |bytes| bytes[0] = 2).await;
            let error = key.store(&secrets).await.unwrap_err();
            assert_eq!((error.code.as_str(), written()), (codes::KEY_IDENTITY_NEWER, 3));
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

    /// Until the server has taken it, the key that is to replace another one
    /// is there besides it, and can be dropped.
    #[test]
    fn a_new_key_waits_next_to_the_one_it_replaces() {
        block_on(async {
            for key in [unrotated(1), rotated()] {
                let current = key.own.chain.current_key();
                let secrets = phone_with(&key).await;
                let next = successor(&key, 5);
                // One step on from the key that is here, and no further.
                successor(&next, 6).store_as_next(&secrets).await.unwrap_err();
                next.store_as_next(&secrets).await.unwrap();
                assert_eq!(both(&secrets).await, [Some(current), Some(public_key(5))]);
                assert_eq!(secrets.names(), [SECRET_NAME, SEED_NAME, SECOND_SEED_NAME]);
                assert_eq!(secrets.access(SECOND_SEED_NAME), Some(SecretAccess::WhileUnlocked));
                let read = OwnKey::read_next(&secrets).await.unwrap().unwrap();
                assert_eq!((&read.own, read.new), (&next.own, next.new));
                assert!(OwnKey::read(&secrets).await.unwrap().unwrap().new.is_none());

                // There is one at a time, and only of this key identity.
                for other in [successor(&key, 6), successor(&unrotated(7), 6)] {
                    let error = other.store_as_next(&secrets).await.unwrap_err();
                    assert_eq!(error.kind, ErrorKind::Internal);
                }

                // What is known of it can be told on a locked phone.
                secrets.set_locked(true);
                let set = |next: &mut Next| {
                    next.new.backed_up = true;
                    next.submitted = true;
                };
                assert!(!change_next(&secrets, &public_key(6), set).await.unwrap());
                assert!(change_next(&secrets, &public_key(5), set).await.unwrap());
                let known = Public::read(&secrets).await.unwrap().unwrap().next.unwrap();
                assert_eq!((known.new.backed_up, known.submitted), (true, true));
                assert_eq!(known.chain, next.own.chain);
                secrets.set_locked(false);

                // Another login with the same key changes nothing about it.
                key.store(&secrets).await.unwrap();
                assert_eq!(Public::read(&secrets).await.unwrap().unwrap().next, Some(known));

                assert!(!drop_next(&secrets, &public_key(6)).await.unwrap());
                assert!(drop_next(&secrets, &public_key(5)).await.unwrap());
                assert_eq!(both(&secrets).await, [Some(current), None]);
                assert_eq!(secrets.names(), [SECRET_NAME, SEED_NAME]);
                assert!(!drop_next(&secrets, &public_key(5)).await.unwrap());
                assert!(!accept_next(&secrets, &public_key(5)).await.unwrap());
            }
        });
    }

    /// Whoever logs in once more may have been on another phone meanwhile, and
    /// have thrown the words of a new key away that had come to nothing.
    #[test]
    fn after_another_login_the_backup_of_a_new_key_is_checked_again() {
        block_on(async {
            for submitted in [false, true] {
                let key = rotated();
                let secrets = phone_with(&key).await;
                successor(&key, 5).store_as_next(&secrets).await.unwrap();
                let set = |next: &mut Next| (next.new.backed_up, next.submitted) = (true, submitted);
                assert!(change_next(&secrets, &public_key(5), set).await.unwrap());
                key.store(&secrets).await.unwrap();
                let next = Public::read(&secrets).await.unwrap().unwrap().next.unwrap();
                // Once the server may have it, there is no way back.
                assert_eq!((next.submitted, next.new.backed_up), (submitted, submitted));
                assert_eq!(both(&secrets).await, [Some(public_key(2)), Some(public_key(5))]);
            }
        });
    }

    /// One change makes the new key the current one, on a locked phone too:
    /// stopped at any point, this phone has the one or the other.
    #[test]
    fn a_new_key_takes_the_place_of_the_other_at_once() {
        block_on(async {
            let mut key = rotated();
            let secrets = phone_with(&key).await;
            // Again and again: each in the place of the one before the last.
            for byte in 3..6 {
                let next = successor(&key, byte);
                next.store_as_next(&secrets).await.unwrap();
                secrets.set_locked(true);
                let changes = Changes::new(&secrets);
                assert!(accept_next(&changes, &public_key(byte)).await.unwrap());
                assert!(!accept_next(&changes, &public_key(byte)).await.unwrap());
                assert_eq!(changes.made(), [SECRET_NAME]);
                secrets.set_locked(false);
                assert_eq!(both(&secrets).await, [Some(public_key(byte)), None]);
                assert_eq!(secrets.names().len(), 3);
                delete_replaced_seed(&secrets).await.unwrap();
                delete_replaced_seed(&secrets).await.unwrap();
                assert_eq!(both(&secrets).await, [Some(public_key(byte)), None]);
                let place = if byte % 2 == 1 { SECOND_SEED_NAME } else { SEED_NAME };
                assert_eq!(secrets.names(), [SECRET_NAME, place]);

                let read = OwnKey::read(&secrets).await.unwrap().unwrap();
                assert_eq!(read.own.chain.keys().len(), usize::from(byte));
                assert_eq!(read.own.user_id, key.own.user_id);
                assert!(read.new.is_none());
                // A seed that nobody can read any more comes back there.
                secrets.lose(place);
                store_seed(&secrets, &seed(byte)).await.unwrap();
                read.store(&secrets).await.unwrap();
                assert_eq!(both(&secrets).await, [Some(public_key(byte)), None]);
                assert_eq!(secrets.names(), [SECRET_NAME, place]);
                key = read;

                // Until the account has what goes with it, everybody can tell.
                let is_unfinished = || async { Public::read(&secrets).await.unwrap().unwrap().unfinished };
                assert!(is_unfinished().await);
                secrets.set_locked(true);
                let changes = Changes::new(&secrets);
                finish_replacing(&changes).await.unwrap();
                finish_replacing(&changes).await.unwrap();
                assert_eq!(changes.made(), [SECRET_NAME]);
                assert!(!is_unfinished().await);
                secrets.set_locked(false);
            }
            delete(&secrets).await.unwrap();
            assert_eq!(secrets.names(), [""; 0]);
        });
    }

    /// Wherever the app is stopped, the current key is there, and the other
    /// one is whole or nobody's.
    #[test]
    fn a_new_key_is_there_or_it_is_not() {
        block_on(async {
            let current = Some(public_key(2));
            for most in 0..=2 {
                let secrets = phone_with(&rotated()).await;
                let next = successor(&rotated(), 5);
                let stored = next.store_as_next(&Changes::at_most(most, &secrets)).await;
                assert_eq!(stored.is_ok(), most == 2);
                let next = (most == 2).then(|| public_key(5));
                assert_eq!(both(&secrets).await, [current, next]);
                if next.is_none() {
                    // What it left does not keep another one out.
                    successor(&rotated(), 6).store_as_next(&secrets).await.unwrap();
                    assert_eq!(both(&secrets).await, [current, Some(public_key(6))]);
                }
            }
            for most in 0..=2 {
                let secrets = phone_with(&rotated()).await;
                successor(&rotated(), 5).store_as_next(&secrets).await.unwrap();
                let dropped = drop_next(&Changes::at_most(most, &secrets), &public_key(5)).await;
                assert_eq!(dropped.is_ok(), most == 2);
                let next = (most == 0).then(|| public_key(5));
                assert_eq!(both(&secrets).await, [current, next]);
                delete_replaced_seed(&secrets).await.unwrap();
                assert_eq!(secrets.names().len(), 2 + usize::from(most == 0));
            }
        });
    }

    /// The user has replaced the key on another phone, and logs in here with the
    /// one that the account has now. Wherever the app is stopped, the one or
    /// the other is there and whole.
    #[test]
    fn a_key_replaced_elsewhere_gives_way() {
        block_on(async {
            let key = rotated();
            let mut later = successor(&successor(&key, 3), 4);
            later.new = None;
            for waits in [None, Some(false), Some(true)] {
                for most in 0.. {
                    let secrets = phone_with(&key).await;
                    if let Some(submitted) = waits {
                        successor(&key, 5).store_as_next(&secrets).await.unwrap();
                        let set = |next: &mut Next| next.submitted = submitted;
                        assert!(change_next(&secrets, &public_key(5), set).await.unwrap());
                    }
                    let changes = Changes::at_most(most, &secrets);
                    let stored = later.store(&changes).await;
                    let is_done = changes.made().len() < most;
                    let [current, next] = both(&secrets).await;
                    assert_eq!(current == Some(public_key(4)), stored.is_ok(), "{waits:?}, {most}");
                    assert!(current.is_some() && (next.is_none() || most == 0));

                    later.store(&secrets).await.unwrap();
                    assert_eq!(both(&secrets).await, [Some(public_key(4)), None]);
                    delete_replaced_seed(&secrets).await.unwrap();
                    assert_eq!(secrets.names(), [SECRET_NAME, SECOND_SEED_NAME]);
                    let public = Public::read(&secrets).await.unwrap().unwrap();
                    assert_eq!((public.own, public.unfinished), (later.own.clone(), false));
                    if is_done {
                        assert_eq!(most, 4 + usize::from(waits.is_some()));
                        break;
                    }
                }
            }
        });
    }

    /// Only the current key makes the next one, and not without end.
    #[test]
    fn a_chain_has_64_steps() {
        let keys = |byte: u8| IdentitySeed::from_bytes([byte; SEED_BYTES]).identity_key();
        let steps = (1..=64).map(|byte| {
            let next = keys(byte + 1).public_key();
            declaration::rotation_statement(&keys(byte), &next, now()).unwrap()
        });
        let mut key = unrotated(1);
        let user_id = key.own.user_id.clone();
        let steps = Value::Array(steps.collect());
        key.own.chain = own_chain::verify_own_chain(&steps, user_id.as_str(), &public_key(65)).unwrap();
        key.seed = seed(65);
        let error = key.successor(seed(66), MnemonicLanguage::English, now()).unwrap_err();
        assert_eq!(
            (error.kind, error.code.as_str()),
            (ErrorKind::Forbidden, USIR_AUTH_KEY_CHAIN_FULL)
        );
    }

    #[test]
    fn a_new_key_that_does_not_belong_there_is_refused() {
        type Edit<'a> = &'a dyn Fn(&mut Object);
        fn next(object: &mut Object) -> &mut Object {
            match object.get_mut(NEXT) {
                Some(Value::Object(next)) => next,
                next => panic!("no next key: {next:?}"),
            }
        }
        let set = |object: &mut Object, name: &str, value: Value| drop(object.insert(name.to_owned(), value));
        let from_another = successor(&unrotated(1), 5).own.chain.statements()[0].clone();
        block_on(async {
            let edits: [Edit<'_>; 10] = [
                // A step from another key, and one that nobody signed.
                &|object| set(next(object), "statement", from_another.clone()),
                &|object| match next(object).get_mut("statement") {
                    Some(Value::Object(statement)) => set(statement, "ts", Value::Integer(0)),
                    statement => panic!("no statement: {statement:?}"),
                },
                // Less than goes with it, more, or something else.
                &|object| drop(next(object).remove("submitted")),
                &|object| set(next(object), "submitted", Value::Integer(0)),
                &|object| set(next(object), "more", Value::Bool(true)),
                &|object| set(object, NEXT, Value::Bool(true)),
                // Places there are not, and a key that has not logged in yet.
                &|object| set(object, SEED, Value::Integer(1)),
                &|object| set(object, SEED, Value::Integer(3)),
                &|object| set(object, UNFINISHED, Value::Bool(false)),
                &|object| {
                    let language = MnemonicLanguage::English;
                    let new = New {
                        language,
                        backed_up: true,
                    };
                    set(object, NEW, Value::Object(new.to_fields()));
                },
            ];
            for (n, edit) in edits.into_iter().enumerate() {
                let secrets = phone_with(&rotated()).await;
                successor(&rotated(), 5).store_as_next(&secrets).await.unwrap();
                change(&secrets, SECRET_NAME, |bytes| {
                    let text = std::str::from_utf8(&bytes[1..]).unwrap();
                    let Ok(Value::Object(mut object)) = canonical_json::parse(text) else {
                        panic!("no object: {text}");
                    };
                    edit(&mut object);
                    let text = Value::Object(object).to_canonical().unwrap();
                    *bytes = [&[VERSION], text.as_bytes()].concat();
                })
                .await;
                let codes = errors(&secrets).await.map(|error| error.unwrap().code);
                assert_eq!(codes, [codes::KEY_IDENTITY_UNREADABLE; 2], "edit {n}");
            }

            // The seed of another key, or none.
            for other in [Some(seed(6)), None] {
                let secrets = phone_with(&rotated()).await;
                successor(&rotated(), 5).store_as_next(&secrets).await.unwrap();
                match other {
                    Some(other) => put_seed(&secrets, Place::Second, &other).await.unwrap(),
                    None => secrets.delete(SECOND_SEED_NAME).await.unwrap(),
                }
                let error = OwnKey::read_next(&secrets).await.unwrap_err();
                assert_eq!(error.code, codes::KEY_IDENTITY_UNREADABLE);
                // The current one is as good as before.
                assert!(OwnKey::read(&secrets).await.unwrap().is_some());
                assert!(drop_next(&secrets, &public_key(5)).await.unwrap());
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
