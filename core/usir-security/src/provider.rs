// SPDX-License-Identifier: AGPL-3.0-only

//! The real [`IdentityProvider`] of one device (WP4).
//!
//! The formats and rules are those of `contracts/formats/identity.md` and
//! `sealed-record.md`; this module connects them to the device's storage and
//! to the servers:
//!
//! - the seed, the account and the rotation chain of this device's key
//!   identity are one secret in the platform's secure storage
//!   ([`SecretStore`]), which works before there is an account. The seed is
//!   read only to sign or to open secret storage and wiped right after;
//! - what is remembered about contacts, the last check of each, the
//!   declaration this device signed last and the record key it keeps are
//!   records of the module `identity` in the local [`Archive`]. Every change
//!   reads, decides ([`contacts`](crate::contacts)) and writes in one
//!   transaction, one after the other;
//! - declarations are profile fields ([`MatrixGateway::profile_field`]), and
//!   master keys, secret storage and user signatures come from the
//!   [`CryptoGateway`].
//!
//! It runs nothing in the background: whoever runs the sync loop passes
//! every [`SyncItem`] to [`DeviceIdentity::handle`].
//!
//! Not here yet: rotating the key and restoring one that was rotated, which
//! need more steps from C2; the rotation notice; handing the record key to a
//! device that this one just verified, which comes with the verification of
//! devices; and [`IdentityEvent::DevicesChanged`], which C2 does not report
//! yet.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD_INDIFFERENT;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use futures::future::join_all;
use futures::lock::Mutex as AsyncMutex;
use futures::stream::{BoxStream, StreamExt};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value as Json, json};
use usir_types::archive::Mutation;
use usir_types::crypto::{OwnCrossSigning, RecoverySecret, RecoveryState};
use usir_types::error::codes as client_codes;
use usir_types::identity::{
    IdentityCheck, IdentityEvent, IdentityProvider, IdentityPublicKey, IdentityVerdict, Mnemonic, MnemonicLanguage,
    NewKeyIdentity, OwnDeclaration, OwnKeyIdentity, ReauthPurpose, RecordOutcome, RecordedIdentity, ScannedIdentity,
    ShownIdentity, Unsealed, codes,
};
use usir_types::matrix::{DeviceTarget, SyncItem, ToDeviceEvent, codes as matrix_codes};
use usir_types::{
    Archive, Clock, CryptoGateway, ErrorKind, MasterKey, MatrixGateway, Result, Rng, RoomId, SecretBytes, SecretStore,
    Timestamp, UserId, UsirError,
};
use zeroize::Zeroizing;

use crate::canonical_json::Value;
use crate::contacts::{self, Contact, Declared, Fetched};
use crate::declaration::{self, DAY_MS, DeclarationError, MasterSigningKey};
use crate::mnemonic::{self, Language, MnemonicError};
use crate::own::{self, Own, OwnKey};
use crate::own_chain::{IDENTITY_CHAIN_SECRET, read_identity_chain};
use crate::sealed::{self, KID_BYTES, OpenError, RECORD_KEY_BYTES, RecordKey, SealError};
use crate::seed::IdentitySeed;
use crate::signing::PublicKey;
use crate::{b64, key_login, key_reauth};

/// The profile field that holds an account's identity declaration.
const DECLARATION_FIELD: &str = "org.usir.identity";
/// The secret of Matrix secret storage that holds the record key.
const RECORD_KEY_SECRET: &str = "org.usir.record_key";
/// The to-device message that hands the record key to another device of the
/// account.
const RECORD_KEY_MESSAGE: &str = "org.usir.device.record_key";
/// The module of this crate's records in the archive.
const MODULE: &str = "identity";
/// The record of the declaration this device signed last, as canonical JSON.
const DECLARATION_RECORD: &str = "declaration";
/// The most other record keys that secret storage is read again for in one
/// run: a server can make up as many as it likes.
const MAX_OTHER_KEYS: usize = 16;

/// The [`IdentityProvider`] of one device.
pub struct DeviceIdentity {
    matrix: Arc<dyn MatrixGateway>,
    crypto: Arc<dyn CryptoGateway>,
    secrets: Arc<dyn SecretStore>,
    archive: Arc<dyn Archive>,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    /// The public part of the key identity, once it was read from the secure
    /// storage. Held while the key identity changes.
    own: AsyncMutex<Option<Option<Arc<Own>>>>,
    /// One at a time: signing and publishing a declaration.
    publishing: AsyncMutex<()>,
    /// One at a time: reading what is remembered, deciding and writing it.
    remembering: AsyncMutex<()>,
    /// One check of an account at a time, so that what was fetched first is
    /// also applied first.
    checking: Mutex<HashMap<UserId, Arc<AsyncMutex<()>>>>,
    /// Held while the record key is read or changes.
    record_key: AsyncMutex<RecordKeyMemory>,
    subscribers: Mutex<Vec<UnboundedSender<IdentityEvent>>>,
}

/// What this run of the app knows about the record key in the archive.
#[derive(Default)]
struct RecordKeyMemory {
    /// The key identity's account and current key that the record key in the
    /// archive was read for from the account's current secret storage.
    /// Opening secret storage takes a phone up to a second, so it is read
    /// once, and again when a record names another key.
    current_for: Option<Owner>,
    /// The IDs of other record keys that records name and that secret
    /// storage did not have when it was read because of them: not read again
    /// for the same. At most [`MAX_OTHER_KEYS`].
    others: HashSet<[u8; KID_BYTES]>,
}

