// SPDX-License-Identifier: AGPL-3.0-only

//! What a phone that has just logged in gets back from the server once the
//! user wants it (`identity.md`, "恢复"): the identity of the account, the key
//! of its key backup and the record key, and with these the room keys.
//!
//! It may be the account's phone only after that, so [`set_up`] has not run
//! yet and does the rest then.
//!
//! [`set_up`]: DeviceIdentity::set_up

use usir_types::crypto::{RecoveryOutcome, RecoveryPassphrase, RecoverySecret, RecoveryState};
use usir_types::identity::{IdentityProvider as _, codes};
use usir_types::matrix::codes as matrix_codes;
use usir_types::{ErrorKind, Result, UsirError};

use super::record_key::not_held;
use super::{DeviceIdentity, is_not_readable};
use crate::contacts;
use crate::password::Password;
use crate::signing::PublicKey;
use crate::storage_keys::StorageKeys;

/// What secret storage has beside the keys of the account.
#[derive(Default)]
struct GoesAlong {
    /// What the other phones of the user remember.
    storage_keys: StorageKeys,
    /// The identity whose record key it has.
    record_key_of: Option<PublicKey>,
}

impl DeviceIdentity {
    /// Takes the keys of the logged-in account from its secret storage: the
    /// private keys of its identity, with which this device signs itself, the
    /// key of the key backup and the record key.
    ///
    /// `secret` is what the user of a regular account typed, the recovery key
    /// or the password. Where the account has no record key or no key backup
    /// under it, this makes one, as [`Self::set_recovery`] does, so that it
    /// brings back everything from then on.
    ///
    /// It is `None` for a key identity, whose seed opens secret storage, and
    /// for a regular account whose identity this device holds by now, as after
    /// the old phone verified it ([`Self::request_verification`]).
    ///
    /// Answers [`RecoveryOutcome::WithoutKeyBackup`] when the server has no
    /// room keys from before for this device. Otherwise
    /// [`Self::restore_room_keys`] comes next.
    ///
    /// Can be called again, also after a failure. Fails with
    ///
    /// - `Conflict` [`RECOVERY_DISABLED`](matrix_codes::RECOVERY_DISABLED) or
    ///   [`RECOVERY_PARAMS_REJECTED`](matrix_codes::RECOVERY_PARAMS_REJECTED)
    ///   when a regular account has nothing that this app opens;
    /// - `InvalidInput`
    ///   [`RECOVERY_KEY_MALFORMED`](matrix_codes::RECOVERY_KEY_MALFORMED) when
    ///   it has a recovery key and `secret` is none, and
    ///   [`RECOVERY_SECRET_WRONG`](matrix_codes::RECOVERY_SECRET_WRONG) when
    ///   `secret` is another one, or not the password;
    /// - `Conflict` [`RECOVERY_INCOMPLETE`](matrix_codes::RECOVERY_INCOMPLETE)
    ///   when the identity is not in what `secret` opens, and for a key
    ///   identity whenever its seed does not open one;
    /// - `Conflict`
    ///   [`CROSS_SIGNING_MISMATCH`](matrix_codes::CROSS_SIGNING_MISMATCH) when
    ///   another identity is there than the server shows for the account, or
    ///   the server shows another one than this device held before;
    /// - `Conflict` [`codes::CROSS_SIGNING_NOT_HELD`] without `secret` for a
    ///   regular account whose identity this device does not hold;
    /// - `Conflict` [`NOT_SYNCED`](matrix_codes::NOT_SYNCED) until this device
    ///   has completed a sync, where the account gets a new key backup and the
    ///   room keys of the one before have to come first;
    /// - `Unsupported` for a key identity with `secret`.
    pub async fn restore_keys(&self, secret: Option<&str>) -> Result<RecoveryOutcome> {
        let is_key_identity = contacts::root_id(&self.session_user()?).is_some();
        match secret {
            Some(_) if is_key_identity => Err(UsirError::unsupported("a key identity has its own backup")),
            Some(typed) => self.restore_with(typed).await,
            None if is_key_identity => self.restore_with_seed().await,
            // The room keys will tell whether the key of the backup came too.
            None if self.crypto.held_master_key().await?.is_some() => Ok(RecoveryOutcome::Complete),
            None => Err(not_held()),
        }
    }

    /// Fetches the room keys that the key backup holds for this device, once
    /// that has the keys ([`Self::restore_keys`]) and has completed a sync:
    /// until then this fails with `Conflict`
    /// [`NOT_SYNCED`](matrix_codes::NOT_SYNCED). Those of a long history take
    /// minutes. Answers how many it did not have yet, and `None` when there is
    /// no key backup that this device can open.
    ///
    /// [`Self::set_up`] fetches them once more: the old phone may add some for
    /// as long as it has the account.
    pub async fn restore_room_keys(&self) -> Result<Option<u64>> {
        match self.crypto.restore_room_keys_from_backup().await {
            Err(error) if error.code == matrix_codes::BACKUP_KEY_MISSING || error.kind == ErrorKind::NotFound => {
                Ok(None)
            }
            restored => restored.map(Some),
        }
    }

