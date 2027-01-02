// SPDX-License-Identifier: AGPL-3.0-only

//! Starting over with a new cross-signing identity, when nothing brings the
//! old one back or somebody else may have it (`identity.md`, "重新设置加密的
//! 做法").
//!
//! Whoever has the old private keys, the old key backup key or the old
//! recovery key or password gets nothing of what is new. The steps are in an
//! order that keeps it so wherever they stop, and this device goes on with
//! them by itself ([`DeviceIdentity::set_up`]) once the server has taken the
//! new identity.

use std::fmt;

use serde::{Deserialize, Serialize};
use usir_types::crypto::{CrossSigningReset, ReauthCredential, RecoverySecret, RecoveryState};
use usir_types::identity::IdentityProvider as _;
use usir_types::matrix::codes as matrix_codes;
use usir_types::{DeviceId, ErrorKind, MasterKey, Result, UsirError};

use super::{DeviceIdentity, MODULE, lock};
use crate::contacts;

/// The record of a reset that is not finished ([`Reset`]).
const RESET_RECORD: &str = "reset";

/// How far [`DeviceIdentity::start_reset`] got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResetStarted {
    /// The account has its new identity, and all that goes with it.
    Done,
    /// The server first wants to know that the account is the user's. Nothing
    /// has changed until [`DeviceIdentity::finish_reset`].
    NeedsReauth(PendingReset),
}

/// A reset that waits for the second verification of the user.
#[derive(Clone, PartialEq, Eq)]
pub struct PendingReset {
    /// The Matrix UIA session that the verification is for.
    pub uia_session: String,
    new: NewIdentity,
}

impl fmt::Debug for PendingReset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingReset").finish_non_exhaustive()
    }
}

/// The new identity, as this device knows it until the app stops.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct NewIdentity {
    master_key: MasterKey,
    /// What opens the secret storage that comes with it. `None` for a key
    /// identity: its seed does.
    recovery: Option<Opens>,
}

/// What opens the secret storage of a regular account.
#[derive(Clone, PartialEq, Eq)]
enum Opens {
    /// The user has it, and it is to bring the identity back.
    Users(RecoverySecret),
    /// Nobody has it. The app was closed before what the user gave was in
    /// use, and they are asked for it again.
    MadeUp(RecoverySecret),
}

/// A reset that is not finished, as far as a restart has to know of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Reset {
    device: String,
    /// The master key of the new identity. Written before the server hears of
    /// it, so that this device knows later that the identity is its own.
    master_key: MasterKey,
    /// The server has heard that the user was verified for it. So it may have
    /// taken the identity, whatever this device knows of that.
    #[serde(default)]
    may_be_taken: bool,
    /// The new key backup is there.
    has_key_backup: bool,
}

