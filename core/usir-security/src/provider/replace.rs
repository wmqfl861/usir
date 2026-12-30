// SPDX-License-Identifier: AGPL-3.0-only

//! Replacing the key of a key identity, which the user does when somebody
//! else may have it (`identity.md`, "更换密钥的做法"): the new key while they
//! make a backup of it, and handing it to the server (steps 1 to 3). What
//! comes after that is in `provider/renew.rs`.
//!
//! There is no way back once the server may have heard of the new key. So this
//! device notes it in the secure storage first ([`Next::submitted`]), where
//! nothing else that it loses takes it away, and sends the same statement again
//! until it knows for certain what became of it. Meanwhile it holds back
//! whatever the holder of the old key could read
//! ([`CryptoGateway::pause_for_key_rotation`]).
//!
//! [`Next::submitted`]: crate::own::Next::submitted
//! [`CryptoGateway::pause_for_key_rotation`]: usir_types::CryptoGateway::pause_for_key_rotation

use usir_types::crypto::RecoverySecret;
use usir_types::error_codes::{
    USIR_AUTH_KEY_CHAIN_FULL, USIR_AUTH_KEY_NOT_REGISTERED, USIR_AUTH_KEY_ROTATION_CONFLICT,
    USIR_AUTH_KEY_ROTATION_INVALID, USIR_AUTH_KEY_SUPERSEDED,
};
use usir_types::identity::{IdentityPublicKey, MnemonicLanguage};
use usir_types::server_api::KeyLogin;
use usir_types::{ErrorKind, Result, ServerApi, UsirError};

use super::renew::Renewal;
use super::{DeviceIdentity, Opener, SetUp, no_key_identity, rotation_under_way};
use crate::canonical_json::Value;
use crate::own::{self, Next, OwnKey, Public};
use crate::rotation_proof::rotation_proof;
use crate::seed::IdentitySeed;
use crate::signing::PublicKey;
use crate::stored_key::{StoredKey, codes as key_codes, key_identity_exists, why_refused};
use crate::{b64, contacts};

/// How far replacing the key of this device's key identity is
/// ([`DeviceIdentity::replacement`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replacement {
    /// No other key is to take its place, and nothing is left to do of an
    /// earlier time.
    None,
    /// A new key waits on this device, and no server has heard of it.
    Prepared {
        /// The user has shown that they have a backup of it.
        backed_up: bool,
    },
    /// The server may have the new key. This device goes on by itself
    /// ([`DeviceIdentity::set_up_with`]) until everything is made anew.
    UnderWay,
}

/// What this device is doing for a replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplacementStage {
    /// It tells the server.
    Submit,
    /// It makes the new encryption identity and publishes it.
    Identity,
    /// It fetches the keys of earlier messages, and backs them up again.
    Messages,
}

/// Is told every [`ReplacementStage`] when it begins, and perhaps more than
/// once.
pub type Stages<'a> = &'a (dyn Fn(ReplacementStage) + Send + Sync);

/// What the server says of a new key after an answer got lost.
enum Told {
    /// The account has it.
    Taken,
    /// It had it, and has another one by now, which this device does not have.
    TakenAndReplaced,
    /// The account never had it: somebody else has replaced the key.
    NotTaken,
}

impl DeviceIdentity {
    /// How far replacing the key of the logged-in key identity is; `None` for
    /// any other account, and when nobody can read the key here any more, which
    /// [`Self::standing`] says. Asks no server, and works while the phone is
    /// locked.
    pub async fn replacement(&self) -> Result<Replacement> {
        let public = match self.public().await {
            Err(error) if own::is_unusable(&error) => None,
            public => public?,
        };
        let Some(public) = public else {
            return Ok(Replacement::None);
        };
        if self.is_replacing(&public).await? {
            return Ok(Replacement::UnderWay);
        }
        Ok(match public.next {
            Some(Next { new, .. }) => Replacement::Prepared {
                backed_up: new.backed_up,
            },
            None => Replacement::None,
        })
    }

    /// Whether the server may have a new key of `public`, or has it and not
    /// everything is made anew yet.
    async fn is_replacing(&self, public: &Public) -> Result<bool> {
        let is_submitted = public.next.as_ref().is_some_and(|next| next.submitted);
        Ok(is_submitted || public.unfinished || self.replaced_and_goes_on(&public.own).await?)
    }

