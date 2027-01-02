// SPDX-License-Identifier: AGPL-3.0-only

//! The record key of the account on this device (`sealed-record.md`,
//! "记录密钥"): the one it keeps in the archive, the one in secret storage, and
//! the message with which one device hands it to another, together with what it
//! remembers of the recovery keys and passwords (`storage_keys.rs`).

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::Value as Json;
use usir_types::crypto::{RecoverySecret, RecoveryState};
use usir_types::identity::{IdentityEvent, codes};
use usir_types::matrix::{DeviceTarget, ToDeviceEvent, ToDeviceReport, codes as matrix_codes};
use usir_types::{DeviceId, ErrorKind, MasterKey, Result, SecretBytes, UserId, UsirError};
use zeroize::Zeroizing;

use super::{DeviceIdentity, MODULE, is_not_readable, master_key_bytes, not_reset};
use crate::b64;
use crate::contacts::{self, Signer};
use crate::own::Own;
use crate::record_key::{
    BoundRecordKey, HandOver, RECORD_KEY_MESSAGE, RECORD_KEY_SECRET, RecordKeyError, encode_master_key,
};
use crate::sealed::{KID_BYTES, RECORD_KEY_BYTES, RecordKey};
use crate::signing::PublicKey;
use crate::storage_keys::StorageKeys;

/// The most other record keys that secret storage is read again for in one
/// run: a server can make up as many as it likes.
pub(super) const MAX_OTHER_KEYS: usize = 16;
/// The most identities whose record key waits for this device to hold one of
/// them: a server can show as many as it likes.
pub(super) const MAX_OFFERED: usize = 8;
/// The longest message that a device hands anything over with. No server takes
/// more of a phone of the user, but it could make one up that never fits.
pub(super) const MAX_OFFER_BYTES: usize = 64 * 1024;

/// The record key this device keeps for `user`, followed by the keys it goes
/// with ([`Owner::keys`]).
pub(super) fn record_key_record(user: &UserId) -> String {
    format!("record_key/{user}")
}

/// What devices of `user` handed over while this device held no identity of
/// the account, as they wrote it ([`HandOver::to_content`]): one for each
/// master key, the newest last. No account ID has a `/` after its server name.
pub(super) fn offered_record(user: &UserId) -> String {
    format!("record_key/{user}/offered")
}

/// What this run of the app knows about the record key in the archive.
#[derive(Default)]
pub(super) struct RecordKeyMemory {
    /// The key identity that the record key in the archive was read for from
    /// the account's current secret storage. Opening secret storage takes a
    /// phone up to a second, so it is read once, and again when a record
    /// names another key.
    current_for: Option<Owner>,
    /// The IDs of other record keys that records name and that secret
    /// storage did not have when it was read because of them: not read again
    /// for the same. At most [`MAX_OTHER_KEYS`].
    others: HashSet<[u8; KID_BYTES]>,
    /// The account for which nothing waits in the archive.
    none_offered: Option<UserId>,
    /// The user was asked to update the app because of the record key.
    update_needed: bool,
}

/// The account a record key belongs to, and the keys of it that it goes
/// with: once the account has others, the record key counts as none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Owner {
    pub(super) user: UserId,
    /// The account's master key, whose private keys this device holds: it
    /// changes when the account resets its cryptographic identity.
    pub(super) master_key: PublicKey,
    /// The current key, on the device of a key identity: it changes with a
    /// rotation, before cross-signing is reset.
    pub(super) current_key: Option<PublicKey>,
}

impl Owner {
    /// The keys as the archive writes them after the record key.
    pub(super) fn keys(&self) -> Vec<u8> {
        let keys = [Some(self.master_key), self.current_key];
        keys.into_iter().flatten().flatten().collect()
    }
}

/// The logged-in account and the keys of it that this device holds.
pub(super) struct Account {
    user: UserId,
    /// This device's key identity, when that is the account: its seed opens
    /// secret storage. For any other account only what the user types does.
    own: Option<Arc<Own>>,
    /// The account's master key, when this device holds its private keys.
    /// Without them it only knows the one that the server shows.
    master_key: Option<PublicKey>,
}

