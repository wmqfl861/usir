// SPDX-License-Identifier: AGPL-3.0-only

//! What brings the keys of a regular account back on a new phone, from the
//! server and without the old phone: a recovery key or a password that only
//! the user has. Setting it, and what this device knows of it.
//!
//! A key identity has none, as its seed opens secret storage.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use usir_types::crypto::{RecoveryNote, RecoveryOutcome, RecoveryPassphrase, RecoverySecret, RecoveryState};
use usir_types::identity::codes;
use usir_types::matrix::codes as matrix_codes;
use usir_types::{ErrorKind, MasterKey, Result, Timestamp, UsirError};

use super::record_key::not_held;
use super::{DeviceIdentity, MODULE, master_key_bytes};
use crate::backup::codes::PASSWORD_WEAK;
use crate::contacts;
use crate::password::Password;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// How long the user can go without before they are reminded.
const PATIENCE: Duration = DAY.saturating_mul(3);
/// How long they hear nothing more once they put it off.
const QUIET: Duration = DAY.saturating_mul(30);

/// The record of what this device knows ([`Kept`]).
const RECOVERY_RECORD: &str = "recovery";

/// What brings the account's keys back on a new phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Recovery {
    /// Nothing, or for a device that has them something that does not bring
    /// back all of them: only setting it again helps.
    Missing,
    /// A recovery key.
    Key,
    /// A password of the user's own.
    Password,
}

/// What this device knows of it ([`DeviceIdentity::known_recovery`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KnownRecovery {
    /// What the server said last.
    pub has: Recovery,
    /// From when on the user is to hear that it is [`Recovery::Missing`].
    /// `None` when there is nothing to say: also while this device does not
    /// hold the account's identity, as setting one takes its keys.
    pub remind_from: Option<Timestamp>,
}

/// What this device keeps. It counts for this device alone: another one logged
/// in since then asks the server itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    device: String,
    /// `None` while the server has not been asked.
    has: Option<Recovery>,
    missing: Option<Missing>,
    begun: Option<Begun>,
}

/// That setting it has begun and has not worked yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Begun {
    /// The account's default secret storage key before that. While it still
    /// is the default everything is as it was. Any other one may lack
    /// something, which the server does not say.
    default_key: Option<String>,
}

/// That there is nothing, and since when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Missing {
    /// The master key of the identity that this device holds: with another
    /// one the time starts again.
    identity: String,
    /// Since when it has held that identity and the server had nothing.
    since: i64,
    /// Until when the user wants to hear nothing.
    quiet_until: Option<i64>,
}

impl Missing {
    /// The same at `now`. No time is later than it can be: the phone's clock
    /// was wrong when it was.
    fn at(mut self, now: Timestamp) -> Self {
        self.since = self.since.min(now.as_millis());
        let latest = now.saturating_add(QUIET).as_millis();
        self.quiet_until = self.quiet_until.map(|until| until.min(latest));
        self
    }

    fn remind_from(&self) -> Timestamp {
        let patient_until = Timestamp::from_millis(self.since).saturating_add(PATIENCE);
        let quiet_until = self.quiet_until.map(Timestamp::from_millis);
        quiet_until.map_or(patient_until, |until| until.max(patient_until))
    }
}

impl DeviceIdentity {
    /// What brings the account's keys back, as this device heard last; `None`
    /// when it has not asked since the account logged in. Asks no server.
    pub async fn known_recovery(&self) -> Result<Option<KnownRecovery>> {
        let kept = self.kept_recovery().await?;
        let held = self.held_identity().await?;
        let Some((has, missing)) = kept.and_then(|kept| Some((kept.has?, kept.missing))) else {
            return Ok(None);
        };
        Ok(Some(KnownRecovery {
            has,
            remind_from: missing
                .filter(|missing| Some(&missing.identity) == held.as_ref())
                .map(|missing| missing.at(self.clock.now()).remind_from()),
        }))
    }