/// The account a record key belongs to and, on the device of a key identity,
/// its current key (`sealed-record.md`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Owner {
    user: UserId,
    current_key: Option<IdentityPublicKey>,
}

/// The record key to seal and open with.
struct RecordKeyInUse {
    user: UserId,
    key: RecordKey,
    /// It is the one in the account's current secret storage; otherwise it
    /// may be out of date.
    current: bool,
}

/// What secret storage says about the record key.
enum StoredRecordKey {
    Key(RecordKey),
    /// The account has none, or no secret storage.
    None,
    /// This device's seed does not open it.
    NotOpened,
    /// It could not be read now.
    Failed(UsirError),
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl DeviceIdentity {
    /// The provider of the device whose session `matrix` and `crypto` are,
    /// with the key identity in `secrets` and what it remembers in
    /// `archive`.
    pub fn new(
        matrix: Arc<dyn MatrixGateway>,
        crypto: Arc<dyn CryptoGateway>,
        secrets: Arc<dyn SecretStore>,
        archive: Arc<dyn Archive>,
        clock: Arc<dyn Clock>,
        rng: Arc<dyn Rng>,
    ) -> Self {
        Self {
            matrix,
            crypto,
            secrets,
            archive,
            clock,
            rng,
            own: AsyncMutex::default(),
            publishing: AsyncMutex::default(),
            remembering: AsyncMutex::default(),
            checking: Mutex::default(),
            record_key: AsyncMutex::default(),
            subscribers: Mutex::default(),
        }
    }

    /// Takes one item of the sync loop: a record key that another device of
    /// the account hands over. Everything else is ignored.
    ///
    /// Fails when the account's cross-signing cannot be asked for or the
    /// archive cannot be written; the item is lost then, and the record key
    /// comes with the recovery key or the recovery password.
    pub async fn handle(&self, item: &SyncItem) -> Result<()> {
        match item {
            SyncItem::ToDevice(event) if event.event_type == RECORD_KEY_MESSAGE => self.on_record_key(event).await,
            _ => Ok(()),
        }
    }

    fn send(&self, event: IdentityEvent) {
        lock(&self.subscribers).retain(|subscriber| subscriber.unbounded_send(event.clone()).is_ok());
    }

    fn session_user(&self) -> Result<UserId> {
        self.matrix
            .session()
            .map(|session| session.user_id)
            .ok_or_else(|| UsirError::new(ErrorKind::Unauthorized, client_codes::NO_SESSION, "not logged in"))
    }

    // -----------------------------------------------------------------------
    // The archive

    /// A record of this module.
    async fn stored<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let Some(bytes) = self.archive.record(MODULE, key).await? else {
            return Ok(None);
        };
        // Never taken for nothing remembered: that would be a first sight.
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| UsirError::internal("what the archive remembers cannot be read"))
    }

    async fn write_record(&self, key: String, value: Option<Vec<u8>>) -> Result<()> {
        let module = MODULE.to_owned();
        self.archive
            .commit(vec![Mutation::SetRecord { module, key, value }])
            .await
            .map(drop)
    }

    /// Everything remembered about `user`.
    async fn contact(&self, user: &UserId) -> Result<Contact> {
        let mut contact = Contact::new(user.clone());
        if let Some(root) = contacts::root_id(user) {
            contact.root = self.stored(&root_record(root)).await?;
            contact.scan = self.stored(&scan_record(root)).await?;
        } else {
            contact.accepted = self.stored(&accepted_record(user)).await?;
        }
        contact.in_person = self.stored(&in_person_record(user)).await?;
        contact.last = self.stored(&check_record(user)).await?;
        Ok(contact)
    }

    /// Changes what is remembered about `user` with `change`, in one
    /// transaction, and then sends the event it gives. Nothing changes when
    /// it fails.
    async fn remember<T>(
        &self,
        user: &UserId,
        change: impl FnOnce(&mut Contact) -> Result<(T, Option<IdentityEvent>)> + Send,
    ) -> Result<T> {
        let _one = self.remembering.lock().await;
        let before = self.contact(user).await?;
        let mut after = before.clone();
        let (result, event) = change(&mut after)?;
        let mut mutations = Vec::new();
        if let Some(root) = contacts::root_id(user) {
            put_changed(&mut mutations, root_record(root), &before.root, &after.root);
            put_changed(&mut mutations, scan_record(root), &before.scan, &after.scan);
        }
        let accepted = accepted_record(user);
        put_changed(&mut mutations, accepted, &before.accepted, &after.accepted);
        put_changed(
            &mut mutations,
            in_person_record(user),
            &before.in_person,
            &after.in_person,
        );
        put_changed(&mut mutations, check_record(user), &before.last, &after.last);
        if !mutations.is_empty() {
            self.archive.commit(mutations).await?;
        }
        if let Some(event) = event {
            self.send(event);
        }
        Ok(result)
    }

    // -----------------------------------------------------------------------
    // This device's key identity

    /// The key identity in the secure storage, with its seed.
    async fn read_own_key(&self) -> Result<Option<OwnKey>> {
        let secret = self.secrets.get(own::SECRET_NAME).await?;
        secret.map(|secret| OwnKey::from_secret(&secret)).transpose()
    }

    /// The public part of this device's key identity, from memory once it
    /// was read.
    async fn own(&self) -> Result<Option<Arc<Own>>> {
        let mut known = self.own.lock().await;
        self.own_of(&mut known).await
    }

    async fn own_of(&self, known: &mut Option<Option<Arc<Own>>>) -> Result<Option<Arc<Own>>> {
        if let Some(own) = known {
            return Ok(own.clone());
        }
        let own = self.read_own_key().await?.map(|key| Arc::new(key.own));
        *known = Some(own.clone());
        Ok(own)
    }

    /// This device's key identity with its seed; `NO_KEY_IDENTITY` without
    /// one.
    async fn own_key(&self) -> Result<OwnKey> {
        self.read_own_key().await?.ok_or_else(no_key_identity)
    }

    /// Keeps `key` as this device's key identity.
    async fn keep_own_key(&self, known: &mut Option<Option<Arc<Own>>>, key: &OwnKey) -> Result<()> {
        // Read again the next time: a call that fails may have stored it.
        *known = None;
        self.secrets.put(own::SECRET_NAME, key.to_secret()).await
    }

    /// The key identity, when the logged-in account is its account.
    async fn own_session(&self) -> Result<Arc<Own>> {
        let own = self.own().await?.ok_or_else(no_key_identity)?;
        if self.session_user()? != own.user_id {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::OTHER_ACCOUNT,
                "logged in to another account than the key identity's",
            ));
        }
        Ok(own)
    }

    // -----------------------------------------------------------------------
    // Declarations

    /// The declaration in the profile of `user`.
    async fn published(&self, user: &UserId) -> Result<Option<Json>> {
        self.matrix.profile_field(user, DECLARATION_FIELD).await
    }

    /// The declaration this device signed last.
    async fn last_signed(&self) -> Result<Option<Value>> {
        let text = self.archive.record(MODULE, DECLARATION_RECORD).await?;
        Ok(text
            .and_then(|text| String::from_utf8(text).ok())
            .and_then(|text| crate::canonical_json::parse(&text).ok()))
    }

    /// The declaration this device signed last, when it still fits: it is of
    /// the current chain and binds `master_key`, the account's, which this
    /// device holds.
    async fn fitting(&self, own: &Own, master_key: &PublicKey) -> Result<Option<Value>> {
        let last = self.last_signed().await?;
        Ok(last.filter(|last| {
            declaration::verify_declaration(last, own.user_id.as_str(), master_key)
                .is_ok_and(|declaration| declaration.keys == own.chain.keys())
        }))
    }

    /// The private key of the account's master key `master_key`, from secret
    /// storage under the key that `recovery` opens. `None` when it is not
    /// there: for an identity that rotated its key, cross-signing was not
    /// reset since (`identity.md`, "发布身份声明", condition 4), or the
    /// server hides it.
    async fn master_signing_key(
        &self,
        recovery: &RecoverySecret,
        master_key: &PublicKey,
    ) -> Result<Option<MasterSigningKey>> {
        let secret = match self.crypto.cross_signing_master_secret(recovery).await {
            Ok(secret) => secret,
            Err(error) if is_not_readable(&error) => None,
            Err(error) => return Err(error),
        };
        let key = secret
            .as_ref()
            .and_then(|secret| std::str::from_utf8(secret.expose()).ok())
            .and_then(MasterSigningKey::from_secret);
        // C2 compared it with the server's already.
        Ok(key.filter(|key| key.public_key() == *master_key))
    }

    /// Makes sure that the secret `org.usir.identity_chain` holds the chain
    /// of `own`, where a phone restored with the mnemonic looks for it. One
    /// that a newer version of the app wrote stays as it is.
    async fn store_chain(&self, own: &Own, recovery: &RecoverySecret) -> Result<()> {
        let Some(text) = own.chain.to_secret() else {
            return Ok(());
        };
        let stored = match self.crypto.secret(recovery, IDENTITY_CHAIN_SECRET).await {
            Ok(secret) => secret,
            Err(error) if is_not_readable(&error) => None,
            Err(error) => return Err(error),
        };
        let stored = stored
            .as_ref()
            .and_then(|secret| std::str::from_utf8(secret.expose()).ok())
            .map(|text| read_identity_chain(text, own.user_id.as_str(), &own.chain.current_key()));
        match stored {
            Some(Ok(chain)) if chain == own.chain => return Ok(()),
            Some(Err(DeclarationError::UnsupportedVersion)) => {
                self.send(IdentityEvent::UpdateNeeded);
                return Ok(());
            }
            _ => {}
        }
        let value = SecretBytes::new(text.into_bytes());
        self.crypto.set_secret(recovery, IDENTITY_CHAIN_SECRET, &value).await
    }

    /// The `ts` of a new declaration: the start of the day (UTC), so that it
    /// does not tell when the key was rotated, but later than every
    /// declaration this key identity made before, so that contacts can tell
    /// an old one shown again. Those are the one this device signed last and
    /// one of the current chain in the profile, which only the current key
    /// signs: nobody else can move it.
    async fn next_ts(&self, own: &Own) -> Result<Timestamp> {
        let user = own.user_id.as_str();
        let last = self.last_signed().await?;
        let last = last.and_then(|last| declaration::signed_ts(&last, user).ok());
        let published = self.published(&own.user_id).await?;
        let published = published
            .and_then(|json| Value::from_json(&json))
            .and_then(|value| declaration::signed_ts(&value, user).ok())
            .filter(|(keys, _)| keys == own.chain.keys());
        let now = self.clock.now().as_millis();
        let today = now - now.rem_euclid(DAY_MS);
        let previous = last.into_iter().chain(published).map(|(_, ts)| ts).max();
        Ok(Timestamp::from_millis(
            previous.map_or(today, |previous| today.max(previous.saturating_add(1))),
        ))
    }

    /// Signs a new declaration of the current chain that binds `master_key`,
    /// which this device holds, and keeps it.
    async fn sign_declaration(&self, own: &Own, master_key: &PublicKey) -> Result<Value> {
        let recovery = self.recovery_secret().await?;
        let mut master = self.master_signing_key(&recovery, master_key).await?;
        if master.is_none() {
            if own.is_rotated() {
                return Err(not_reset());
            }
            // Not written yet, or the server hides it: this device holds it.
            self.crypto.enable_recovery(&recovery).await?;
            master = self.master_signing_key(&recovery, master_key).await?;
        }
        let master = master.ok_or_else(|| {
            UsirError::new(
                ErrorKind::Unavailable,
                matrix_codes::RECOVERY_INCOMPLETE,
                "secret storage does not show the master key just written",
            )
        })?;
        let ts = self.next_ts(own).await?;
        self.store_chain(own, &recovery).await?;
        let key = self.own_key().await?;
        if key.own != *own {
            return Err(UsirError::internal("the key identity changed while signing"));
        }
        let declaration = declaration::declaration(
            &key.seed.identity_key(),
            &own.chain.root_key(),
            own.chain.statements().to_vec(),
            own.server_name(),
            &master,
            master_key,
            ts,
        )
        .map_err(|error| UsirError::internal(format!("the identity declaration was not signed: {error}")))?;
        let text = declaration
            .to_canonical()
            .map_err(|_| UsirError::internal("the identity declaration is not canonical JSON"))?;
        self.write_record(DECLARATION_RECORD.to_owned(), Some(text.into_bytes()))
            .await?;
        Ok(declaration)
    }

    // -----------------------------------------------------------------------
    // Contacts

    fn check_lock(&self, user: &UserId) -> Arc<AsyncMutex<()>> {
        let mut checking = lock(&self.checking);
        checking.retain(|_, lock| Arc::strong_count(lock) > 1);
        checking.entry(user.clone()).or_default().clone()
    }

    /// Fetches what a check of `user` needs.
    async fn fetch(&self, user: &UserId, others_rechecked: bool) -> Result<Fetched> {
        // The master key first: a contact that resets cross-signing changes
        // it before the declaration.
        let mut peer = self.crypto.fetch_peer_cross_signing(user).await?;
        let mut declaration = Declared::Missing;
        if contacts::root_id(user).is_some()
            && let Some(json) = self.published(user).await?
        {
            declaration = read_declaration(&json, user, peer.master_key.as_ref());
            if declaration == invalid(DeclarationError::MasterKeyMismatch) {
                // It may have changed between the two requests.
                peer = self.crypto.fetch_peer_cross_signing(user).await?;
                declaration = read_declaration(&json, user, peer.master_key.as_ref());
            }
        }
        Ok(Fetched {
            master_key: peer.master_key,
            verified: peer.verified,
            declaration,
            others_rechecked,
        })
    }

    /// One account's check, without checking other accounts first.
    async fn check_account(&self, user: &UserId, others_rechecked: bool) -> Result<IdentityCheck> {
        let one = self.check_lock(user);
        let _one = one.lock().await;
        let fetched = self.fetch(user, others_rechecked).await?;
        self.remember(user, |contact| Ok(contact.check(fetched))).await
    }

    // -----------------------------------------------------------------------
    // The record key

    /// The logged-in account and, when it is this device's key identity, its
    /// public part.
    async fn record_key_owner(&self) -> Result<(Owner, Option<Arc<Own>>)> {
        let user = self.session_user()?;
        let own = self.own().await?.filter(|own| own.user_id == user);
        let current_key = own.as_ref().map(|own| own.current_key());
        Ok((Owner { user, current_key }, own))
    }

    /// The record key in the archive, when it belongs to `owner`: after a
    /// rotation it does not.
    async fn kept_record_key(&self, owner: &Owner) -> Result<Option<RecordKey>> {
        let Some(bytes) = self.archive.record(MODULE, &record_key_record(&owner.user)).await? else {
            return Ok(None);
        };
        let bytes = Zeroizing::new(bytes);
        let current_key = owner.current_key.as_ref().map_or("", |key| key.as_str());
        Ok(bytes
            .split_first_chunk::<RECORD_KEY_BYTES>()
            .filter(|(_, of)| *of == current_key.as_bytes())
            .map(|(key, _)| RecordKey::from_bytes(key)))
    }

    /// Keeps `key` for `owner` in the archive.
    async fn keep_record_key(&self, owner: &Owner, key: &RecordKey) -> Result<()> {
        let kept = self.kept_record_key(owner).await?;
        if kept.is_some_and(|kept| kept.key_id() == key.key_id()) {
            return Ok(());
        }
        let secret = key.to_bytes();
        let current_key = owner.current_key.as_ref().map_or("", |key| key.as_str());
        let value = [secret.as_slice(), current_key.as_bytes()].concat();
        self.write_record(record_key_record(&owner.user), Some(value)).await
    }

    /// The record key in secret storage under the key that `recovery` opens.
    async fn stored_record_key(&self, recovery: &RecoverySecret) -> Result<Option<RecordKey>> {
        let secret = self.crypto.secret(recovery, RECORD_KEY_SECRET).await?;
        Ok(secret
            .as_ref()
            .and_then(|secret| std::str::from_utf8(secret.expose()).ok())
            .and_then(RecordKey::from_secret))
    }

    /// The record key in the secret storage that this device's seed opens.
    async fn own_stored_record_key(&self) -> Result<StoredRecordKey> {
        let recovery = self.recovery_secret().await?;
        Ok(match self.stored_record_key(&recovery).await {
            Ok(Some(key)) => StoredRecordKey::Key(key),
            Ok(None) => StoredRecordKey::None,
            Err(error) if error.code == matrix_codes::RECOVERY_DISABLED => StoredRecordKey::None,
            Err(error) if is_not_readable(&error) => StoredRecordKey::NotOpened,
            Err(error) => StoredRecordKey::Failed(error),
        })
    }

    /// The record key to use: for a key identity the one in the account's
    /// current secret storage, which this device then keeps, and when it
    /// cannot be read the one kept; for a regular account always the one
    /// kept, since only what the user types opens its secret storage.
    /// `other` is the key ID a record names when the one used so far is
    /// another: secret storage is then read again, once for each.
    async fn record_key(&self, other: Option<[u8; KID_BYTES]>) -> Result<RecordKeyInUse> {
        let mut memory = self.record_key.lock().await;
        let (owner, own) = self.record_key_owner().await?;
        let user = owner.user.clone();
        let kept = self.kept_record_key(&owner).await?;
        let pending = || {
            UsirError::new(
                ErrorKind::NotFound,
                codes::RECORD_KEY_PENDING,
                "this device has not received the record key yet",
            )
        };
        if own.is_none() {
            let current = false;
            return match kept {
                Some(key) => Ok(RecordKeyInUse { user, key, current }),
                None if self.crypto.recovery_state().await? == RecoveryState::Disabled => Err(no_record_key()),
                None => Err(pending()),
            };
        }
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
        let failed = match self.own_stored_record_key().await? {
            StoredRecordKey::Key(key) => {
                self.keep_record_key(&owner, &key).await?;
                memory.current_for = Some(owner);
                memory.others.extend(again.filter(|kid| *kid != key.key_id()));
                let current = true;
                return Ok(RecordKeyInUse { user, key, current });
            }
            StoredRecordKey::None => return Err(no_record_key()),
            StoredRecordKey::NotOpened => pending(),
            StoredRecordKey::Failed(error) => error,
        };
        let current = false;
        kept.map(|key| RecordKeyInUse { user, key, current }).ok_or(failed)
    }

    /// The account's master key, when this device holds its private keys.
    /// Without them it only knows the master key that the server shows.
    async fn held_identity(&self) -> Result<Option<MasterKey>> {
        let own = self.crypto.own_cross_signing().await?;
        Ok(held_master_key(&own).ok().and(own.master_key))
    }

    /// Hands the record key just stored to the account's other devices that
    /// its identity signed. One that misses it takes the key from secret
    /// storage.
    async fn hand_over_record_key(&self, user: &UserId, key: &RecordKey) -> Result<()> {
        let Some(master_key) = self.held_identity().await? else {
            return Ok(());
        };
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
        let content = json!({ "v": 1, "record_key": key.to_secret().as_str() });
        self.matrix
            .send_to_device(RECORD_KEY_MESSAGE, &targets, &master_key, content)
            .await
            .map(drop)
    }

    /// Another device of the account hands over the record key: only one may
    /// that the account's identity signed, whose private keys this device
    /// holds. The server can show another identity, and give the ID of a
    /// real device to one of its own. A key identity's device takes the key
    /// from secret storage only, which it reads again.
    async fn on_record_key(&self, event: &ToDeviceEvent) -> Result<()> {
        let key = event
            .content
            .as_object()
            .filter(|content| content.get("v").and_then(Json::as_i64) == Some(1))
            .and_then(|content| content.get("record_key")?.as_str())
            .and_then(RecordKey::from_secret);
        let (Some(key), Some(signed_by)) = (key, &event.sender_master_key) else {
            return Ok(());
        };
        let (owner, own) = self.record_key_owner().await?;
        if owner.user != event.sender || self.held_identity().await?.as_ref() != Some(signed_by) {
            return Ok(());
        }
        let mut memory = self.record_key.lock().await;
        if own.is_some() {
            memory.current_for = None;
            return Ok(());
        }
        self.keep_record_key(&owner, &key).await
    }
}

