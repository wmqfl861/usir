// SPDX-License-Identifier: AGPL-3.0-only

//! What this device does on its own once the account is logged in
//! (`identity.md`, "登录之后手机自己做的事"): the cross-signing identity of a new
//! account; and for a key identity, whose seed opens secret storage, all that
//! its backup has to bring back, and the declaration.

use serde::{Deserialize, Serialize};
use usir_types::archive::codes as archive_codes;
use usir_types::crypto::{RecoveryOutcome, RecoverySecret, RecoveryState};
use usir_types::identity::{IdentityProvider as _, OwnDeclaration, codes};
use usir_types::matrix::codes as matrix_codes;
use usir_types::{ErrorKind, MasterKey, Result, Timestamp, UsirError};

use super::record_key::{Owner, not_held};
use super::{DeviceIdentity, Opener, is_not_readable, master_key_bytes, rotation_under_way};
use crate::declaration::DAY_MS;
use crate::own::Own;
use crate::{b64, contacts};

/// The record of what was done already ([`Done`]).
const SET_UP_RECORD: &str = "set_up";

/// How far this device is with the encryption of its account
/// ([`DeviceIdentity::set_up`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetUp {
    /// It holds the account's cross-signing identity, and what it can do
    /// without the user is done.
    Ready,
    /// The account has an identity that this device does not hold, and only
    /// the user can say what comes next: they bring the keys, or start over.
    NotHeld,
    /// This key identity replaced its key before, and secret storage does not
    /// show an identity made since then, or somebody with a replaced key holds
    /// the private keys of the present one: the replacement goes on from step
    /// 4 (`identity.md`, "更换密钥的做法"), without asking
    /// ([`DeviceIdentity::set_up_with`]).
    NotReset,
}

/// What was done already, so that a start does not do it again. It counts for
/// the device and the keys of the account that it was done with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Done {
    device: String,
    /// [`Owner::keys`], in base64url.
    keys: String,
    /// When everything was last seen in secret storage.
    stored: Option<i64>,
    /// The room keys of the key backup were fetched.
    room_keys: bool,
    /// Whatever a replacement of the key had left to do was looked for, and is
    /// done, unless only a later version of the app can do it.
    #[serde(default)]
    rotation: bool,
}

impl Done {
    /// Whether secret storage was looked at within a day before `now`.
    fn is_stored(&self, now: Timestamp) -> bool {
        let since = self.stored.map(|stored| now.as_millis() - stored);
        since.is_some_and(|since| (0..DAY_MS).contains(&since))
    }
}

impl DeviceIdentity {
    /// Does what this device can do for the encryption of the logged-in
    /// account without the user, and answers how far that is:
    ///
    /// - A new identity that the user has started over with is finished
    ///   ([`Self::start_reset`]).
    /// - An account without a cross-signing identity gets one.
    /// - The device of a key identity takes the account's identity from
    ///   secret storage, which its seed opens. It makes sure that everything
    ///   is there which the 12 words or the key file have to bring back on
    ///   another phone: the private keys, the key of the key backup and the
    ///   record key, each made when it is missing. Then it compares the
    ///   declaration in the profile with its own and publishes it.
    /// - The device fetches the room keys of the key backup.
    ///
    /// For a regular account only the user has what opens secret storage.
    /// Once they gave it, this fetches the room keys.
    ///
    /// Call it after the first sync of every start, once a day while the app
    /// runs, and after the user changed something about the account's keys;
    /// again after an error when [`UsirError::is_retryable`] says so. It goes
    /// on where it stopped and does nothing twice, so it can be dropped at
    /// any time. The room keys of a long history take minutes, everything
    /// before them seconds.
    ///
    /// A step that fails does not keep the others from being done; the first
    /// error is the answer. On a locked phone, which does not read the seed,
    /// that is `Unavailable`
    /// [`LOCKED`](usir_types::secret_store::codes::LOCKED) once a step needs
    /// it: call it again as soon as the user is back. Fails with `Unavailable`
    /// [`KEY_ROTATION_UNDER_WAY`](matrix_codes::KEY_ROTATION_UNDER_WAY) while
    /// a key rotation pauses this device, and does nothing on a phone that
    /// does not have the key identity of the account.
    pub async fn set_up(&self) -> Result<SetUp> {
        let _one = self.setting_up.lock().await;
        self.set_up_once(&Opener::default()).await
    }