    /// Step 1: makes a new key for the logged-in key identity, which waits on
    /// this device until [`Self::replace_key`] or [`Self::discard_next_key`].
    /// The user makes a backup of it meanwhile, and is shown its words in
    /// `language`. Asks no server, and does not need the account's encryption
    /// identity: somebody may have put another one in its place.
    ///
    /// Fails with `NO_KEY_IDENTITY` for a regular account; with
    /// `KEY_IDENTITY_EXISTS` while another new key waits; with `Unavailable`
    /// [`KEY_ROTATION_UNDER_WAY`](usir_types::matrix::codes::KEY_ROTATION_UNDER_WAY)
    /// while one is being put in place; with [`USIR_AUTH_KEY_CHAIN_FULL`] when
    /// the key was replaced as often as that can be; and as [`StoredKey::read`]
    /// when this device cannot read the present key, which has to sign.
    pub async fn prepare_replacement(&self, language: MnemonicLanguage) -> Result<StoredKey> {
        self.own_session().await?;
        let _own = self.own.lock().await;
        let public = Public::read(&*self.secrets).await?.ok_or_else(no_key_identity)?;
        if self.is_replacing(&public).await? {
            return Err(rotation_under_way());
        }
        if public.next.is_some() {
            return Err(key_identity_exists());
        }
        let current = self.own_key().await?;
        let next = current.successor(IdentitySeed::generate(&*self.rng), language, self.clock.now())?;
        next.store_as_next(&*self.secrets).await?;
        Ok(StoredKey(next))
    }

    /// The key that is about to replace the one of the logged-in key identity,
    /// also once the server may have it; `None` when none is. It comes with the
    /// chain up to it, so that a key file of it can tell whose it is. Fails as
    /// [`StoredKey::read`] does.
    pub async fn next_key(&self) -> Result<Option<StoredKey>> {
        if self.public().await?.is_none() {
            return Ok(None);
        }
        Ok(OwnKey::read_next(&*self.secrets).await?.map(StoredKey))
    }

    /// The user has shown that they have a backup of the new key `key`. Fails
    /// with `NotFound` when that does not wait any more.
    pub async fn next_key_is_backed_up(&self, key: &IdentityPublicKey) -> Result<()> {
        let key = b64::decode_array(key.as_str()).ok_or_else(none_waits)?;
        match self.change_next(&key, |next| next.new.backed_up = true).await? {
            true => Ok(()),
            false => Err(none_waits()),
        }
    }

    /// Drops the new key that waits; its backups are good for nothing then.
    /// Does nothing when none does. Asks the server only when an earlier try to
    /// put it in place has left something there, and can be called again when
    /// that fails.
    ///
    /// Fails with `Unavailable`
    /// [`KEY_ROTATION_UNDER_WAY`](usir_types::matrix::codes::KEY_ROTATION_UNDER_WAY)
    /// once the server may have the key.
    pub async fn discard_next_key(&self) -> Result<()> {
        let Some(key) = self.next_to_discard().await? else {
            return Ok(());
        };
        if self.kept_renewal(&key).await?.is_none() {
            // A try that begins at this moment clears away what it writes.
            return self.drop_next(&key).await;
        }
        // Not under the hands of another try.
        let _one = self.setting_up.lock().await;
        if self.next_to_discard().await? == Some(key) && self.kept_renewal(&key).await?.is_some() {
            self.withdraw(&key).await?;
            self.forget_renewal().await?;
        }
        self.drop_next(&key).await
    }

    /// Drops the new key `key`, unless the server may have it.
    async fn drop_next(&self, key: &PublicKey) -> Result<()> {
        let _own = self.own.lock().await;
        let Some(public) = Public::read(&*self.secrets).await? else {
            return Ok(());
        };
        let is_submitted = public.next.is_some_and(|next| next.submitted);
        if is_submitted || public.own.chain.current_key() == *key {
            return Err(rotation_under_way());
        }
        own::drop_next(&*self.secrets, key).await.map(drop)
    }

    /// The new key that waits, unless the server may have it.
    async fn next_to_discard(&self) -> Result<Option<PublicKey>> {
        let Some(public) = self.public().await? else {
            return Ok(None);
        };
        match self.is_replacing(&public).await? {
            true => Err(rotation_under_way()),
            false => Ok(public.next.map(|next| next.chain.current_key())),
        }
    }

    /// Removes what is on the server for the new key `key`, which that does not
    /// have, and ends the pause.
    async fn withdraw(&self, key: &PublicKey) -> Result<()> {
        let next = match OwnKey::read_next(&*self.secrets).await {
            // Nobody can say which of the keys there it opens.
            Err(error) if own::is_unusable(&error) => None,
            next => next?.filter(|next| next.own.chain.current_key() == *key),
        };
        match next {
            Some(next) => self.crypto.abandon_key_rotation(&next.recovery()?).await,
            None => self.crypto.resume_after_key_rotation().await,
        }
    }