impl Account {
    pub(super) fn owner(&self) -> Option<Owner> {
        Some(self.owner_with(self.master_key?))
    }

    /// As [`Self::owner`], had this device the private keys of `master_key`.
    pub(super) fn owner_with(&self, master_key: PublicKey) -> Owner {
        Owner {
            user: self.user.clone(),
            master_key,
            current_key: self.own.as_ref().map(|own| own.chain.current_key()),
        }
    }

    /// The identity whose user signatures count on this device.
    pub(super) fn signer(&self) -> Option<Signer> {
        Some(Signer {
            master_key: MasterKey::new(encode_master_key(&self.master_key?)),
            current_key: self.own.as_ref().map(|own| own.current_key()),
        })
    }
}

/// The record key to seal and open with.
pub(super) struct RecordKeyInUse {
    pub(super) user: UserId,
    pub(super) key: RecordKey,
    /// It is the one in the account's current secret storage; otherwise it
    /// may be out of date.
    pub(super) current: bool,
}

/// What secret storage holds as the record key.
enum Stored {
    Key(BoundRecordKey),
    /// A newer version of the app wrote it.
    Newer,
    /// Nobody can read it, although the key that it is under is there.
    Damaged,
    None,
}

impl DeviceIdentity {
    /// Whether the logged-in account is this device's key identity, whose seed
    /// opens its secret storage.
    pub(super) async fn is_key_identitys(&self) -> Result<bool> {
        Ok(self.account().await?.own.is_some())
    }

    /// See [`IdentityProvider::set_up_record_key`](super::IdentityProvider::set_up_record_key).
    /// `recovery` opens the account's secret storage.
    pub(super) async fn make_record_key(&self, recovery: &RecoverySecret) -> Result<()> {
        let mut memory = self.record_key.lock().await;
        let account = self.account().await?;
        if self.take_stored(&mut memory, &account, recovery).await? {
            return Ok(());
        }
        let rotated = account.own.as_ref().is_some_and(|own| own.is_rotated());
        let owner = account.owner().ok_or_else(if rotated { not_reset } else { not_held })?;
        if rotated && self.master_signing_key(recovery, &owner.master_key).await?.is_none() {
            return Err(not_reset());
        }
        let kept = self.own_record_key(&mut memory, &owner).await?;
        let made = kept.is_none();
        let bound = BoundRecordKey {
            key: kept.unwrap_or_else(|| RecordKey::generate(&*self.rng)),
            master_key: owner.master_key,
        };
        if account.own.is_some() {
            // Its seed reads what is stored any time.
            self.store_record_key(recovery, &bound).await?;
            self.keep_record_key(&mut memory, &owner, &bound.key).await?;
        } else {
            // Only what the user types reads what is stored: a new key that
            // is stored but not kept would be one more that this device does
            // not have.
            self.keep_record_key(&mut memory, &owner, &bound.key).await?;
            let stored = self.store_record_key(recovery, &bound).await;
            if made && stored.as_ref().is_err_and(is_not_readable) {
                // Nothing was stored, and nothing seals with a key that no
                // other device can have.
                self.write_record(record_key_record(&owner.user), None).await?;
            }
            stored?;
        }
        // The account has its record key now. A device that misses the
        // message takes the key from secret storage, so this does not fail
        // when the message is not sent.
        let _ = self.hand_over_record_key(&owner.user, bound).await;
        memory.current_for = Some(owner);
        // Also for a key that was kept before: the app may have stopped
        // between keeping a new one and storing it.
        self.send(IdentityEvent::RecordKeyChanged);
        Ok(())
    }

    /// See [`IdentityProvider::receive_record_key`](super::IdentityProvider::receive_record_key).
    pub(super) async fn read_record_key(&self, recovery: &RecoverySecret) -> Result<()> {
        let mut memory = self.record_key.lock().await;
        let account = self.account().await?;
        if self.take_stored(&mut memory, &account, recovery).await? {
            return Ok(());
        }
        Err(no_record_key())
    }