    /// [`Self::set_up`] once it is its turn. `opener` is for the present key.
    pub(super) async fn set_up_once(&self, opener: &Opener) -> Result<SetUp> {
        self.check_not_rotating()?;
        // What follows is for the new identity then, and would mix the two.
        self.go_on_with_reset().await?;
        let own = match contacts::root_id(&self.session_user()?) {
            Some(_) => Some(self.own_session().await?),
            None => None,
        };
        let mut recovered = match self.hold_identity(own.as_deref(), opener).await? {
            Holding::Before => None,
            Holding::Recovered(outcome) => Some(outcome),
            Holding::Not(set_up) => {
                if own.is_some() {
                    // What somebody else signed is noted all the same. What
                    // cannot be asked now is asked the next time.
                    let _ = self.check_own(opener).await;
                }
                return Ok(set_up);
            }
        };
        // The server may have shown another identity by now.
        let Some(owner) = self.account().await?.owner() else {
            return Ok(SetUp::NotHeld);
        };
        let mut done = self.done(&owner).await?;
        // The first time with this identity. Replacing the key makes another one
        // too, and has steps of its own for that.
        let is_rotated = own.as_deref().is_some_and(Own::is_rotated);
        if !is_rotated && !done.room_keys && self.go_on_with_left_reset().await? {
            // What was there before that says nothing any more.
            (done, recovered) = (self.done(&owner).await?, None);
        }
        let mut set_up = Ok(SetUp::Ready);
        if let Some(own) = &own {
            set_up = match self.check_own(opener).await {
                Ok(OwnDeclaration::NotReset) => return Ok(SetUp::NotReset),
                Ok(OwnDeclaration::NotHeld | OwnDeclaration::NoCrossSigning) => return Ok(SetUp::NotHeld),
                Ok(OwnDeclaration::Foreign { names_master_key: true }) => Ok(SetUp::NotReset),
                Ok(found) => self.declare(own, found, recovered, &mut done, opener).await,
                // Nobody knows whose it is, so nothing is written.
                Err(error) => Err(error),
            };
        }
        let fetched = self.fetch_room_keys(&mut done).await;
        let finished = match &own {
            Some(own) if set_up == Ok(SetUp::Ready) => self.finish_rotation(own, &mut done, opener).await,
            _ => Ok(()),
        };
        set_up.and_then(|set_up| fetched.and(finished).map(|()| set_up))
    }

    /// Fails while a key rotation pauses this device.
    pub(super) fn check_not_rotating(&self) -> Result<()> {
        match self.crypto.paused_for_key_rotation()? {
            true => Err(rotation_under_way()),
            false => Ok(()),
        }
    }

    /// Makes sure that the backup of the key identity `own` brings back
    /// everything, and that contacts see its declaration, of which the check
    /// has just found `found`.
    async fn declare(
        &self,
        own: &Own,
        found: OwnDeclaration,
        recovered: Option<RecoveryOutcome>,
        done: &mut Done,
        opener: &Opener,
    ) -> Result<SetUp> {
        // Whoever rotated the current key holds the seed too, so nothing new
        // goes where that leads.
        let filled = match self.notes().await?.is_leaked(&own.chain.current_key()) {
            true => Ok(()),
            false => self.fill_secret_storage(own, recovered, done, opener).await,
        };
        if found != OwnDeclaration::Published {
            match self.publish_unless_suspended(opener).await {
                // What somebody else signed was said first.
                Err(error) if error.code == codes::CROSS_SIGNING_NOT_RESET => return Ok(SetUp::NotReset),
                Err(error) if error.code == codes::CROSS_SIGNING_NOT_HELD => return Ok(SetUp::NotHeld),
                published => published?,
            }
        }
        filled.map(|()| SetUp::Ready)
    }

    /// Makes sure that this device holds the account's cross-signing identity,
    /// where that needs nobody else. `own` is its key identity.
    async fn hold_identity(&self, own: Option<&Own>, opener: &Opener) -> Result<Holding> {
        let is_rotated = own.is_some_and(Own::is_rotated);
        // A phone in use has held one: it does not make another because the
        // server hides that one, and the user hears of it.
        let is_in_use = is_rotated && self.crypto.last_held_master_key().await?.is_some();
        let missing = match is_rotated && !is_in_use {
            true => Holding::Not(SetUp::NotReset),
            false => Holding::Not(SetUp::NotHeld),
        };
        let mut shown = self.crypto.own_cross_signing().await?;
        let is_new = shown.master_key.is_none();
        // Only a device that holds the identity fills secret storage. A server
        // that shows no identity to go with it is wrong, and a new one could
        // not be taken back. A rotated key has steps of its own for that.
        if is_new && (is_rotated || self.crypto.recovery_state().await? != RecoveryState::Disabled) {
            return Ok(missing);
        }
        if is_new && own.is_some() {
            // What the seed brings back has to get there right after, so none
            // is made while nobody can read it.
            self.own_key().await?;
        }
        if is_new || shown.has_private_keys && !shown.device_signed {
            self.crypto.bootstrap_cross_signing().await?;
            shown = self.crypto.own_cross_signing().await?;
        }
        if shown.has_private_keys {
            return Ok(Holding::Before);
        }
        if own.is_none() || self.held_another_than(shown.master_key.as_ref()).await? {
            return Ok(Holding::Not(SetUp::NotHeld));
        }
        let recovery = self.opened_with(opener).await?;
        // One that does not open may do so the next moment.
        for _ in 0..2 {
            if let Some(outcome) = self.recover(&recovery).await? {
                return Ok(Holding::Recovered(outcome));
            }
        }
        Ok(missing)
    }

