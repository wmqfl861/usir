// SPDX-License-Identifier: AGPL-3.0-only

//! By what this device knows the recovery keys and recovery passwords again
//! that a regular account has had (`storage_keys.rs`), and which of them the
//! user may not take: `identity.md`, "用过的恢复口令".

use usir_types::archive::Mutation;
use usir_types::crypto::{RecoveryKeyCheck, RecoverySecret};
use usir_types::matrix::codes as matrix_codes;
use usir_types::{MasterKey, Result, SecretBytes};

use super::record_key::not_held;
use super::recovery::reused;
use super::{DeviceIdentity, MODULE, is_not_readable, lock};
use crate::storage_keys::{Meaning, STORAGE_KEYS_SECRET, StorageKey, StorageKeys, Unread};

/// The record of [`StorageKeys`]. It goes with the account's archive, not with
/// the login, and a backup takes it along.
pub(super) const STORAGE_KEYS_RECORD: &str = "storage_keys";
/// The record of those that the user has only typed. A backup leaves them out.
const TYPED_KEYS_RECORD: &str = "typed_keys";

impl DeviceIdentity {
    /// Fails for a `secret` that is not new to the account, which is about to
    /// get a new identity: one that opens a key which the server has now, or
    /// which this device remembers. Remembers the account's default key.
    pub(super) async fn check_is_new(&self, secret: &RecoverySecret) -> Result<()> {
        self.look_at_default_key().await?;
        let is_known = self.crypto.opens_recovery_key(secret).await? || self.opens_one(secret, |_| true).await?;
        if is_known { Err(reused()) } else { Ok(()) }
    }

    /// Fails for a `secret` that has opened the private keys of an identity
    /// from before the one that this device holds, or may have.
    pub(super) async fn check_not_replaced(&self, secret: &RecoverySecret) -> Result<()> {
        let opens_it = match self.crypto.cross_signing_master_secret(secret).await {
            Err(error) if error.code == matrix_codes::CROSS_SIGNING_MISMATCH => {
                // Unless it is this device's that the server has replaced.
                self.crypto.held_master_key().await?.ok_or_else(not_held)?;
                return Err(reused());
            }
            Err(error) if is_not_readable(&error) => false,
            secret => secret?.is_some(),
        };
        // C2 has just looked which identity the account has. What this device
        // still holds is that one, and what `secret` opens there as well.
        let identity = self.crypto.held_master_key().await?.ok_or_else(not_held)?;
        let may = self.may_recover(&identity, secret, opens_it).await?;
        if may { Ok(()) } else { Err(reused()) }
    }

    /// Whether the user may have `identity`, which this device holds, recovered
    /// by `secret`, as far as this device remembers. `opens_it` says that this
    /// opens the private keys of that very identity on the server.
    pub(super) async fn may_recover(
        &self,
        identity: &MasterKey,
        secret: &RecoverySecret,
        opens_it: bool,
    ) -> Result<bool> {
        let means = |meaning| move |key: &StorageKey| key.meaning(identity) == meaning;
        // In an order in which a password is tried on as few as can be.
        if self.opens_one(secret, means(Meaning::OfAnother)).await? {
            return Ok(false);
        }
        Ok(opens_it
            || !self.opens_one(secret, means(Meaning::Doubt)).await?
            || self.opens_one(secret, means(Meaning::ItsOwn)).await?)
    }

    /// By what the account's default key is known, which this device then
    /// remembers. Asked of the server.
    pub(super) async fn look_at_default_key(&self) -> Result<Option<RecoveryKeyCheck>> {
        let default = self.crypto.default_recovery_key().await?;
        if let Some(check) = default.clone() {
            let held = self.crypto.held_master_key().await?;
            self.remember_keys(|keys| keys.shown(check, held)).await?;
        }
        Ok(default)
    }

    /// Remembers that `secret` recovers the identity which this device holds.
    /// Does nothing while it holds none.
    pub(super) async fn remember_used(&self, secret: &RecoverySecret) -> Result<()> {
        let Some(identity) = self.crypto.held_master_key().await? else {
            return Ok(());
        };
        let opened = match secret {
            RecoverySecret::Key(_) => self.opened_by(secret).await?,
            // To try a password on all of them only to have fewer takes too
            // long.
            RecoverySecret::Passphrase(_) => Vec::new(),
        };
        let own = opened.iter().find(|key| key.meaning(&identity) == Meaning::ItsOwn);
        let check = match own {
            // C2 makes another one up for a recovery key each time.
            Some(own) => own.check.clone(),
            None => self.crypto.recovery_key_check(secret).await?,
        };
        self.remember_keys(|keys| keys.used(check, identity, &opened)).await
    }