    /// Asks the server what brings the keys of the logged-in regular account
    /// back, and keeps the answer for [`Self::known_recovery`]. After an error
    /// that is what it was. Does nothing for a key identity.
    ///
    /// Call it after the first sync of every start, once a day while the app
    /// runs, and after a change of the account's keys.
    pub async fn look_at_recovery(&self) -> Result<()> {
        let _one = self.recovering.lock().await;
        if contacts::root_id(&self.session_user()?).is_some() {
            return Ok(());
        }
        let half_set = self.half_set().await?;
        // What the server has during a reset is from before that.
        let has = match self.taken_reset().await?.is_some() {
            true => Recovery::Missing,
            false => self.shown_recovery().await?,
        };
        let has = half_set.as_ref().map_or(has, |_| Recovery::Missing);
        self.keep_recovery(has, half_set).await
    }

    /// What the server shows. Remembers the key that it has for it.
    async fn shown_recovery(&self) -> Result<Recovery> {
        let state = self.crypto.recovery_state().await?;
        let brings_them_back = match state {
            RecoveryState::Disabled => return Ok(Recovery::Missing),
            RecoveryState::Incomplete => false,
            RecoveryState::Enabled | RecoveryState::WithoutKeyBackup => {
                let noted = self.recoverable_identity().await?;
                match (self.crypto.held_master_key().await?, noted) {
                    // Without a record key this phone can have none stored
                    // there either: what was to bring it stopped halfway.
                    (Some(held), noted) => {
                        state == RecoveryState::Enabled && noted == Some(held) && self.has_record_key().await?
                    }
                    // A new phone gets the identity from it at least, and makes
                    // the rest anew.
                    (None, None) => true,
                    // Unless the account has got another one since.
                    (None, noted) => self.crypto.own_cross_signing().await?.master_key == noted,
                }
            }
        };
        let key = self.look_at_default_key().await?;
        Ok(match key.filter(|_| brings_them_back) {
            Some(key) if key.passphrase.is_some() => Recovery::Password,
            Some(_) => Recovery::Key,
            None => Recovery::Missing,
        })
    }

    /// The user has read that it is missing, and wants to hear no more of it
    /// for 30 days.
    pub async fn put_off_recovery(&self) -> Result<()> {
        let _one = self.remembering.lock().await;
        let Some(mut kept) = self.kept_recovery().await? else {
            return Ok(());
        };
        let Some(missing) = &mut kept.missing else {
            return Ok(());
        };
        missing.quiet_until = Some(self.clock.now().saturating_add(QUIET).as_millis());
        self.write_recovery(&kept).await
    }

    /// Sets what brings the keys of the logged-in regular account back, or
    /// replaces it: the one before opens nothing any more, and need not be
    /// known. `secret` is a recovery key, or else a password.
    ///
    /// It takes several requests. When it fails, the account may have the one
    /// from before, the new one, or for some of its keys the one and for some
    /// the other. Calling it again brings that in order, with the same
    /// `secret` or another one. Until it has worked, the app keeps what the
    /// user was shown, and this device counts it as [`Recovery::Missing`],
    /// unless nothing has changed yet.
    ///
    /// Fails with `InvalidInput` for a password that will not do
    /// ([`PASSWORD_WEAK`]) and for what has opened the identity that the
    /// account had before a reset, or may have, as far as this device can tell
    /// ([`codes::RECOVERY_SECRET_REUSED`]), with `Conflict`
    /// ([`codes::CROSS_SIGNING_NOT_HELD`]) while this device does not hold the
    /// account's identity, and with `Unsupported` for a key identity.
    pub async fn set_recovery(&self, secret: &str) -> Result<()> {
        let _one = self.recovering.lock().await;
        if contacts::root_id(&self.session_user()?).is_some() {
            return Err(UsirError::unsupported("a key identity has its own backup"));
        }
        let secret = self.new_secret(secret)?;
        if self.held_identity().await?.is_none() {
            return Err(not_held());
        }
        self.check_not_replaced(&secret).await?;
        if self.finish_reset_with(&secret).await? {
            return Ok(());
        }
        self.replace_recovery(&secret).await.map(drop)
    }