    async fn restore_with(&self, typed: &str) -> Result<RecoveryOutcome> {
        let _one = self.setting_up.lock().await;
        let _other = self.recovering.lock().await;
        let secret = match self.crypto.read_recovery_key(typed)? {
            Some(key) => RecoverySecret::Key(key),
            // Nobody could set one that is too short.
            None => match RecoveryPassphrase::new(Password::new(typed).text().to_owned()) {
                Ok(password) => RecoverySecret::Passphrase(password),
                Err(_) => return Err(self.why_no_password_opens().await?),
            },
        };
        let secret = self.typed_again(secret);
        // The identity comes last: a phone that has it asks the user for nothing
        // any more, and only they can open secret storage.
        let (along, recovered) = match self.fetch_what_goes_along(&secret).await {
            Err(error) if !is_not_readable(&error) => (GoesAlong::default(), Err(error)),
            fetched => (fetched.unwrap_or_default(), self.crypto.recover(&secret).await),
        };
        if recovered.is_err() {
            // Why it did not work matters more to the user.
            let _ = self.remember_typed(&secret).await;
        }
        let outcome = match (recovered, &secret) {
            (Err(error), RecoverySecret::Passphrase(_)) if error.code == matrix_codes::RECOVERY_SECRET_WRONG => {
                return Err(self.why_no_password_opens().await?);
            }
            (recovered, _) => recovered?,
        };
        self.remember_restored(&secret, along.storage_keys).await?;
        let has_record_key = self.has_taken_record_key(along.record_key_of).await?
            || match self.read_record_key(&secret).await {
                // A newer version of the app has put it there.
                Err(error) if error.code == codes::RECORD_KEY_PENDING => true,
                Err(error) if error.code == codes::NO_RECORD_KEY || is_not_readable(&error) => false,
                read => read.map(|()| true)?,
            };
        let is_all = outcome == RecoveryOutcome::Complete && has_record_key;
        // Setting this one may have stopped half-way, or another one since.
        if !is_all || self.recoverable_identity().await? != self.crypto.held_master_key().await? {
            return self.replace_recovery(&secret).await;
        }
        self.keep_that_it_recovers(&secret).await?;
        Ok(outcome)
    }

    /// Fetches what secret storage has beside the keys of the account. With the
    /// record key it waits in the archive until this device holds the identity
    /// that they belong to.
    async fn fetch_what_goes_along(&self, secret: &RecoverySecret) -> Result<GoesAlong> {
        let storage_keys = self.handed_on(secret).await?.unwrap_or_default();
        let record_key_of = self.offer_stored_record_key(secret, storage_keys.clone()).await?;
        Ok(GoesAlong {
            storage_keys,
            record_key_of,
        })
    }

    /// What a text that is no recovery key fails with when it opens nothing.
    async fn why_no_password_opens(&self) -> Result<UsirError> {
        let (kind, code, message) = if self.crypto.recovery_state().await? == RecoveryState::Disabled {
            let message = "the account has neither a recovery key nor a password";
            (ErrorKind::Conflict, matrix_codes::RECOVERY_DISABLED, message)
        } else if self.takes_password().await? {
            let message = "this is not the password of the account";
            (ErrorKind::InvalidInput, matrix_codes::RECOVERY_SECRET_WRONG, message)
        } else {
            let message = "the account has a recovery key, and this is none";
            (ErrorKind::InvalidInput, matrix_codes::RECOVERY_KEY_MALFORMED, message)
        };
        Ok(UsirError::new(kind, code, message))
    }

    async fn takes_password(&self) -> Result<bool> {
        let key = self.crypto.default_recovery_key().await?;
        Ok(key.is_some_and(|key| key.passphrase.is_some()))
    }

    async fn restore_with_seed(&self) -> Result<RecoveryOutcome> {
        self.own_session().await?;
        self.check_not_rotating()?;
        // It may still be fetching the room keys.
        if self.has_filled_secret_storage().await? {
            return Ok(RecoveryOutcome::Complete);
        }
        let _one = self.setting_up.lock().await;
        let shown = self.crypto.own_cross_signing().await?.master_key;
        if self.held_another_than(shown.as_ref()).await? {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                matrix_codes::CROSS_SIGNING_MISMATCH,
                "the server shows another identity than this device held",
            ));
        }
        match self.crypto.recover(&self.recovery_secret().await?).await {
            // The user has nothing else to open it with.
            Err(error) if is_not_readable(&error) && error.code != matrix_codes::CROSS_SIGNING_MISMATCH => {
                Err(UsirError::new(
                    ErrorKind::Conflict,
                    matrix_codes::RECOVERY_INCOMPLETE,
                    format!("the seed opens no identity of the account: {}", error.message),
                ))
            }
            recovered => recovered,
        }
    }
}