    /// The secret that `typed` is, for a restore. The very one of the last
    /// time, when that has not worked and the user typed the same.
    pub(super) fn typed_again(&self, typed: RecoverySecret) -> RecoverySecret {
        let last = lock(&self.typed_last).clone();
        last.filter(|last| *last == typed).unwrap_or(typed)
    }

    /// Remembers that the user typed `secret` and it did not bring the
    /// account's keys back.
    pub(super) async fn remember_typed(&self, secret: &RecoverySecret) -> Result<()> {
        if lock(&self.typed_last).as_ref() == Some(secret) {
            return Ok(());
        }
        let check = self.crypto.recovery_key_check(secret).await?;
        self.remember_keys(|keys| keys.typed(check)).await?;
        *lock(&self.typed_last) = Some(secret.clone());
        Ok(())
    }

    /// Remembers that `secret` has brought the account's keys back, and what
    /// the other phones of the user have put there.
    pub(super) async fn remember_restored(&self, secret: &RecoverySecret) -> Result<()> {
        *lock(&self.typed_last) = None;
        if let Ok(theirs) = self.handed_on(secret).await? {
            self.remember_keys(|keys| keys.join(theirs)).await?;
        }
        self.remember_used(secret).await
    }

    /// Puts what this device remembers into secret storage as well, whose
    /// default key `secret` opens, for the next phone. What another phone of
    /// the user has put there stays.
    pub(super) async fn hand_on_storage_keys(&self, secret: &RecoverySecret) -> Result<()> {
        let theirs = match self.handed_on(secret).await? {
            Err(Unread::Newer) => return Ok(()),
            theirs => theirs.unwrap_or_default(),
        };
        self.remember_keys(|keys| keys.join(theirs.clone())).await?;
        let ours = self.storage_keys().await?.to_secret();
        if theirs.to_secret() == ours {
            return Ok(());
        }
        let ours = SecretBytes::new(ours.into_bytes());
        self.crypto.set_secret(secret, STORAGE_KEYS_SECRET, &ours).await
    }

    /// What is in secret storage of that, under the key that `secret` opens.
    async fn handed_on(&self, secret: &RecoverySecret) -> Result<Result<StorageKeys, Unread>> {
        let there = match self.crypto.secret(secret, STORAGE_KEYS_SECRET).await {
            Err(error) if is_not_readable(&error) => None,
            there => there?,
        };
        let text = there
            .as_ref()
            .and_then(|there| std::str::from_utf8(there.expose()).ok());
        Ok(text.ok_or(Unread::Malformed).and_then(StorageKeys::read_secret))
    }

    /// Whether `secret` opens one of the keys that this device remembers, of
    /// those that `matter`. It takes a phone up to a second for each that a
    /// password was not tried on yet.
    async fn opens_one(&self, secret: &RecoverySecret, matter: impl Fn(&StorageKey) -> bool + Send) -> Result<bool> {
        for key in self.storage_keys().await?.iter().filter(|key| matter(key)) {
            if self.crypto.opens(secret, &key.check).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// All the keys that this device remembers and `secret` opens.
    async fn opened_by(&self, secret: &RecoverySecret) -> Result<Vec<StorageKey>> {
        let mut opened = Vec::new();
        for key in self.storage_keys().await?.iter() {
            if self.crypto.opens(secret, &key.check).await? {
                opened.push(key.clone());
            }
        }
        Ok(opened)
    }

    /// Every key that this device remembers. One that cannot read them any
    /// more remembers none: the user can do without, but not without setting a
    /// recovery key or starting over.
    pub(super) async fn storage_keys(&self) -> Result<StorageKeys> {
        let mut known = StorageKeys::default();
        for record in [TYPED_KEYS_RECORD, STORAGE_KEYS_RECORD] {
            let kept = self.archive.record(MODULE, record).await?;
            let kept = kept.and_then(|kept| serde_json::from_slice(&kept).ok());
            known = known.join(kept.unwrap_or_default());
        }
        Ok(known)
    }

    /// Changes what this device remembers with `change`.
    pub(super) async fn remember_keys(&self, change: impl FnOnce(StorageKeys) -> StorageKeys + Send) -> Result<()> {
        let _one = self.noting.lock().await;
        let before = self.storage_keys().await?;
        let after = change(before.clone());
        let records = [STORAGE_KEYS_RECORD, TYPED_KEYS_RECORD];
        let changed = records.into_iter().zip(before.apart().into_iter().zip(after.apart()));
        let changed = changed.filter(|(_, (before, after))| before != after);
        let changes: Vec<Mutation> = changed
            .map(|(record, (_, after))| Mutation::SetRecord {
                module: MODULE.to_owned(),
                key: record.to_owned(),
                value: Some(serde_json::to_vec(&after).expect("what is remembered is JSON")),
            })
            .collect();
        if changes.is_empty() {
            return Ok(());
        }
        self.archive.commit(changes).await.map(drop)
    }
}