    /// Lets the record key in secret storage, which `recovery` opens, and
    /// `storage_keys` with it wait until this device holds the identity that
    /// they belong to, and answers which one that is. `None` when no record key
    /// is there that this version of the app can read.
    pub(super) async fn offer_stored_record_key(
        &self,
        recovery: &RecoverySecret,
        storage_keys: StorageKeys,
    ) -> Result<Option<PublicKey>> {
        let Stored::Key(bound) = self.stored_record_key(recovery).await? else {
            return Ok(None);
        };
        let master_key = bound.master_key;
        let mut memory = self.record_key.lock().await;
        let handed = HandOver { bound, storage_keys };
        self.keep_offered(&mut memory, &self.session_user()?, handed).await?;
        Ok(Some(master_key))
    }

    /// Whether this device holds the identity `master_key` by now, and with it
    /// the record key that waited for it.
    pub(super) async fn has_taken_record_key(&self, master_key: Option<PublicKey>) -> Result<bool> {
        let kept = self.bound_record_key().await?;
        Ok(kept.is_some_and(|kept| Some(kept.master_key) == master_key))
    }

    /// Whether this device keeps the record key of the identity that it holds.
    pub(super) async fn has_record_key(&self) -> Result<bool> {
        Ok(self.bound_record_key().await?.is_some())
    }

    /// The record key this device keeps, for a backup, as secret storage
    /// holds it. Asks no server.
    pub(super) async fn record_key_for_backup(&self) -> Result<Option<Zeroizing<String>>> {
        Ok(self.bound_record_key().await?.map(|bound| bound.to_secret()))
    }

    /// The record key this device keeps, with the master key whose private
    /// keys it holds. Asks no server.
    async fn bound_record_key(&self) -> Result<Option<BoundRecordKey>> {
        let mut memory = self.record_key.lock().await;
        let Some(owner) = self.account().await?.owner() else {
            return Ok(None);
        };
        let kept = self.own_record_key(&mut memory, &owner).await?;
        let master_key = owner.master_key;
        Ok(kept.map(|key| BoundRecordKey { key, master_key }))
    }

    /// See [`IdentityProvider::record_key_id`](super::IdentityProvider::record_key_id).
    /// Without the lock: whoever has that may be waiting for the server.
    pub(super) async fn kept_key_id(&self) -> Result<Option<String>> {
        let Some(owner) = self.account().await?.owner() else {
            return Ok(None);
        };
        let kept = self.kept_record_key(&owner).await?;
        Ok(kept.map(|key| b64::encode(&key.key_id())))
    }

    /// Whether this device lacks a record key that the one which gave it the
    /// account's identity may have. The device of a key identity reads it from
    /// secret storage itself.
    pub(super) async fn waits_for_record_key(&self) -> Result<bool> {
        if self.is_key_identitys().await? || self.bound_record_key().await?.is_some() {
            return Ok(false);
        }
        // Nobody makes one before the account has that. The other device may
        // have one that is not there: it is written after everything else.
        Ok(self.crypto.recovery_state().await? != RecoveryState::Disabled)
    }

    /// Sends the record key that this device keeps, if it keeps one, to
    /// `device` of the same account, which the identity has signed, with what
    /// goes along ([`HandOver`]). `false` when that device cannot get it now.
    pub(super) async fn give_record_key(&self, device: &DeviceId) -> Result<bool> {
        let Some(bound) = self.bound_record_key().await? else {
            return Ok(true);
        };
        let target = DeviceTarget {
            user_id: self.session_user()?,
            device_id: device.clone(),
        };
        let sent = self.send_record_key(&[target], bound).await?;
        Ok(sent.failed.is_empty())
    }