    /// Whether this device held another identity of the account than `shown`,
    /// which the server shows. A key identity's device takes none back then:
    /// the user may have reset it on another phone, and the server may have
    /// brought back the one from before a reset, whose keys are under the same
    /// seed.
    pub(super) async fn held_another_than(&self, shown: Option<&MasterKey>) -> Result<bool> {
        let last = self.crypto.last_held_master_key().await?;
        Ok(last.is_some() && last.as_ref() != shown)
    }

    /// What this device takes from secret storage with `recovery`; `None`
    /// when that does not open what the account needs.
    pub(super) async fn recover(&self, recovery: &RecoverySecret) -> Result<Option<RecoveryOutcome>> {
        match self.crypto.recover(recovery).await {
            Err(error) if is_not_readable(&error) => Ok(None),
            outcome => outcome.map(Some),
        }
    }

    /// Makes sure once a day that the key which the seed opens in secret
    /// storage has all that the backup of the key identity `own` brings back.
    /// `recovered` is what was there just now.
    async fn fill_secret_storage(
        &self,
        own: &Own,
        recovered: Option<RecoveryOutcome>,
        done: &mut Done,
        opener: &Opener,
    ) -> Result<()> {
        let now = self.clock.now();
        if recovered.is_none() && done.is_stored(now) {
            return Ok(());
        }
        let recovery = self.opened_with(opener).await?;
        let mut there = match recovered {
            Some(outcome) => Some(outcome),
            None => self.recover(&recovery).await?,
        };
        // An earlier run may have stopped before its key became the default
        // one, or before it stored the key of a new backup, which this device
        // has. Not after a rotation: nothing from before it may get there, and
        // this device does not know since when it has what it holds.
        if !own.is_rotated() && (there.is_none() || self.crypto.recovery_state().await? != RecoveryState::Enabled) {
            self.crypto.enable_recovery(&recovery).await?;
            there = Some(self.crypto.recover(&recovery).await?);
        }
        let Some(outcome) = there else {
            return Ok(());
        };
        if outcome == RecoveryOutcome::WithoutKeyBackup {
            self.replace_key_backup(&recovery).await?;
        }
        self.make_record_key(&recovery).await?;
        self.store_chain(own, &recovery).await?;
        if done.stored.is_none() && !own.is_rotated() {
            self.note_recovery(true).await?;
        }
        done.stored = Some(now.as_millis());
        self.keep_done(done).await
    }

    /// Looks once whether another phone has replaced the key of `own` and
    /// stopped before the end, and does the rest. Again at every start while
    /// only a later version of the app can.
    async fn finish_rotation(&self, own: &Own, done: &mut Done, opener: &Opener) -> Result<()> {
        if !own.is_rotated() || done.rotation && !self.news().await?.needs_update {
            return Ok(());
        }
        if self.notes().await?.is_leaked(&own.chain.current_key()) {
            return Ok(());
        }
        let recovery = self.opened_with(opener).await?;
        self.finish_rotation_of_another(&recovery).await?;
        done.rotation = true;
        self.keep_done(done).await
    }

    /// Whether this device has done that within a day, for the identity that it
    /// holds: then it has all that secret storage has for it.
    pub(super) async fn has_filled_secret_storage(&self) -> Result<bool> {
        let Some(owner) = self.account().await?.owner() else {
            return Ok(false);
        };
        Ok(self.done(&owner).await?.is_stored(self.clock.now()))
    }

    /// Fetches the room keys of the key backup, once.
    async fn fetch_room_keys(&self, done: &mut Done) -> Result<()> {
        if done.room_keys {
            return Ok(());
        }
        match self.crypto.restore_room_keys_from_backup().await {
            // The user has not brought the key of the backup yet.
            Err(error) if error.code == matrix_codes::BACKUP_KEY_MISSING => return Ok(()),
            // There is no backup, so none that another device filled.
            Err(error) if error.kind == ErrorKind::NotFound => {}
            fetched => drop(fetched?),
        }
        done.room_keys = true;
        self.keep_done(done).await
    }