impl DeviceIdentity {
    /// Starts over with a new cross-signing identity for the logged-in
    /// account, with a new key backup and a new record key. Contacts see that
    /// it is another one. Needs nothing of the old one, so it also helps a
    /// device that does not hold it. The messages from before stay readable
    /// where this device has the key of the key backup, or the seed of a key
    /// identity opens it in secret storage.
    ///
    /// `secret` is what recovers a regular account from then on, a recovery
    /// key or else a password: the one from before would bring back the old
    /// identity. For a key identity, whose seed opens the new one as well, it
    /// is `None`.
    ///
    /// Nothing changes until the server takes the new identity. When it stops
    /// after that, [`Self::set_up`] does the rest, or another call of this one,
    /// which then answers [`ResetStarted::Done`]. If the app was closed
    /// meanwhile, `secret` is gone, and the account counts as one that
    /// nothing recovers ([`Recovery::Missing`]), which the user hears of at
    /// once.
    ///
    /// Fails with `InvalidInput` for a regular account without `secret` and
    /// for a key identity with one, with
    /// [`PASSWORD_WEAK`](crate::backup::codes::PASSWORD_WEAK) for a password
    /// that will not do, and with [`RECOVERY_SECRET_REUSED`] when `secret`
    /// opens what is there now, or this device remembers it from earlier
    /// ([`Self::set_recovery`]); as [`recovery_secret`] does when this device
    /// cannot read the seed of the key identity; with `Unsupported` for a key
    /// identity that has replaced its key, which comes with a new identity,
    /// and for one whose key somebody else has, as that opens the new identity
    /// too; with `Unavailable` [`KEY_ROTATION_UNDER_WAY`] while a key rotation
    /// pauses this device; and with `Conflict` [`NOT_SYNCED`] while this
    /// device has not completed a sync and there are messages to bring along.
    ///
    /// [`Recovery::Missing`]: super::Recovery::Missing
    /// [`RECOVERY_SECRET_REUSED`]: usir_types::identity::codes::RECOVERY_SECRET_REUSED
    /// [`recovery_secret`]: usir_types::IdentityProvider::recovery_secret
    /// [`KEY_ROTATION_UNDER_WAY`]: matrix_codes::KEY_ROTATION_UNDER_WAY
    /// [`NOT_SYNCED`]: matrix_codes::NOT_SYNCED
    pub async fn start_reset(&self, secret: Option<&str>) -> Result<ResetStarted> {
        let _set_up = self.setting_up.lock().await;
        let _recovery = self.recovering.lock().await;
        self.check_not_rotating()?;
        let secret = match contacts::root_id(&self.session_user()?) {
            Some(_) => {
                self.check_seed_is_good(secret).await?;
                None
            }
            None => {
                let secret = secret.ok_or_else(|| UsirError::invalid_input("nothing to recover the account with"))?;
                Some(self.new_secret(secret)?)
            }
        };
        if let Some(reset) = self.taken_reset().await? {
            // Not another one: the user has seen this one fail half-way, and
            // what it has made so far may open with `secret` already.
            if let Some(secret) = secret {
                self.check_not_replaced(&secret).await?;
                self.know(NewIdentity::with(&reset.master_key, Some(Opens::Users(secret))));
            }
            self.complete(reset).await?;
            return Ok(ResetStarted::Done);
        }
        if let Some(secret) = &secret {
            self.check_is_new(secret).await?;
        }
        self.fetch_last_room_keys().await?;

        let reset = Reset {
            device: self.this_device()?.device_id.to_string(),
            master_key: self.crypto.start_cross_signing_reset().await?,
            may_be_taken: false,
            has_key_backup: false,
        };
        self.keep_reset(&reset).await?;
        let new = NewIdentity::with(&reset.master_key, secret.map(Opens::Users));
        // The answer may get lost although the server takes it.
        self.know(new.clone());
        match self.crypto.submit_cross_signing_reset().await? {
            CrossSigningReset::Done => {
                self.complete(reset).await?;
                Ok(ResetStarted::Done)
            }
            CrossSigningReset::NeedsReauth { uia_session } => {
                // Only whoever goes on with it has the secret meanwhile.
                self.forget_new();
                Ok(ResetStarted::NeedsReauth(PendingReset { uia_session, new }))
            }
        }
    }

    /// Goes on with `reset`, now that `credential` says that the user was
    /// verified for its session. After an error it can be called again with
    /// the same one, unless that is `Forbidden`
    /// [`REAUTH_REFUSED`](matrix_codes::REAUTH_REFUSED): then the user is to be
    /// verified for the same session once more. Fails with `Conflict`
    /// [`CROSS_SIGNING_RESET_NOT_STARTED`](matrix_codes::CROSS_SIGNING_RESET_NOT_STARTED)
    /// when another one has started since, or the app lost it.
    pub async fn finish_reset(&self, reset: &PendingReset, credential: &ReauthCredential) -> Result<()> {
        let _set_up = self.setting_up.lock().await;
        let _recovery = self.recovering.lock().await;
        let new = &reset.new;
        let kept = self.kept_reset().await?;
        let is_held = self.crypto.held_master_key().await?.as_ref() == Some(&new.master_key);
        if is_held && kept.is_none() {
            // This device has finished it by itself, and may not have known
            // what the user gave.
            return match &new.recovery {
                Some(Opens::Users(secret)) if self.lacks_recovery().await? => {
                    self.replace_recovery(secret).await.map(drop)
                }
                _ => Ok(()),
            };
        }
        let kept = kept.filter(|kept| kept.master_key == new.master_key);
        let mut kept = kept.ok_or_else(|| {
            let message = "another reset has taken the place of this one";
            UsirError::new(
                ErrorKind::Conflict,
                matrix_codes::CROSS_SIGNING_RESET_NOT_STARTED,
                message,
            )
        })?;
        self.know(new.clone());
        if !is_held {
            kept.may_be_taken = true;
            self.keep_reset(&kept).await?;
            self.crypto.finish_cross_signing_reset(credential).await?;
        }
        self.complete(kept).await
    }

    /// Whether the account has the new identity of a reset on this device,
    /// which has not finished that. What is sent meanwhile may still open with
    /// the old key backup, for as long as the server gives no new one. Also
    /// when another identity is there than before and this device has yet to
    /// find out whether it is that one. Asks no server.
    pub async fn is_half_reset(&self) -> Result<bool> {
        let Some(reset) = self.kept_reset().await? else {
            return Ok(false);
        };
        Ok(match self.crypto.held_master_key().await? {
            Some(held) => held == reset.master_key,
            None => reset.may_be_taken,
        })
    }

    /// Finishes a reset that stopped after the server had taken the new
    /// identity. Asks no server when there is none.
    pub(super) async fn go_on_with_reset(&self) -> Result<()> {
        if self.kept_reset().await?.is_none() {
            return Ok(());
        }
        let _one = self.recovering.lock().await;
        match self.taken_reset().await? {
            Some(reset) => self.complete(reset).await,
            None => self.was_not_taken().await,
        }
    }