    /// Keeps the record key of the user's own backup, when it belongs to the
    /// identity whose private keys this device holds and none is kept yet.
    /// What secret storage has goes first where this device can open it.
    ///
    /// While it holds none, on the device of a regular account, the record key
    /// waits for the one that it belongs to, unless another does already: that
    /// came from secret storage or from another device.
    pub(super) async fn keep_record_key_of_backup(&self, bound: &BoundRecordKey) -> Result<()> {
        let mut memory = self.record_key.lock().await;
        let account = self.account().await?;
        let of_the_same = |offer: &HandOver| offer.bound.master_key == bound.master_key;
        match account.owner() {
            Some(owner) if owner.master_key == bound.master_key => {
                if self.own_record_key(&mut memory, &owner).await?.is_none() {
                    self.keep_record_key(&mut memory, &owner, &bound.key).await?;
                    self.send(IdentityEvent::RecordKeyChanged);
                }
                Ok(())
            }
            None if account.own.is_none() && !self.offered(&account.user).await?.iter().any(of_the_same) => {
                let bound = BoundRecordKey {
                    key: RecordKey::from_bytes(&bound.key.to_bytes()),
                    master_key: bound.master_key,
                };
                let storage_keys = StorageKeys::default();
                let handed = HandOver { bound, storage_keys };
                self.keep_offered(&mut memory, &account.user, handed).await
            }
            _ => Ok(()),
        }
    }

    /// The record key to use, once this device holds the private keys of the
    /// account's identity: for a key identity the one in the account's
    /// current secret storage, which this device then keeps, and when it
    /// cannot be read, or the phone is locked, the one kept; for a regular
    /// account always the one kept, since only what the user types opens its
    /// secret storage. `other` is the key ID a record names when the one used
    /// so far is another: secret storage is then read again, once for each.
    ///
    /// The identity of a regular account comes together with the record key,
    /// from wherever the user brings it. Once that is over and none came, none
    /// comes any more unless they do something else, so nobody waits for it.
    pub(super) async fn record_key(&self, other: Option<[u8; KID_BYTES]>) -> Result<RecordKeyInUse> {
        match self.record_key_by_now(other).await {
            Err(error) if error.code == codes::NO_RECORD_KEY && !self.is_key_identitys().await? => {
                // Until then it is not over: the identity comes first.
                let _one = self.recovering.lock().await;
                self.record_key_by_now(other).await
            }
            in_use => in_use,
        }
    }

    /// [`Self::record_key`] at this moment, whatever goes on.
    async fn record_key_by_now(&self, other: Option<[u8; KID_BYTES]>) -> Result<RecordKeyInUse> {
        let mut memory = self.record_key.lock().await;
        let account = self.account().await?;
        let kept = match account.owner() {
            Some(owner) if account.own.is_some() => return self.key_identitys(&mut memory, owner, other).await,
            Some(owner) => self.own_record_key(&mut memory, &owner).await?,
            None => None,
        };
        let current = false;
        match kept {
            Some(key) => Ok(RecordKeyInUse {
                user: account.user,
                key,
                current,
            }),
            None if account.master_key.is_some() => Err(no_record_key()),
            None if self.crypto.recovery_state().await? == RecoveryState::Disabled => Err(no_record_key()),
            None => Err(pending()),
        }
    }

    /// The record key to use on the device of the key identity `owner`.
    async fn key_identitys(
        &self,
        memory: &mut RecordKeyMemory,
        owner: Owner,
        other: Option<[u8; KID_BYTES]>,
    ) -> Result<RecordKeyInUse> {
        let user = owner.user.clone();
        let kept = self.kept_record_key(&owner).await?;
        let known = memory.current_for.as_ref() == Some(&owner);
        let again = other.filter(|kid| !memory.others.contains(kid));
        let kept = match kept {
            Some(key) if known && again.is_none() => {
                let current = true;
                return Ok(RecordKeyInUse { user, key, current });
            }
            // Too many: it cannot be told whether the one kept is current.
            Some(key) if known && memory.others.len() >= MAX_OTHER_KEYS => {
                let current = false;
                return Ok(RecordKeyInUse { user, key, current });
            }
            kept => kept,
        };
        let stored = match self.own_key().await.and_then(|key| key.recovery()) {
            Ok(recovery) => self.stored_record_key(&recovery).await,
            // The phone is locked, or nobody can read the seed any more.
            Err(error) => Err(error),
        };
        let failed = match stored {
            Ok(Stored::Key(bound)) if bound.master_key == owner.master_key => {
                let key = bound.key;
                if self.keep_record_key(memory, &owner, &key).await? {
                    self.send(IdentityEvent::RecordKeyChanged);
                }
                memory.current_for = Some(owner);
                memory.others.extend(again.filter(|kid| *kid != key.key_id()));
                let current = true;
                return Ok(RecordKeyInUse { user, key, current });
            }
            Ok(Stored::Key(_) | Stored::None) => return Err(no_record_key()),
            Ok(Stored::Newer) => self.update_needed(memory),
            // Until this device writes it anew.
            Ok(Stored::Damaged) => pending(),
            Err(error) if error.code == matrix_codes::RECOVERY_DISABLED => return Err(no_record_key()),
            Err(error) if is_not_readable(&error) => pending(),
            Err(error) => error,
        };
        let current = false;
        kept.map(|key| RecordKeyInUse { user, key, current }).ok_or(failed)
    }