#[async_trait]
impl IdentityProvider for DeviceIdentity {
    async fn create_key_identity(&self, server_name: &str, language: MnemonicLanguage) -> Result<NewKeyIdentity> {
        let key = OwnKey::unrotated(IdentitySeed::generate(&*self.rng), server_name)
            .map_err(|error| UsirError::invalid_input(format!("no account ID on this server name: {error}")))?;
        let mut known = self.own.lock().await;
        if self.own_of(&mut known).await?.is_some() {
            return Err(key_identity_exists());
        }
        self.keep_own_key(&mut known, &key).await?;
        let mut words = mnemonic::to_text(&key.seed, word_list(language));
        Ok(NewKeyIdentity {
            identity: key.own.identity(),
            mnemonic: Mnemonic::new(language, std::mem::take(&mut *words)),
        })
    }

    async fn restore_key_identity(&self, mnemonic: &str, server_name: &str) -> Result<OwnKeyIdentity> {
        let (_, seed) = mnemonic::parse(mnemonic).map_err(|error| {
            let code = match error {
                MnemonicError::WrongWordCount => codes::MNEMONIC_WORD_COUNT,
                MnemonicError::UnknownWord => codes::MNEMONIC_UNKNOWN_WORD,
                MnemonicError::BadChecksum => codes::MNEMONIC_CHECKSUM,
            };
            UsirError::new(ErrorKind::InvalidInput, code, "the mnemonic cannot be read")
        })?;
        let key = OwnKey::unrotated(seed, server_name)
            .map_err(|error| UsirError::invalid_input(format!("no account ID on this server name: {error}")))?;
        let mut known = self.own.lock().await;
        match self.own_of(&mut known).await? {
            Some(own) if *own == key.own => Ok(own.identity()),
            Some(_) => Err(key_identity_exists()),
            None => {
                self.keep_own_key(&mut known, &key).await?;
                Ok(key.own.identity())
            }
        }
    }