    /// The server has said that the account has another identity than the new
    /// one of the reset on this device. So when this device does not hold that,
    /// now or later, somebody else may have done it, and the user hears so
    /// ([`Concern::IdentityReplaced`](crate::standing::Concern::IdentityReplaced)).
    async fn was_not_taken(&self) -> Result<()> {
        match self.kept_reset().await? {
            Some(mut reset) if reset.may_be_taken => {
                reset.may_be_taken = false;
                self.keep_reset(&reset).await
            }
            _ => Ok(()),
        }
    }

    /// Finishes a reset that the phone before this one has left unfinished
    /// ([`Self::left_reset`]). `false` when there is none.
    pub(super) async fn go_on_with_left_reset(&self) -> Result<bool> {
        let _one = self.recovering.lock().await;
        match self.left_reset().await? {
            Some(reset) => self.complete(reset).await.map(|()| true),
            None => Ok(false),
        }
    }

    /// Has this device go on with the reset that this phone had begun as the
    /// device `before`, and not finished, now that this one holds the new
    /// identity as well.
    pub(super) async fn go_on_with_reset_of(&self, before: &DeviceId) -> Result<()> {
        let reset = self.noted_reset().await?;
        let Some(reset) = reset.filter(|reset| reset.device == before.as_str()) else {
            return Ok(());
        };
        if self.crypto.held_master_key().await?.as_ref() != Some(&reset.master_key) {
            return Ok(());
        }
        let device = self.this_device()?.device_id.to_string();
        self.keep_reset(&Reset { device, ..reset }).await
    }

    /// The reset that another phone has begun and not finished, for this one to
    /// do it from now on: what is noted in the account
    /// ([`Self::note_recovery`]) is of another identity than the one that this
    /// device got from that phone. The default key, the key backup and the
    /// record key may be from before the reset then.
    async fn left_reset(&self) -> Result<Option<Reset>> {
        let noted = self.recovery_note().await?.map(|note| note.master_key);
        let held = self.crypto.held_master_key().await?;
        let Some(master_key) = held.filter(|held| noted.is_some_and(|noted| noted != *held)) else {
            return Ok(None);
        };
        // The account may have yet another one by now.
        let shown = self.crypto.own_cross_signing().await?;
        if !shown.has_private_keys || shown.master_key.as_ref() != Some(&master_key) {
            return Ok(None);
        }
        // Its key backup is about to go.
        self.fetch_last_room_keys().await?;
        let reset = Reset {
            device: self.this_device()?.device_id.to_string(),
            master_key,
            may_be_taken: true,
            has_key_backup: false,
        };
        self.keep_reset(&reset).await?;
        Ok(Some(reset))
    }

    /// Has `secret` recover the new identity of an unfinished reset, and
    /// finishes that. `false` when there is none.
    pub(super) async fn finish_reset_with(&self, secret: &RecoverySecret) -> Result<bool> {
        let reset = match self.taken_reset().await? {
            None => self.left_reset().await?,
            reset => reset,
        };
        let Some(reset) = reset else {
            return Ok(false);
        };
        let recovery = Some(Opens::Users(secret.clone()));
        self.know(NewIdentity::with(&reset.master_key, recovery));
        self.complete(reset).await?;
        Ok(true)
    }

    /// The reset that is to be finished: the server has taken its new
    /// identity, and this device holds that. One that never got so far, or
    /// whose identity the account has replaced since, is none.
    pub(super) async fn taken_reset(&self) -> Result<Option<Reset>> {
        match self.kept_reset().await? {
            Some(reset) if self.has_taken(&reset.master_key).await? => Ok(Some(reset)),
            _ => Ok(None),
        }
    }

    /// Whether the server has taken the new identity `master_key` of a reset
    /// that this device has started, and this device holds it.
    pub(super) async fn has_taken(&self, master_key: &MasterKey) -> Result<bool> {
        let shown = self.crypto.own_cross_signing().await?;
        if shown.master_key.as_ref() != Some(master_key) {
            return Ok(false);
        }
        if !shown.has_private_keys {
            // Its answer got lost, perhaps because the app was closed. The
            // server says again that these are the keys.
            match self.crypto.submit_cross_signing_reset().await {
                Err(error) if error.code == matrix_codes::CROSS_SIGNING_RESET_NOT_STARTED => {}
                submitted => drop(submitted?),
            }
        }
        // Not by what the server shows: it can show any master key.
        Ok(self.crypto.held_master_key().await?.as_ref() == Some(master_key))
    }