    /// Another device of the account hands over the record key: only one may
    /// that the account's identity signed, whose private keys this device
    /// holds. The server can show another identity, and give the ID of a
    /// real device to one of its own. The message names that identity itself
    /// as well: one from before the account reset it, delivered only now, is
    /// from a device that the new identity signed too.
    ///
    /// While this device holds no identity of the account, it cannot tell:
    /// a new one gets the private keys a moment later. The message then waits
    /// in the archive. A key identity's device takes the record key from
    /// secret storage only, which it reads again.
    ///
    /// What the other device remembers of recovery keys and passwords has to
    /// wait as well: that one of them has recovered the identity which this
    /// device holds speaks for it, and a server must not have a say in that.
    pub(super) async fn on_record_key(&self, event: &ToDeviceEvent) -> Result<()> {
        if event.content.to_string().len() > MAX_OFFER_BYTES {
            return Ok(());
        }
        let Some(handed) = HandOver::from_content(&event.content) else {
            return Ok(());
        };
        let signed_by = event.sender_master_key.as_ref().and_then(master_key_bytes);
        if signed_by != Some(handed.bound.master_key) {
            return Ok(());
        }
        let mut memory = self.record_key.lock().await;
        let account = self.account().await?;
        if account.user != event.sender {
            return Ok(());
        }
        match account.owner() {
            Some(owner) if owner.master_key != handed.bound.master_key => {}
            Some(_) if account.own.is_some() => memory.current_for = None,
            None if account.own.is_some() => {}
            owner => {
                self.keep_offered(&mut memory, &account.user, handed).await?;
                if let Some(owner) = owner {
                    self.take_offers(&mut memory, &owner).await?;
                }
            }
        }
        Ok(())
    }

    /// With any other item of the sync loop: takes what waits in the archive
    /// once this device holds the identity it belongs to.
    pub(super) async fn take_offered(&self) -> Result<()> {
        // Held while secret storage is read, which takes a while. The next
        // item will do.
        let Some(mut memory) = self.record_key.try_lock() else {
            return Ok(());
        };
        if memory.none_offered == Some(self.session_user()?) {
            return Ok(());
        }
        let account = self.account().await?;
        if account.own.is_none() {
            match account.owner() {
                Some(owner) => return self.take_offers(&mut memory, &owner).await,
                None if self.offered(&account.user).await?.is_empty() => {}
                None => return Ok(()),
            }
        }
        memory.none_offered = Some(account.user);
        Ok(())
    }

    /// The logged-in account and the keys of it that this device holds.
    pub(super) async fn account(&self) -> Result<Account> {
        let user = self.session_user()?;
        // For any other account it does not matter what this device stores.
        let own = match contacts::root_id(&user) {
            Some(_) => self.own().await?.filter(|own| own.user_id == user),
            None => None,
        };
        // Asks no server: one that shows another identity makes the device
        // drop the private keys, and one that keeps a change to itself would
        // not tell.
        let master_key = match self.crypto.held_master_key().await? {
            Some(key) => {
                let key = master_key_bytes(&key);
                Some(key.ok_or_else(|| UsirError::internal("the master key is no Ed25519 key"))?)
            }
            None => None,
        };
        Ok(Account { user, own, master_key })
    }

    /// The record key this device keeps for `owner`, or one that was handed
    /// over before it held the identity of `owner`, which it keeps from now
    /// on.
    async fn own_record_key(&self, memory: &mut RecordKeyMemory, owner: &Owner) -> Result<Option<RecordKey>> {
        self.take_offers(memory, owner).await?;
        self.kept_record_key(owner).await
    }