    async fn own_key_identity(&self) -> Result<Option<OwnKeyIdentity>> {
        Ok(self.own().await?.map(|own| own.identity()))
    }

    async fn recovery_secret(&self) -> Result<RecoverySecret> {
        self.own_key().await?.recovery()
    }

    async fn forget_key_identity(&self) -> Result<()> {
        let mut known = self.own.lock().await;
        let Some(own) = self.own_of(&mut known).await? else {
            return Ok(());
        };
        if self
            .matrix
            .session()
            .is_some_and(|session| session.user_id == own.user_id)
        {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::KEY_IDENTITY_IN_USE,
                "logged in to the key identity's account",
            ));
        }
        // The seed last: a call that failed halfway can be repeated as long
        // as it is there.
        self.write_record(DECLARATION_RECORD.to_owned(), None).await?;
        self.write_record(record_key_record(&own.user_id), None).await?;
        *known = None;
        self.secrets.delete(own::SECRET_NAME).await
    }

    async fn sign_key_login(&self, challenge: &[u8; 32]) -> Result<Json> {
        let key = self.own_key().await?;
        key_login::key_login(
            &key.seed.identity_key(),
            key.own.server_name(),
            challenge,
            self.clock.now(),
        )
        .map(|signature| signature.to_json())
        .map_err(|error| UsirError::internal(format!("no key-login signature: {error}")))
    }

    async fn sign_key_reauth(&self, reauth_id: &[u8; 32], purpose: ReauthPurpose) -> Result<Json> {
        let key = self.own_key().await?;
        key_reauth::key_reauth(
            &key.seed.identity_key(),
            key.own.server_name(),
            reauth_id,
            purpose,
            self.clock.now(),
        )
        .map(|signature| signature.to_json())
        .map_err(|error| UsirError::internal(format!("no second-verification signature: {error}")))
    }

    async fn publish_declaration(&self) -> Result<()> {
        let _one = self.publishing.lock().await;
        let own = self.own_session().await?;
        let master_key = held_master_key(&self.crypto.own_cross_signing().await?)?;
        let declaration = match self.fitting(&own, &master_key).await? {
            Some(last) => last,
            None => self.sign_declaration(&own, &master_key).await?,
        }
        .to_json();
        self.matrix
            .set_profile_field(DECLARATION_FIELD, Some(declaration.clone()))
            .await?;
        if self.published(&own.user_id).await?.as_ref() != Some(&declaration) {
            return Err(UsirError::new(
                ErrorKind::Unavailable,
                codes::DECLARATION_NOT_KEPT,
                "the profile does not show the declaration written",
            ));
        }
        Ok(())
    }

    async fn check_own_declaration(&self) -> Result<OwnDeclaration> {
        let _one = self.publishing.lock().await;
        let own = self.own_session().await?;
        let cross_signing = self.crypto.own_cross_signing().await?;
        let master_key = cross_signing.master_key.as_ref().and_then(master_key_bytes);
        // The declaration in the profile when it checks out, whatever master
        // key it names.
        let published = self
            .published(&own.user_id)
            .await?
            .and_then(|json| Value::from_json(&json))
            .and_then(|value| declaration::verify_but_master_key(&value, own.user_id.as_str()).ok());
        let keys = own.chain.keys();
        // First what someone else signed: publishing would cover it up.
        if let Some(published) = &published {
            if published.keys.len() > keys.len() && published.keys.starts_with(keys) {
                return Ok(OwnDeclaration::Leaked);
            }
            if !keys.starts_with(&published.keys) {
                return Ok(OwnDeclaration::Foreign {
                    names_master_key: master_key == Some(published.cross_signing_master_key),
                });
            }
        }
        let master_key = match held_master_key(&cross_signing) {
            Ok(master_key) => master_key,
            Err(error) if error.code == codes::NO_CROSS_SIGNING => return Ok(OwnDeclaration::NoCrossSigning),
            Err(error) if error.code == codes::CROSS_SIGNING_NOT_HELD => return Ok(OwnDeclaration::NotHeld),
            Err(error) => return Err(error),
        };
        // Only this key identity's devices sign a declaration of their
        // current chain, and none with a master key from before it.
        if published.is_some_and(|published| published.keys == keys && published.cross_signing_master_key == master_key)
        {
            return Ok(OwnDeclaration::Published);
        }
        if own.is_rotated() && self.fitting(&own, &master_key).await?.is_none() {
            let recovery = self.recovery_secret().await?;
            if self.master_signing_key(&recovery, &master_key).await?.is_none() {
                return Ok(OwnDeclaration::NotReset);
            }
        }
        Ok(OwnDeclaration::Outdated)
    }

    async fn check_contact(&self, user: &UserId) -> Result<IdentityCheck> {
        self.session_user()?;
        let others = self
            .contact(user)
            .await?
            .root
            .map(|root| root.others_than(user))
            .unwrap_or_default();
        // The accounts the root ID is known from first, so that a rotation
        // they show counts. One that cannot be checked, or whose check is a
        // warning, does not count as checked again. Read once all were
        // checked: what one shows changes how the others read, whichever
        // answers first.
        let checks = join_all(others.iter().map(|other| self.check_account(other, true))).await;
        let mut rechecked = checks.iter().all(Result::is_ok);
        for other in &others {
            let check = self.last_check(other).await?;
            rechecked &= check.is_some_and(|check| check.verdict() != IdentityVerdict::Warning);
        }
        self.check_account(user, rechecked).await
    }

    async fn last_check(&self, user: &UserId) -> Result<Option<IdentityCheck>> {
        Ok(self.contact(user).await?.last_check())
    }

    async fn confirm_contact(&self, user: &UserId, shown: &ShownIdentity) -> Result<IdentityCheck> {
        self.remember(user, |contact| {
            let (check, event) = contact.confirm(shown)?;
            Ok((check, Some(event)))
        })
        .await
    }

    async fn verify_in_person(&self, user: &UserId, scanned: &ScannedIdentity) -> Result<IdentityCheck> {
        self.session_user()?;
        match (contacts::root_id(user), &scanned.current_key) {
            (Some(_), None) => {
                return Err(UsirError::invalid_input(
                    "a key identity's QR code carries its current key",
                ));
            }
            (None, Some(_)) => {
                return Err(UsirError::invalid_input(
                    "only a key identity's QR code carries a current key",
                ));
            }
            _ => {}
        }
        let one = self.check_lock(user);
        let _one = one.lock().await;
        let fetched = self.fetch(user, true).await?;
        // The check counts, also when the scan does not fit it.
        self.remember(user, |contact| Ok(contact.check(fetched))).await?;
        self.remember(user, |contact| {
            let (check, event) = contact.verify_in_person(scanned)?;
            Ok((check, Some(event)))
        })
        .await
    }

    async fn remember_peer_record(&self, user: &UserId, record: &RecordedIdentity) -> Result<RecordOutcome> {
        self.remember(user, |contact| contact.remember_record(record)).await
    }

    async fn set_up_record_key(&self, recovery: Option<&RecoverySecret>) -> Result<()> {
        let mut memory = self.record_key.lock().await;
        let (owner, own) = self.record_key_owner().await?;
        let of_the_seed;
        let recovery = match (&own, recovery) {
            (Some(_), _) => {
                of_the_seed = self.recovery_secret().await?;
                &of_the_seed
            }
            (None, Some(recovery)) => recovery,
            (None, None) => {
                return Err(UsirError::invalid_input(
                    "only a key identity's device opens secret storage itself",
                ));
            }
        };
        if let Some(key) = self.stored_record_key(recovery).await? {
            self.keep_record_key(&owner, &key).await?;
            memory.current_for = Some(owner);
            return Ok(());
        }
        if own.is_some_and(|own| own.is_rotated()) {
            let master_key = self.crypto.own_cross_signing().await?.master_key;
            let master_key = master_key.as_ref().and_then(master_key_bytes).ok_or_else(not_reset)?;
            if self.master_signing_key(recovery, &master_key).await?.is_none() {
                return Err(not_reset());
            }
        }
        let kept = self.kept_record_key(&owner).await?;
        let key = kept.unwrap_or_else(|| RecordKey::generate(&*self.rng));
        // Kept first: a new key that is stored but not kept here would be
        // one more that this device does not have.
        self.keep_record_key(&owner, &key).await?;
        let mut secret = key.to_secret();
        let secret = SecretBytes::new(std::mem::take(&mut *secret).into_bytes());
        self.crypto.set_secret(recovery, RECORD_KEY_SECRET, &secret).await?;
        // The account has its record key now. A device that misses the
        // message takes the key from secret storage, so this does not fail
        // when the message is not sent.
        let _ = self.hand_over_record_key(&owner.user, &key).await;
        memory.current_for = Some(owner);
        Ok(())
    }

    async fn receive_record_key(&self, recovery: &RecoverySecret) -> Result<()> {
        let mut memory = self.record_key.lock().await;
        let (owner, _) = self.record_key_owner().await?;
        let key = self.stored_record_key(recovery).await?.ok_or_else(no_record_key)?;
        self.keep_record_key(&owner, &key).await?;
        memory.current_for = Some(owner);
        Ok(())
    }

    async fn seal(&self, ctx: &str, room: &RoomId, record: &Json) -> Result<Json> {
        let invalid = |error: SealError| UsirError::invalid_input(error.to_string());
        let record = Value::from_json(record).ok_or_else(|| invalid(SealError::NotARecord))?;
        let RecordKeyInUse { user, key, .. } = self.record_key(None).await?;
        sealed::seal(&key, &*self.rng, ctx, user.as_str(), room.as_str(), &record)
            .map(|sealed| sealed.to_json())
            .map_err(invalid)
    }

    async fn unseal(&self, ctx: &str, room: &RoomId, sealed: &Json) -> Result<Unsealed> {
        let mut in_use = self.record_key(None).await?;
        let Some(sealed) = Value::from_json(sealed) else {
            return Ok(Unsealed::Unreadable);
        };
        let open =
            |in_use: &RecordKeyInUse| sealed::open(&in_use.key, ctx, in_use.user.as_str(), room.as_str(), &sealed);
        let mut opened = open(&in_use);
        if opened == Err(OpenError::OtherRecordKey) && in_use.current {
            // There may be a newer one since secret storage was read.
            in_use = self.record_key(key_id_of(&sealed)).await?;
            opened = open(&in_use);
        }
        Ok(match opened {
            Ok(record) => Unsealed::Record(record.to_json()),
            Err(OpenError::NewerFormat) => Unsealed::NewerFormat,
            Err(OpenError::OtherRecordKey) if !in_use.current => Unsealed::OtherRecordKey,
            Err(_) => Unsealed::Unreadable,
        })
    }

    fn subscribe(&self) -> BoxStream<'static, IdentityEvent> {
        let (sender, receiver) = unbounded();
        lock(&self.subscribers).push(sender);
        receiver.boxed()
    }
}