    /// Does what is left to do for the new identity of `reset`, which this
    /// device holds. Every step can be repeated.
    ///
    /// The old backup key is never put where `secret` opens it, the new one
    /// and the new record key are made only now that this device trusts no
    /// device of the old identity any more, and what leads to the old
    /// identity goes last.
    async fn complete(&self, mut reset: Reset) -> Result<()> {
        let (secret, is_known) = self.opens_new(&reset).await?;
        let is_regular = contacts::root_id(&self.session_user()?).is_none();
        if is_regular {
            // Whatever the server has is from before.
            self.keep_that_recovery_is_gone().await?;
        }
        let key = RecoverySecret::Key(self.crypto.create_default_recovery_key(&secret).await?);
        if is_known && is_regular {
            // Before anything of the new identity is under it.
            self.remember_used(&secret).await?;
        }
        if is_known {
            // First of all, in case the phone is lost now.
            self.crypto.store_cross_signing_keys(&key, &reset.master_key).await?;
        }
        let had_key_backup = reset.has_key_backup;
        if !had_key_backup {
            self.crypto.reset_key_backup(&key).await?;
            reset.has_key_backup = true;
            self.keep_reset(&reset).await?;
        }
        self.put_record_key_under(&key).await?;
        if is_known {
            // The old private keys go last: they tell what the user must not
            // take again (`check_not_replaced`). So they stay while nobody
            // has `secret`, which then lacks the new ones and does not count
            // as a way back. Another app of the user may have removed the key
            // from above by now: this then makes one that has to open with
            // `secret` as well.
            let key = RecoverySecret::Key(self.crypto.enable_recovery(&secret).await?);
            if had_key_backup && self.crypto.recovery_state().await? == RecoveryState::WithoutKeyBackup {
                // It is not the present one any more.
                self.crypto.reset_key_backup(&key).await?;
            }
            if is_regular {
                self.hand_on_storage_keys(&key).await?;
            }
        }

        // When this phone does not get here, the next one goes by what it was.
        self.note_recovery(is_known).await?;
        self.write_record(RESET_RECORD.to_owned(), None).await?;
        self.forget_new();
        if is_regular && is_known {
            self.keep_that_it_recovers(&secret).await?;
        }
        self.note_new_storage().await
    }

    /// What opens the secret storage of the new identity of `reset`, and
    /// whether the user can recover the account with it.
    async fn opens_new(&self, reset: &Reset) -> Result<(RecoverySecret, bool)> {
        if contacts::root_id(&self.session_user()?).is_some() {
            return Ok((self.recovery_secret().await?, true));
        }
        let known = lock(&self.resetting).clone();
        let known = known.filter(|new| new.master_key == reset.master_key);
        let recovery = match known.and_then(|new| new.recovery) {
            Some(recovery) => recovery,
            None => {
                let made = Opens::MadeUp(RecoverySecret::Key(self.crypto.generate_recovery_key()?));
                self.know(NewIdentity::with(&reset.master_key, Some(made.clone())));
                made
            }
        };
        Ok(match recovery {
            Opens::Users(secret) => (secret, true),
            Opens::MadeUp(secret) => (secret, false),
        })
    }

    /// Fails unless the seed of this key identity, for which `secret` is to be
    /// `None`, can be read and is good for a new identity.
    async fn check_seed_is_good(&self, secret: Option<&str>) -> Result<()> {
        if secret.is_some() {
            return Err(UsirError::invalid_input("a key identity recovers with its own key"));
        }
        let own = self.own_session().await?;
        if own.is_rotated() {
            return Err(UsirError::unsupported("a reset outside the replacement of the key"));
        }
        if self.notes().await?.is_leaked(&own.chain.current_key()) {
            return Err(UsirError::unsupported("a new identity under a key that others have"));
        }
        self.recovery_secret().await.map(drop)
    }

    /// What this device has kept for itself.
    async fn kept_reset(&self) -> Result<Option<Reset>> {
        let device = self.this_device()?.device_id;
        Ok(self.noted_reset().await?.filter(|kept| kept.device == device.as_str()))
    }

    /// What this phone has kept, whichever of its devices it was then.
    async fn noted_reset(&self) -> Result<Option<Reset>> {
        let kept = self.archive.record(MODULE, RESET_RECORD).await?;
        Ok(kept.and_then(|kept| serde_json::from_slice(&kept).ok()))
    }

    async fn keep_reset(&self, reset: &Reset) -> Result<()> {
        let value = serde_json::to_vec(reset).expect("a reset is JSON");
        self.write_record(RESET_RECORD.to_owned(), Some(value)).await
    }

    fn know(&self, new: NewIdentity) {
        *lock(&self.resetting) = Some(new);
    }

    fn forget_new(&self) {
        *lock(&self.resetting) = None;
    }
}

impl NewIdentity {
    fn with(master_key: &MasterKey, recovery: Option<Opens>) -> Self {
        Self {
            master_key: master_key.clone(),
            recovery,
        }
    }
}