    /// The record key in the archive, when it belongs to `owner`.
    async fn kept_record_key(&self, owner: &Owner) -> Result<Option<RecordKey>> {
        let Some(bytes) = self.archive.record(MODULE, &record_key_record(&owner.user)).await? else {
            return Ok(None);
        };
        let bytes = Zeroizing::new(bytes);
        let kept = bytes.split_first_chunk::<RECORD_KEY_BYTES>();
        let kept = kept.filter(|(_, keys)| *keys == owner.keys());
        Ok(kept.map(|(key, _)| RecordKey::from_bytes(key)))
    }

    /// Keeps `key` for `owner` in the archive. Answers whether the one kept
    /// before was another, or none.
    async fn keep_record_key(&self, memory: &mut RecordKeyMemory, owner: &Owner, key: &RecordKey) -> Result<bool> {
        // What was handed over came before this.
        self.take_offers(memory, owner).await?;
        self.replace_record_key(owner, key).await
    }

    async fn replace_record_key(&self, owner: &Owner, key: &RecordKey) -> Result<bool> {
        let kept = self.kept_record_key(owner).await?;
        if kept.is_some_and(|kept| kept.key_id() == key.key_id()) {
            return Ok(false);
        }
        let value = [key.to_bytes().as_slice(), &owner.keys()].concat();
        self.write_record(record_key_record(&owner.user), Some(value)).await?;
        Ok(true)
    }

    /// Now that this device holds the identity of `owner`: takes what waits
    /// for that, and lets go of what waits for others.
    async fn take_offers(&self, memory: &mut RecordKeyMemory, owner: &Owner) -> Result<()> {
        if memory.none_offered.as_ref() == Some(&owner.user) {
            return Ok(());
        }
        let offered = self.offered(&owner.user).await?;
        if !offered.is_empty() {
            let its_own = |offer: &HandOver| offer.bound.master_key == owner.master_key;
            if let Some(HandOver { bound, storage_keys }) = offered.into_iter().find(its_own) {
                // First, since whoever waits for the record key is done then.
                self.remember_keys(|keys| keys.join(storage_keys)).await?;
                if self.replace_record_key(owner, &bound.key).await? {
                    self.send(IdentityEvent::RecordKeyChanged);
                }
            }
            self.write_record(offered_record(&owner.user), None).await?;
        }
        memory.none_offered = Some(owner.user.clone());
        Ok(())
    }

    /// What waits for `user`.
    pub(super) async fn offered(&self, user: &UserId) -> Result<Vec<HandOver>> {
        let offered = self.archive.record(MODULE, &offered_record(user)).await?;
        let offered = Zeroizing::new(offered.unwrap_or_default());
        let offered: Vec<Json> = serde_json::from_slice(&offered).unwrap_or_default();
        Ok(offered.iter().filter_map(HandOver::from_content).collect())
    }

    /// Lets `handed` wait until this device holds an identity of the account.
    /// What is remembered with the same one already stays with it.
    async fn keep_offered(&self, memory: &mut RecordKeyMemory, user: &UserId, mut handed: HandOver) -> Result<()> {
        memory.none_offered = None;
        let mut offered = self.offered(user).await?;
        let its_own = |other: &HandOver| other.bound.master_key == handed.bound.master_key;
        if let Some(at) = offered.iter().position(its_own) {
            let before = offered.remove(at).storage_keys;
            handed.storage_keys = handed.storage_keys.join(before);
        }
        offered.push(handed);
        let first = offered.len().saturating_sub(MAX_OFFERED);
        let offered: Vec<Json> = offered[first..].iter().map(HandOver::to_content).collect();
        let value = serde_json::to_vec(&offered).expect("what is handed over is JSON");
        self.write_record(offered_record(user), Some(value)).await
    }