// ---------------------------------------------------------------------------
// Records of the archive

fn root_record(root_id: &str) -> String {
    format!("root/{root_id}")
}

fn scan_record(root_id: &str) -> String {
    format!("scan/{root_id}")
}

fn in_person_record(user: &UserId) -> String {
    format!("in_person/{user}")
}

fn accepted_record(user: &UserId) -> String {
    format!("accepted/{user}")
}

fn check_record(user: &UserId) -> String {
    format!("check/{user}")
}

fn record_key_record(user: &UserId) -> String {
    format!("record_key/{user}")
}

/// Writes `after` when it is not `before`.
fn put_changed<T: PartialEq + Serialize>(
    mutations: &mut Vec<Mutation>,
    key: String,
    before: &Option<T>,
    after: &Option<T>,
) {
    if before != after {
        let value = after
            .as_ref()
            .map(|value| serde_json::to_vec(value).expect("what is remembered is JSON"));
        let module = MODULE.to_owned();
        mutations.push(Mutation::SetRecord { module, key, value });
    }
}

// ---------------------------------------------------------------------------
// Declarations and master keys

fn invalid(error: DeclarationError) -> Declared {
    Declared::Invalid {
        reason: error.code().to_owned(),
    }
}

/// What the declaration `json` in the profile of `user` shows, whose
/// account uses `master_key`.
fn read_declaration(json: &Json, user: &UserId, master_key: Option<&MasterKey>) -> Declared {
    let Some(value) = Value::from_json(json) else {
        return invalid(DeclarationError::Malformed);
    };
    match declaration::verify_but_master_key(&value, user.as_str()) {
        Err(error) => invalid(error),
        Ok(declaration) if master_key.and_then(master_key_bytes) != Some(declaration.cross_signing_master_key) => {
            invalid(DeclarationError::MasterKeyMismatch)
        }
        Ok(declaration) => Declared::Valid {
            chain: declaration
                .keys
                .iter()
                .map(|key| IdentityPublicKey::new(b64::encode(key)))
                .collect(),
            ts: declaration.ts.as_millis(),
        },
    }
}