    /// Whether [`Self::replace_key`] has anything to do, and may. Fails as that
    /// does with `NotFound` and [`BACKUP_UNCHECKED`](key_codes::BACKUP_UNCHECKED).
    pub async fn may_replace_key(&self) -> Result<()> {
        match self.replacement().await? {
            Replacement::None => Err(none_waits()),
            Replacement::Prepared { backed_up: false } => Err(unchecked()),
            Replacement::Prepared { backed_up: true } | Replacement::UnderWay => Ok(()),
        }
    }

    /// Puts the new key that waits in the place of the present one, or goes on
    /// with that after it stopped (steps 2 to 5). `server` is that of the
    /// account, logged in as this device, and `stages` hears how far it is.
    ///
    /// The old key logs in no more once the server has taken the new one, and
    /// the account's other devices are logged out. Then this device makes
    /// everything anew that the old key opened: the encryption identity, the
    /// key backup and the record key. It goes on with that by itself after it
    /// stopped ([`Self::set_up_with`]), so an error here does not say that the
    /// key was not replaced; [`Self::replacement`] does. Can be dropped at any
    /// time. Answers what [`Self::set_up`] does.
    ///
    /// Fails with
    ///
    /// - `NotFound` when no new key waits and none is being put in place;
    /// - `Conflict` [`BACKUP_UNCHECKED`](key_codes::BACKUP_UNCHECKED) until the
    ///   user has a backup of it;
    /// - `Conflict` [`USIR_AUTH_KEY_ROTATION_CONFLICT`] when somebody else has
    ///   replaced the key before: the account is theirs. The new key still
    ///   waits, and so it does after the next two;
    /// - `Conflict` [`CLOCK_WRONG`](key_codes::CLOCK_WRONG) when the clock of
    ///   this phone is too far from the server's;
    /// - [`USIR_AUTH_KEY_ROTATION_INVALID`] and [`USIR_AUTH_KEY_CHAIN_FULL`],
    ///   which no key gets that this app has made;
    /// - [`USIR_AUTH_KEY_SUPERSEDED`] when the server took the key, and another
    ///   one after it that this device does not have.
    pub async fn replace_key(&self, server: &dyn ServerApi, stages: Stages<'_>) -> Result<SetUp> {
        let _one = self.setting_up.lock().await;
        self.own_session().await?;
        let public = self.public().await?.ok_or_else(no_key_identity)?;
        let mut opener = Opener::default();
        match &public.next {
            _ if self.is_replacing(&public).await? => {}
            None => return Err(none_waits()),
            Some(next) if !next.new.backed_up => return Err(unchecked()),
            Some(next) => {
                stages(ReplacementStage::Submit);
                opener = Opener::with(self.begin(next).await?);
            }
        }
        self.go_on_with(opener, server, stages).await
    }

    /// Step 2, and the first half of step 3: `next` can open secret storage and
    /// finds the way to the key backups there; this device holds back what the
    /// present key opens; and from then on `next` counts as submitted. Answers
    /// what opens secret storage with `next`.
    async fn begin(&self, next: &Next) -> Result<RecoverySecret> {
        let key = next.chain.current_key();
        let current = self.own_key().await?.recovery()?;
        let new = OwnKey::read_next(&*self.secrets).await?.ok_or_else(none_waits)?;
        let new = new.recovery()?;

        // First, so that dropping the key clears away what is there of it.
        let this = self.this_device()?.device_id;
        let kept = self.kept_renewal(&key).await?;
        let mut renewal = kept.unwrap_or_else(|| Renewal::of_a_new_key(&key, &this));
        renewal.goes_on_with(&this);
        self.keep_renewal(&renewal).await?;
        let chain = Value::Array(next.chain.statements().to_vec());
        let prepared = self.crypto.prepare_key_rotation(&current, &new, &chain).await?;
        if !prepared.dropped_backups.is_empty() || prepared.unreadable_backup.is_some() {
            renewal.lost = true;
            self.keep_renewal(&renewal).await?;
        }

        self.crypto.pause_for_key_rotation().await?;
        if !self.change_next(&key, |next| next.submitted = true).await? {
            // The user has dropped it meanwhile.
            self.crypto.abandon_key_rotation(&new).await?;
            self.forget_renewal().await?;
            return Err(none_waits());
        }
        Ok(new)
    }