    /// The record key in secret storage under the key that `recovery` opens.
    async fn stored_record_key(&self, recovery: &RecoverySecret) -> Result<Stored> {
        let secret = match self.crypto.secret(recovery, RECORD_KEY_SECRET).await {
            Err(error) if error.code == matrix_codes::RECOVERY_INCOMPLETE => return Ok(Stored::Damaged),
            secret => secret?,
        };
        let secret = secret.as_ref().map(|secret| std::str::from_utf8(secret.expose()));
        let Some(Ok(secret)) = secret else {
            return Ok(Stored::None);
        };
        Ok(match BoundRecordKey::read_secret(secret) {
            Ok(bound) => Stored::Key(bound),
            Err(RecordKeyError::UnsupportedVersion) => Stored::Newer,
            Err(_) => Stored::None,
        })
    }

    /// Writes `bound` into secret storage, whose default key `recovery` has
    /// to open. What was replaced on another device, a retired seed or an
    /// earlier password, opens only what is still there from before.
    async fn store_record_key(&self, recovery: &RecoverySecret, bound: &BoundRecordKey) -> Result<()> {
        let mut secret = bound.to_secret();
        let secret = SecretBytes::new(std::mem::take(&mut *secret).into_bytes());
        self.crypto.set_secret(recovery, RECORD_KEY_SECRET, &secret).await
    }

    /// Keeps the record key of `account` that secret storage holds under the
    /// key that `recovery` opens. `false` when it holds none, a damaged one,
    /// or one from before the account reset its identity: whoever took a phone
    /// away has that one as well, and the storage and its key may be the same
    /// as then.
    async fn take_stored(
        &self,
        memory: &mut RecordKeyMemory,
        account: &Account,
        recovery: &RecoverySecret,
    ) -> Result<bool> {
        let bound = match self.stored_record_key(recovery).await? {
            Stored::Key(bound) => bound,
            Stored::Newer => return Err(self.update_needed(memory)),
            Stored::Damaged | Stored::None => return Ok(false),
        };
        let owner = account.owner().ok_or_else(not_held)?;
        if bound.master_key != owner.master_key {
            return Ok(false);
        }
        if self.keep_record_key(memory, &owner, &bound.key).await? {
            self.send(IdentityEvent::RecordKeyChanged);
        }
        memory.current_for = Some(owner);
        Ok(true)
    }

    /// A newer version of the app wrote the record key in secret storage:
    /// this one waits, and asks for an update once.
    fn update_needed(&self, memory: &mut RecordKeyMemory) -> UsirError {
        if !std::mem::replace(&mut memory.update_needed, true) {
            self.send(IdentityEvent::UpdateNeeded);
        }
        pending()
    }

    /// Hands the record key just stored to the account's other devices that
    /// its identity signed. One that misses it takes the key from secret
    /// storage.
    async fn hand_over_record_key(&self, user: &UserId, bound: BoundRecordKey) -> Result<()> {
        let master_key = MasterKey::new(encode_master_key(&bound.master_key));
        let this = self.matrix.session().map(|session| session.device_id);
        let targets: Vec<DeviceTarget> = self
            .matrix
            .devices(user)
            .await?
            .into_iter()
            .filter(|device| device.signed_by.as_ref() == Some(&master_key) && Some(&device.device_id) != this.as_ref())
            .map(|device| DeviceTarget {
                user_id: device.user_id,
                device_id: device.device_id,
            })
            .collect();
        if targets.is_empty() {
            return Ok(());
        }
        self.send_record_key(&targets, bound).await.map(drop)
    }

    /// Sends the record key to `targets`, devices of the account. Those that
    /// the identity it goes with has not signed do not get it.
    async fn send_record_key(&self, targets: &[DeviceTarget], bound: BoundRecordKey) -> Result<ToDeviceReport> {
        let master_key = MasterKey::new(encode_master_key(&bound.master_key));
        // What the user has only typed stays on this phone.
        let [storage_keys, _] = self.storage_keys().await?.apart();
        let content = HandOver { bound, storage_keys }.to_content();
        self.matrix
            .send_to_device(RECORD_KEY_MESSAGE, targets, &master_key, content)
            .await
    }
}

fn pending() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        codes::RECORD_KEY_PENDING,
        "this device has not received the record key yet",
    )
}

fn no_record_key() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        codes::NO_RECORD_KEY,
        "the account has no record key",
    )
}

pub(super) fn not_held() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_NOT_HELD,
        "this device does not hold the account's cross-signing keys",
    )
}