/// The 32 bytes of a cross-signing master key, which Matrix writes in
/// unpadded standard base64.
fn master_key_bytes(master_key: &MasterKey) -> Option<PublicKey> {
    STANDARD_NO_PAD_INDIFFERENT
        .decode(master_key.as_str())
        .ok()?
        .try_into()
        .ok()
}

/// The account's master key as bytes, when this device holds its private keys
/// and is signed by it.
fn held_master_key(own: &OwnCrossSigning) -> Result<PublicKey> {
    let conflict = |code: &str, message: &str| UsirError::new(ErrorKind::Conflict, code, message);
    let master_key = own
        .master_key
        .as_ref()
        .ok_or_else(|| conflict(codes::NO_CROSS_SIGNING, "cross-signing is not set up"))?;
    if !own.has_private_keys || !own.device_signed {
        return Err(conflict(
            codes::CROSS_SIGNING_NOT_HELD,
            "this device does not hold the account's cross-signing keys",
        ));
    }
    master_key_bytes(master_key).ok_or_else(|| UsirError::internal("the master key is no Ed25519 key"))
}

/// Whether `error` of a [`CryptoGateway`] method says that secret storage
/// does not give the secret under the key asked for, whatever the network
/// does.
fn is_not_readable(error: &UsirError) -> bool {
    [
        matrix_codes::RECOVERY_DISABLED,
        matrix_codes::RECOVERY_PARAMS_REJECTED,
        matrix_codes::RECOVERY_SECRET_WRONG,
        matrix_codes::RECOVERY_INCOMPLETE,
        matrix_codes::CROSS_SIGNING_MISMATCH,
    ]
    .contains(&error.code.as_str())
}

/// The key ID a sealed record names.
fn key_id_of(sealed: &Value) -> Option<[u8; KID_BYTES]> {
    b64::decode_array(sealed.as_object()?.get("kid")?.as_str()?)
}

fn word_list(language: MnemonicLanguage) -> Language {
    match language {
        MnemonicLanguage::English => Language::English,
        MnemonicLanguage::ChineseSimplified => Language::ChineseSimplified,
    }
}

fn no_key_identity() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        codes::NO_KEY_IDENTITY,
        "this device holds no key identity",
    )
}

fn key_identity_exists() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::KEY_IDENTITY_EXISTS,
        "this device already holds another key identity",
    )
}

fn not_reset() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_NOT_RESET,
        "the master key's private key is not under the current seed's key",
    )
}

fn no_record_key() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        codes::NO_RECORD_KEY,
        "the account has no record key",
    )
}

#[cfg(test)]
mod tests;