    /// Has `secret` recover the account, and nothing else. Whoever calls this
    /// holds the lock `recovering`. Gives what this device got from there: it
    /// lacks the key backup when a new one had to take its place, and no room
    /// keys from before were left.
    pub(super) async fn replace_recovery(&self, secret: &RecoverySecret) -> Result<RecoveryOutcome> {
        self.begin_setting().await?;
        let outcome = self
            .put_under(secret)
            .await
            .map_err(|error| match error.code.as_str() {
                // The server shows another identity by now.
                matrix_codes::CROSS_SIGNING_KEYS_MISSING | matrix_codes::CROSS_SIGNING_MISMATCH => not_held(),
                _ => error,
            })?;
        self.note_recovery(true).await?;
        self.keep_that_it_recovers(secret).await?;
        Ok(outcome)
    }

    /// Notes in the account that everything there is for the identity that this
    /// device holds, and whether the user has what brings all of it back.
    pub(super) async fn note_recovery(&self, is_whole: bool) -> Result<()> {
        let master_key = self.crypto.held_master_key().await?.ok_or_else(not_held)?;
        let key_id = match is_whole {
            true => self.crypto.default_recovery_key_id().await?,
            false => None,
        };
        let note = RecoveryNote { master_key, key_id };
        self.crypto.set_recovery_note(&note).await
    }

    /// The identity that what opens the default key brings back together with
    /// all that goes with it, as it is noted in the account. `None` while
    /// nobody has noted that of this key: setting it may have stopped half-way,
    /// on this phone or on the one before it.
    pub(super) async fn recoverable_identity(&self) -> Result<Option<MasterKey>> {
        let Some(note) = self.recovery_note().await? else {
            return Ok(None);
        };
        let is_of_this_key = note.key_id.is_some() && note.key_id == self.crypto.default_recovery_key_id().await?;
        Ok(is_of_this_key.then_some(note.master_key))
    }

    /// What is noted in the account of that. This app writes nothing else there
    /// than the master key of an identity, so anything else is no note.
    pub(super) async fn recovery_note(&self) -> Result<Option<RecoveryNote>> {
        let note = self.crypto.recovery_note().await?;
        Ok(note.filter(|note| master_key_bytes(&note.master_key).is_some()))
    }

    /// Keeps that `secret` brings everything back.
    pub(super) async fn keep_that_it_recovers(&self, secret: &RecoverySecret) -> Result<()> {
        let has = match secret {
            RecoverySecret::Key(_) => Recovery::Key,
            RecoverySecret::Passphrase(_) => Recovery::Password,
        };
        self.keep_recovery(has, None).await
    }

    /// Whether nothing recovers the account, as far as this device knows.
    pub(super) async fn lacks_recovery(&self) -> Result<bool> {
        let kept = self.kept_recovery().await?;
        Ok(kept.is_none_or(|kept| kept.has.is_none_or(|has| has == Recovery::Missing)))
    }

    /// What the user has to recover the account with from now on. A password
    /// is normalized, so that it opens however it is typed.
    pub(super) fn new_secret(&self, text: &str) -> Result<RecoverySecret> {
        if let Some(key) = self.crypto.read_recovery_key(text)? {
            return Ok(RecoverySecret::Key(key));
        }
        let password = Password::new(text);
        if password.weakness().is_some() {
            let message = "the password will not do for a new one";
            return Err(UsirError::new(ErrorKind::InvalidInput, PASSWORD_WEAK, message));
        }
        RecoveryPassphrase::new(password.text().to_owned()).map(RecoverySecret::Passphrase)
    }

    /// Has `secret`, and nothing else, open all that a new phone needs.
    async fn put_under(&self, secret: &RecoverySecret) -> Result<RecoveryOutcome> {
        let enabled = self.crypto.enable_recovery(secret).await;
        // Also when it broke off: the server may have the key and all that is
        // under it.
        self.remember_used(secret).await?;
        let key = RecoverySecret::Key(enabled?);
        // That leaves the record key where it was, for the one from before,
        // which is to count for nothing once that has moved.
        self.note_recovery(false).await?;
        self.put_record_key_under(&key).await?;
        self.hand_on_storage_keys(&key).await?;
        // Only when it lacks the key of the backup: a new backup has none of
        // the room keys that this device never had.
        let outcome = self.crypto.recover(&key).await?;
        if outcome == RecoveryOutcome::WithoutKeyBackup && self.replace_key_backup(&key).await? {
            return Ok(RecoveryOutcome::Complete);
        }
        Ok(outcome)
    }