    /// Fetches the room keys of the key backup, unless this device has them:
    /// another one is about to take its place. Answers whether it has them now,
    /// and fails only when that may work later.
    pub(super) async fn fetch_last_room_keys(&self) -> Result<bool> {
        // The identity that this device held last, whichever the server shows.
        let last = self.crypto.last_held_master_key().await?;
        if let Some(last) = last.as_ref().and_then(master_key_bytes) {
            let owner = self.account().await?.owner_with(last);
            if self.done(&owner).await?.room_keys {
                return Ok(true);
            }
        }
        let fetched = self.crypto.restore_room_keys_from_backup().await;
        let is_locked = fetched
            .as_ref()
            .is_err_and(|error| error.code == matrix_codes::BACKUP_KEY_MISSING);
        if is_locked && contacts::root_id(&self.session_user()?).is_some() {
            // The seed opens it all the same: this device has not got so far as
            // to take the key, or that goes with an identity which is not the
            // account's any more.
            let seed = self.recovery_secret().await?;
            return self.fetch_room_keys_with(&seed).await;
        }
        unless_gone(fetched)
    }

    /// Starts a new key backup, whose key `recovery` opens, as it opens none of
    /// the present one. What it does open may be the key of one before that: a
    /// phone has started the present one and stopped before it had put its key
    /// there, or another app of the user keeps that to itself. So whatever is
    /// in the one before is fetched first. Answers whether there was one.
    pub(super) async fn replace_key_backup(&self, recovery: &RecoverySecret) -> Result<bool> {
        let is_fetched = self.fetch_room_keys_with(recovery).await?;
        self.crypto.reset_key_backup(recovery).await?;
        Ok(is_fetched)
    }

    /// Fetches the room keys of the key backup whose key `recovery` opens in
    /// secret storage. Answers whether there is one, and fails only when that
    /// may work later.
    async fn fetch_room_keys_with(&self, recovery: &RecoverySecret) -> Result<bool> {
        unless_gone(self.crypto.restore_room_keys_with(recovery).await)
    }

    /// Keeps that all is done for the secret storage and the key backup which
    /// this device has just made for the account's new identity.
    pub(super) async fn note_new_storage(&self) -> Result<()> {
        let owner = self.account().await?.owner().ok_or_else(not_held)?;
        let mut done = self.done(&owner).await?;
        done.room_keys = true;
        done.rotation = true;
        done.stored = owner.current_key.map(|_| self.clock.now().as_millis());
        self.keep_done(&done).await
    }

    /// What this device did already for the keys of `owner`.
    async fn done(&self, owner: &Owner) -> Result<Done> {
        let session = self.matrix.session().ok_or_else(UsirError::no_session)?;
        let nothing = Done {
            device: session.device_id.to_string(),
            keys: b64::encode(&owner.keys()),
            stored: None,
            room_keys: false,
            rotation: false,
        };
        let kept = self.archive.record(super::MODULE, SET_UP_RECORD).await?;
        let kept = kept.and_then(|kept| serde_json::from_slice::<Done>(&kept).ok());
        Ok(kept
            .filter(|kept| (&kept.device, &kept.keys) == (&nothing.device, &nothing.keys))
            .unwrap_or(nothing))
    }

    async fn keep_done(&self, done: &Done) -> Result<()> {
        let value = serde_json::to_vec(done).expect("what was done is JSON");
        self.write_record(SET_UP_RECORD.to_owned(), Some(value)).await
    }
}

/// Whether what is left of a key backup could be `fetched`: there may be
/// nothing, or no way to it. An error only when it may work later.
fn unless_gone(fetched: Result<u64>) -> Result<bool> {
    match fetched {
        Err(error) if may_work_later(&error) => Err(error),
        fetched => Ok(fetched.is_ok()),
    }
}

/// Whether what has failed with `error` may work later as it is.
pub(super) fn may_work_later(error: &UsirError) -> bool {
    // This phone has to sync first, or the user has to make space on it.
    let waits = [matrix_codes::NOT_SYNCED, archive_codes::STORAGE_FULL];
    error.is_retryable() || waits.contains(&error.code.as_str())
}

/// Whether this device holds the account's cross-signing identity.
enum Holding {
    /// It did, or it has just made it.
    Before,
    /// It has just taken it from secret storage.
    Recovered(RecoveryOutcome),
    /// It does not.
    Not(SetUp),
}