    /// The second half of step 3: tells `server` of the new key, which it may
    /// know of already, and makes it the one of this device. From then on
    /// `opener`, which nobody has used for the old key, is for the new one.
    pub(super) async fn submit(&self, opener: &Opener, server: &dyn ServerApi) -> Result<()> {
        // A new login does not know that the last one was pausing.
        self.crypto.pause_for_key_rotation().await?;
        let next = StoredKey(OwnKey::read_next(&*self.secrets).await?.ok_or_else(none_waits)?);
        let key = next.0.own.chain.current_key();
        let statement = next.0.own.chain.statements().last().expect("the step to this key");

        let now = self.clock.now();
        let proof = rotation_proof(&next.0.seed.identity_key(), next.server_name(), statement, now)
            .map_err(|error| UsirError::internal(format!("no proof of the new key: {error}")))?;
        let told = match server.rotate_key(&proof.to_json()).await {
            Ok(()) => Told::Taken,
            // The server looks at the present key first, so it still is the one
            // from before: no earlier try has worked either.
            Err(error) if [USIR_AUTH_KEY_ROTATION_INVALID, USIR_AUTH_KEY_CHAIN_FULL].contains(&&*error.code) => {
                self.take_back(&key).await?;
                return Err(why_refused(error, server, now));
            }
            Err(error) if error.code == USIR_AUTH_KEY_ROTATION_CONFLICT => match self.ask_about(&next, server).await? {
                Told::NotTaken => {
                    self.take_back(&key).await?;
                    return Err(error);
                }
                told => told,
            },
            Err(error) => return Err(error),
        };

        if matches!(told, Told::TakenAndReplaced) {
            // First: stopped after the next step, this device would go on.
            let mut renewal = Renewal::of_a_new_key(&key, &self.this_device()?.device_id);
            renewal.is_replaced_again();
            self.keep_renewal(&renewal).await?;
        }
        {
            let mut known = self.own.lock().await;
            *known = None;
            own::accept_next(&*self.secrets, &key).await?;
        }
        // It opens nothing any more. When this fails it is nobody's all the
        // same, and goes once everything is anew.
        let _ = own::delete_replaced_seed(&*self.secrets).await;
        if matches!(told, Told::TakenAndReplaced) {
            return Err(superseded());
        }
        opener.is(next.0.recovery()?).await;
        Ok(())
    }

    /// Whether the account on `server` has the key `next` by now, which that
    /// has been told of before. It logs in with the key as far as that a login
    /// would work: then nothing happens to the account.
    async fn ask_about(&self, next: &StoredKey, server: &dyn ServerApi) -> Result<Told> {
        let challenge = server.key_challenge(None).await?.challenge;
        let now = self.clock.now();
        let login = KeyLogin {
            public_key: next.public_key(),
            user_id: None,
            signature: next.sign_login(&challenge, now)?,
            login_only: true,
            answer: None,
            invite_code: None,
        };
        match server.verify_key(&login).await {
            Ok(granted) if granted.user_id == *next.user_id() => Ok(Told::Taken),
            Ok(_) => Err(UsirError::internal("the server has the new key for another account")),
            Err(error) if error.code == USIR_AUTH_KEY_SUPERSEDED => Ok(Told::TakenAndReplaced),
            Err(error) if error.code == USIR_AUTH_KEY_NOT_REGISTERED => Ok(Told::NotTaken),
            Err(error) => Err(why_refused(error, server, now)),
        }
    }

    /// The server has not taken the new key `key` and will not: the present one
    /// stays, and the new one waits as before.
    async fn take_back(&self, key: &PublicKey) -> Result<()> {
        self.change_next(key, |next| next.submitted = false).await?;
        // What stays on the server when this fails goes with the key, or with
        // the next try.
        match self.withdraw(key).await {
            Err(_) => self.crypto.resume_after_key_rotation().await,
            withdrawn => withdrawn,
        }
    }

    /// Changes what this device knows of the new key `key`; `false` when that
    /// does not wait any more.
    async fn change_next(&self, key: &PublicKey, change: impl FnOnce(&mut Next) + Send) -> Result<bool> {
        let _own = self.own.lock().await;
        own::change_next(&*self.secrets, key, change).await
    }

    /// The public part of this device's key identity as it is stored now, when
    /// that is the logged-in account.
    pub(super) async fn public(&self) -> Result<Option<Public>> {
        let user = self.session_user()?;
        if contacts::root_id(&user).is_none() {
            return Ok(None);
        }
        let public = Public::read(&*self.secrets).await?;
        Ok(public.filter(|public| public.own.user_id == user))
    }
}

/// No new key waits to replace the present one.
fn none_waits() -> UsirError {
    UsirError::not_found("no new key waits to replace the present one")
}

/// The user could lose the account with the new key.
fn unchecked() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        key_codes::BACKUP_UNCHECKED,
        "the user has not shown yet that they have a backup of the new key",
    )
}

/// The account has another key than this device by now.
pub(super) fn superseded() -> UsirError {
    UsirError::new(
        ErrorKind::Unauthorized,
        USIR_AUTH_KEY_SUPERSEDED,
        "the new key was replaced as well",
    )
}