    /// Has `secret` open the record key of the identity that this device
    /// holds.
    pub(super) async fn put_record_key_under(&self, secret: &RecoverySecret) -> Result<()> {
        match self.make_record_key(secret).await {
            // A newer version of the app has put it there.
            Err(error) if error.code == codes::RECORD_KEY_PENDING => Ok(()),
            made => made,
        }
    }

    /// Keeps that setting it begins, before anything changes.
    async fn begin_setting(&self) -> Result<()> {
        // It may be of another phone, and is about to go.
        self.look_at_default_key().await?;
        let default_key = self.crypto.default_recovery_key_id().await?;
        let _one = self.remembering.lock().await;
        let mut kept = self.kept_recovery().await?.unwrap_or(Kept {
            device: self.this_device()?.device_id.to_string(),
            has: None,
            missing: None,
            begun: None,
        });
        // One that broke off before may have changed the default key.
        kept.begun.get_or_insert(Begun { default_key });
        self.write_recovery(&kept).await
    }

    /// That setting it broke off after the account got another default key.
    async fn half_set(&self) -> Result<Option<Begun>> {
        let kept = self.kept_recovery().await?;
        let Some(begun) = kept.and_then(|kept| kept.begun) else {
            return Ok(None);
        };
        let is_changed = self.crypto.default_recovery_key_id().await? != begun.default_key;
        Ok(is_changed.then_some(begun))
    }

    /// Keeps that nothing recovers the identity that this device holds, which
    /// is new. The user hears of it at once, as they had something before.
    pub(super) async fn keep_that_recovery_is_gone(&self) -> Result<()> {
        let _one = self.remembering.lock().await;
        let identity = self.held_identity().await?.ok_or_else(not_held)?;
        let since = self.clock.now().as_millis() - i64::try_from(PATIENCE.as_millis()).expect("three days");
        self.write_recovery(&Kept {
            device: self.this_device()?.device_id.to_string(),
            has: Some(Recovery::Missing),
            missing: Some(Missing {
                identity,
                since,
                quiet_until: None,
            }),
            begun: None,
        })
        .await
    }

    /// Keeps that the account has `has` now, and whether setting it is still
    /// not finished.
    async fn keep_recovery(&self, has: Recovery, begun: Option<Begun>) -> Result<()> {
        let _one = self.remembering.lock().await;
        let before = self.kept_recovery().await?;
        let now = self.clock.now();
        let held = self.held_identity().await?.filter(|_| has == Recovery::Missing);
        let missing = held.map(|identity| {
            let known = before.as_ref().and_then(|kept| kept.missing.clone());
            let same = known.filter(|missing| missing.identity == identity);
            same.map(|missing| missing.at(now)).unwrap_or(Missing {
                identity,
                since: now.as_millis(),
                quiet_until: None,
            })
        });
        let device = self.this_device()?.device_id.to_string();
        let has = Some(has);
        let kept = Kept {
            device,
            has,
            missing,
            begun,
        };
        if before.as_ref() == Some(&kept) {
            return Ok(());
        }
        self.write_recovery(&kept).await
    }

    /// What this device has kept for itself.
    async fn kept_recovery(&self) -> Result<Option<Kept>> {
        let device = self.this_device()?.device_id;
        let kept = self.archive.record(MODULE, RECOVERY_RECORD).await?;
        let kept = kept.and_then(|kept| serde_json::from_slice::<Kept>(&kept).ok());
        Ok(kept.filter(|kept| kept.device == device.as_str()))
    }

    async fn write_recovery(&self, kept: &Kept) -> Result<()> {
        let value = serde_json::to_vec(kept).expect("what is kept is JSON");
        self.write_record(RECOVERY_RECORD.to_owned(), Some(value)).await
    }

    /// The master key of the identity that this device holds.
    async fn held_identity(&self) -> Result<Option<String>> {
        let held = self.crypto.held_master_key().await?;
        Ok(held.map(|key| key.as_str().to_owned()))
    }
}

/// What is to recover a new identity opens what is there from another one, or
/// may have.
pub(super) fn reused() -> UsirError {
    UsirError::new(
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_REUSED,
        "this may open what there was of an identity before",
    )
}
