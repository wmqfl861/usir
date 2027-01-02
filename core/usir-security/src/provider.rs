// SPDX-License-Identifier: AGPL-3.0-only

//! The real [`IdentityProvider`] of one device (WP4).
//!
//! The formats and rules are those of `contracts/formats/identity.md` and
//! `sealed-record.md`; this module connects them to the device's storage and
//! to the servers:
//!
//! - this device's key identity is in the platform's secure storage
//!   ([`SecretStore`]), which works before there is an account: the account
//!   and the rotation chain where they can be read any time, the seed where
//!   it can be only while the phone is unlocked (`own.rs`). The seed is read
//!   only to sign or to open secret storage and wiped right after;
//! - what is remembered about contacts, the last check of each, the
//!   declaration this device signed last and the record key it keeps are
//!   records of the module `identity` in the local [`Archive`]. Every change
//!   reads, decides (`contacts.rs`) and writes in one
//!   transaction, one after the other;
//! - declarations are profile fields ([`MatrixGateway::profile_field`]), and
//!   master keys, secret storage and user signatures come from the
//!   [`CryptoGateway`].
//!
//! It runs nothing in the background: whoever runs the sync loop passes
//! every [`SyncItem`] to [`DeviceIdentity::handle`].
//!
//! What this device does on its own after the login is in
//! `provider/set_up.rs`; what it found out about its own identity that the
//! user has to hear in `provider/standing.rs`; the recovery key or password
//! of a regular account in `provider/recovery.rs`, and by what this device
//! knows an earlier one again in `provider/storage_keys.rs`; what a new phone
//! gets back from the server in `provider/restore.rs`, and what one on which the
//! user had to log in again still has from before in `provider/login_before.rs`;
//! how it starts over with a new cross-signing identity in `provider/reset.rs`;
//! what goes into a backup besides the archive, and what comes from one, in
//! `provider/backup.rs`; how the account's two phones know each other face to
//! face in `provider/migration.rs`; how an old phone that verifies a new one
//! hands over the record key as well in `provider/verification.rs`; how the
//! user replaces the key of a key identity in `provider/replace.rs`, and what
//! makes the account anew for the new key in `provider/renew.rs`; how contacts
//! hear of that in `provider/rotation_notice.rs`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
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
use serde_json::Value as Json;
use usir_types::archive::Mutation;
use usir_types::crypto::{OwnCrossSigning, RecoverySecret};
use usir_types::error::codes as client_codes;
use usir_types::identity::{
    IdentityCheck, IdentityEvent, IdentityProvider, IdentityPublicKey, IdentityVerdict, Mnemonic, MnemonicLanguage,
    NewKeyIdentity, OwnDeclaration, OwnKeyIdentity, ROTATION_NOTICE, ReauthPurpose, RecordOutcome, RecordedIdentity,
    RotationNotice, ScannedIdentity, ShownIdentity, Unsealed, codes,
};
use usir_types::matrix::{SyncItem, codes as matrix_codes};
use usir_types::{
    Archive, Clock, CryptoGateway, ErrorKind, MasterKey, MatrixGateway, Result, Rng, RoomId, SecretBytes, SecretStore,
    Timestamp, UserId, UsirError,
};

use crate::b64;
use crate::canonical_json::Value;
use crate::contacts::{self, Contact, Declared, Fetched, RootMemory, Signer};
use crate::declaration::{self, DAY_MS, DeclarationError, MasterSigningKey, VerifiedDeclaration};
use crate::links::Site;
use crate::mnemonic;
use crate::own::{self, Own, OwnKey, Public, word_list};
use crate::own_chain::{IDENTITY_CHAIN_SECRET, read_identity_chain};
use crate::record_key::RECORD_KEY_MESSAGE;
use crate::sealed::{self, KID_BYTES, OpenError, SealError};
use crate::seed::IdentitySeed;
use crate::signing::PublicKey;
use crate::stored_key::{StoredKey, key_identity_exists};

mod backup;
mod login_before;
mod migration;
mod record_key;
mod recovery;
mod renew;
mod replace;
mod reset;
mod restore;
mod rotation_notice;
mod set_up;
mod standing;
mod storage_keys;
mod verification;

pub use backup::KeyInBackup;
pub(crate) use backup::KeysTaken;
pub use backup::kept_front;
use record_key::{RecordKeyInUse, RecordKeyMemory, offered_record, record_key_record};
pub use recovery::{KnownRecovery, Recovery};
use renew::{NEWS_RECORD, RENEWAL_RECORD};
pub use replace::{Replacement, ReplacementStage, Stages};
use reset::NewIdentity;
pub use reset::{PendingReset, ResetStarted};
pub use set_up::SetUp;

pub use crate::standing::{Concern, Standing};

/// The profile field that holds an account's identity declaration.
pub(crate) const DECLARATION_FIELD: &str = "org.usir.identity";
/// The module of this crate's records in the archive.
pub(crate) const MODULE: &str = "identity";
/// The record of the declaration this device signed last, as canonical JSON.
const DECLARATION_RECORD: &str = "declaration";
/// The record of the latest declaration of the current chain that this device
/// has had, when that is not the one that it signed last. Only its `ts` counts.
const DECLARED_TS_RECORD: &str = "declared_ts";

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
    /// The seed was there, and could be read, when it was read last.
    has_seed: AtomicBool,
    /// One at a time: signing and publishing a declaration.
    publishing: AsyncMutex<()>,
    /// One at a time: reading what is remembered, deciding and writing it.
    remembering: AsyncMutex<()>,
    checking: Mutex<HashMap<UserId, Arc<Checks>>>,
    /// Held while the record key is read or changes.
    record_key: AsyncMutex<RecordKeyMemory>,
    /// One at a time: [`Self::set_up`].
    setting_up: AsyncMutex<()>,
    /// One at a time: a change of what [`Self::standing`] goes by, or of the
    /// keys that this device remembers.
    noting: AsyncMutex<()>,
    /// One at a time: asking what recovers the account, and setting it. Taken
    /// after [`Self::setting_up`].
    recovering: AsyncMutex<()>,
    /// The new identity of a reset that is not finished.
    resetting: Mutex<Option<NewIdentity>>,
    /// What the user typed last to restore the account, while that has not
    /// worked. They often try the same once more: it still remembers then what
    /// it was tried on, and is noted once.
    typed_last: Mutex<Option<RecoverySecret>>,
    /// The current key, when it replaced another one and the profile showed
    /// its declaration at the last look since this app started.
    declared: Mutex<Option<PublicKey>>,
    subscribers: Mutex<Vec<UnboundedSender<IdentityEvent>>>,
}

/// What opens the secret storage of this device's key identity, while one
/// piece of work lasts. The seed is read once in it, when something needs it
/// first, and the passphrase remembers the keys that were made from it: each
/// takes a phone a second or so.
#[derive(Default)]
struct Opener(AsyncMutex<Option<RecoverySecret>>);

impl Opener {
    fn with(recovery: RecoverySecret) -> Self {
        Self(AsyncMutex::new(Some(recovery)))
    }

    /// It is `recovery`, unless that is known already.
    async fn is(&self, recovery: RecoverySecret) {
        self.0.lock().await.get_or_insert(recovery);
    }
}

/// The checks of one account that run or wait right now.
#[derive(Default)]
struct Checks {
    /// One at a time, so that what was fetched first is also applied first.
    one: AsyncMutex<()>,
    /// How often the account has said meanwhile that it replaced its key.
    heard: AtomicU32,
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
            has_seed: AtomicBool::default(),
            publishing: AsyncMutex::default(),
            remembering: AsyncMutex::default(),
            checking: Mutex::default(),
            record_key: AsyncMutex::default(),
            setting_up: AsyncMutex::default(),
            noting: AsyncMutex::default(),
            recovering: AsyncMutex::default(),
            resetting: Mutex::default(),
            typed_last: Mutex::default(),
            declared: Mutex::default(),
            subscribers: Mutex::default(),
        }
    }

    /// Takes one item of the sync loop: the record key that another device of
    /// the account hands over, with what that one remembers of recovery keys
    /// and passwords, the notice of a contact that it has replaced its key, or
    /// that the devices of an account changed
    /// ([`IdentityEvent::DevicesChanged`]). With any item this device also
    /// looks whether what was handed over too early can be used by now: call
    /// this with every one.
    ///
    /// Fails when the device's storage cannot be read or written; the item
    /// is lost then: the record key comes with the recovery key or the
    /// recovery password, and the next check of the contact finds its new
    /// key.
    pub async fn handle(&self, item: &SyncItem) -> Result<()> {
        let whose_devices = match item {
            SyncItem::ToDevice(event) if event.event_type == RECORD_KEY_MESSAGE => {
                return self.on_record_key(event).await;
            }
            SyncItem::ToDevice(event) if event.event_type == ROTATION_NOTICE => {
                self.on_rotation_notice(event).await?;
                None
            }
            SyncItem::PeerDevices { user_id } => Some(user_id.clone()),
            SyncItem::OwnDevices => Some(self.session_user()?),
            _ => None,
        };
        if let Some(user_id) = whose_devices {
            self.send(IdentityEvent::DevicesChanged { user_id });
        }
        self.take_offered().await
    }

    fn send(&self, event: IdentityEvent) {
        lock(&self.subscribers).retain(|subscriber| subscriber.unbounded_send(event.clone()).is_ok());
    }

    /// The archive this device remembers in.
    pub(crate) fn archive(&self) -> &Arc<dyn Archive> {
        &self.archive
    }

    /// The logged-in account's own user link (`links.md`), whose QR code
    /// others scan to verify it: with the keys that this device holds, never
    /// with what a server shows. `None` while it holds none or cannot read its
    /// key identity, and for an account that links cannot name.
    pub async fn own_link(&self) -> Result<Option<String>> {
        let no_key = [codes::KEY_IDENTITY_UNREADABLE, codes::KEY_IDENTITY_NEWER];
        let account = match self.account().await {
            Err(error) if no_key.contains(&error.code.as_str()) => return Ok(None),
            account => account?,
        };
        let Some(owner) = account.owner() else {
            return Ok(None);
        };
        let link = Site::OFFICIAL.user_link(owner.user.as_str(), &owner.master_key, owner.current_key.as_ref());
        Ok(link.ok())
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
        read_stored(&bytes).map(Some)
    }

    async fn write_record(&self, key: String, value: Option<Vec<u8>>) -> Result<()> {
        let module = MODULE.to_owned();
        self.archive
            .commit(vec![Mutation::SetRecord { module, key, value }])
            .await
            .map(drop)
    }

    /// The identity of the logged-in account whose user signatures count on
    /// this device: the one whose private keys it holds. `None` when it
    /// holds none, or is logged out.
    async fn signer(&self) -> Result<Option<Signer>> {
        if self.matrix.session().is_none() {
            return Ok(None);
        }
        Ok(self.account().await?.signer())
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
        contact.mismatch = self.stored(&mismatch_record(user)).await?;
        contact.last = self.stored(&check_record(user)).await?;
        contact.signer = self.signer().await?;
        Ok(contact)
    }

    /// Changes what is remembered about `user` with `change`, in one
    /// transaction, and then sends the events it gives. Nothing changes when
    /// it fails.
    async fn remember<T, E: IntoIterator<Item = IdentityEvent>>(
        &self,
        user: &UserId,
        change: impl FnOnce(&mut Contact) -> Result<(T, E)> + Send,
    ) -> Result<T> {
        let _one = self.remembering.lock().await;
        let before = self.contact(user).await?;
        let mut after = before.clone();
        let (result, events) = change(&mut after)?;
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
        let mismatch = mismatch_record(user);
        put_changed(&mut mutations, mismatch, &before.mismatch, &after.mismatch);
        put_changed(&mut mutations, check_record(user), &before.last, &after.last);
        if !mutations.is_empty() {
            self.archive.commit(mutations).await?;
        }
        for event in events {
            self.send(event);
        }
        Ok(result)
    }

    // -----------------------------------------------------------------------
    // This device's key identity

    /// The key identity in the secure storage, with its seed; fails with
    /// [`LOCKED`](usir_types::secret_store::codes::LOCKED) while the phone is
    /// locked.
    async fn read_own_key(&self) -> Result<Option<OwnKey>> {
        let read = OwnKey::read(&*self.secrets).await;
        self.has_seed.store(matches!(read, Ok(Some(_))), Ordering::Relaxed);
        read
    }

    /// The public part of this device's key identity, from memory once it
    /// was read. Needs no seed, so a locked phone has it too.
    async fn own(&self) -> Result<Option<Arc<Own>>> {
        let mut known = self.own.lock().await;
        self.own_of(&mut known).await
    }

    async fn own_of(&self, known: &mut Option<Option<Arc<Own>>>) -> Result<Option<Arc<Own>>> {
        if let Some(own) = known {
            return Ok(own.clone());
        }
        let own = Public::read(&*self.secrets).await?;
        let own = own.map(|public| Arc::new(public.own));
        *known = Some(own.clone());
        Ok(own)
    }

    /// This device's key identity with its seed; `NO_KEY_IDENTITY` without
    /// one.
    async fn own_key(&self) -> Result<OwnKey> {
        self.read_own_key().await?.ok_or_else(no_key_identity)
    }

    /// What opens the secret storage of this device's key identity, the same
    /// each time for one `opener`.
    async fn opened_with(&self, opener: &Opener) -> Result<RecoverySecret> {
        let mut kept = opener.0.lock().await;
        if let Some(recovery) = &*kept {
            return Ok(recovery.clone());
        }
        let recovery = self.recovery_secret().await?;
        Ok(kept.insert(recovery).clone())
    }

    /// Keeps `key` as this device's key identity.
    async fn keep_own_key(&self, known: &mut Option<Option<Arc<Own>>>, key: &OwnKey) -> Result<()> {
        // Read again the next time: a call that fails may have stored it.
        *known = None;
        key.store(&*self.secrets).await
    }

    /// Brings back the seed `seed` of `own`, this device's key identity, when
    /// nobody can read it here any more.
    async fn keep_seed(&self, own: &Own, seed: &IdentitySeed) -> Result<OwnKeyIdentity> {
        own::store_seed(&*self.secrets, seed).await?;
        Ok(own.identity())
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
        kept_declaration(&*self.archive, DECLARATION_RECORD).await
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
    /// declaration of the current chain that this key identity made before,
    /// so that contacts can tell an old one shown again. Those are the one in
    /// the profile and all that this device has had, a backup's too. Only the
    /// current key signs them: nobody else can move it, nor whoever had the
    /// key before.
    async fn next_ts(&self, own: &Own) -> Result<Timestamp> {
        let published = self.published(&own.user_id).await?;
        let published = published.and_then(|json| Value::from_json(&json));
        let published = published.and_then(|published| ts_of(own, &published));
        let known = latest_declaration(&*self.archive, own).await?;
        let previous = published.max(known.map(|(ts, _)| ts));
        let now = self.clock.now().as_millis();
        let today = now - now.rem_euclid(DAY_MS);
        Ok(Timestamp::from_millis(
            previous.map_or(today, |previous| today.max(previous.saturating_add(1))),
        ))
    }

    /// Lets the next declaration be later than `declaration`, when that is one
    /// of the chain of `own`, also once this device and the server have
    /// another one.
    async fn be_later_than(&self, own: &Own, declaration: &Value) -> Result<()> {
        let kept = kept_declaration(&*self.archive, DECLARED_TS_RECORD).await?;
        if ts_of(own, declaration) > kept.and_then(|kept| ts_of(own, &kept)) {
            self.keep_declaration(DECLARED_TS_RECORD, declaration).await?;
        }
        Ok(())
    }

    /// Signs a new declaration of the current chain that binds `master_key`,
    /// which this device holds, and keeps it.
    async fn sign_declaration(&self, own: &Own, master_key: &PublicKey, opener: &Opener) -> Result<Value> {
        let recovery = self.opened_with(opener).await?;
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
        self.keep_declaration(DECLARATION_RECORD, &declaration).await?;
        Ok(declaration)
    }

    async fn keep_declaration(&self, record: &str, declaration: &Value) -> Result<()> {
        let text = declaration
            .to_canonical()
            .map_err(|_| UsirError::internal("the identity declaration is not canonical JSON"))?;
        self.write_record(record.to_owned(), Some(text.into_bytes())).await
    }

    /// The declaration in the own profile when it checks out, whatever master
    /// key it names, and what this device says of it when somebody else signed
    /// it. That is noted first: publishing covers it up, and nobody could tell
    /// the user afterwards.
    async fn shown_declaration(
        &self,
        own: &Own,
        cross_signing: &OwnCrossSigning,
    ) -> Result<(Option<Shown>, Option<OwnDeclaration>)> {
        let master_key = cross_signing.master_key.as_ref().and_then(master_key_bytes);
        let shown = self
            .published(&own.user_id)
            .await?
            .and_then(|json| Shown::read(&json, &own.user_id));
        let keys = own.chain.keys();
        let others = shown.as_ref().and_then(|Shown { says: shown, .. }| {
            if shown.keys.len() > keys.len() && shown.keys.starts_with(keys) {
                return Some(OwnDeclaration::Leaked);
            }
            (!keys.starts_with(&shown.keys)).then(|| OwnDeclaration::Foreign {
                names_master_key: master_key == Some(shown.cross_signing_master_key),
            })
        });
        if let Some(others) = others {
            self.note_found(others, own, master_key.as_ref()).await?;
        }
        if others != Some(OwnDeclaration::Leaked)
            && let Some(master_key) = &master_key
            && self.notes().await?.is_shared(master_key)
        {
            // Also when the profile shows something else by now.
            return Ok((shown, Some(OwnDeclaration::Foreign { names_master_key: true })));
        }
        Ok((shown, others))
    }

    /// What to do about `shown`, the declaration in the own profile, which
    /// nobody else signed. This device holds the private keys of
    /// `master_key`.
    async fn compare_declaration(
        &self,
        own: &Own,
        master_key: &PublicKey,
        shown: Option<Shown>,
        opener: &Opener,
    ) -> Result<OwnDeclaration> {
        let fitting = self.fitting(own, master_key).await?;
        // Only this key identity's devices sign a declaration of their
        // current chain, and none with a master key from before it.
        if let Some(shown) = shown
            && shown.says.keys == own.chain.keys()
            && shown.says.cross_signing_master_key == *master_key
        {
            if fitting.is_none() {
                // Another phone has signed it. From now on this one knows for
                // itself that the identity goes with the key: what the server
                // hides later does not have it make another. It may be an
                // earlier one than this phone had: the server is back at that
                // identity.
                if let Some(last) = self.last_signed().await? {
                    self.be_later_than(own, &last).await?;
                }
                self.keep_declaration(DECLARATION_RECORD, &shown.value).await?;
            }
            return Ok(OwnDeclaration::Published);
        }
        if own.is_rotated() && fitting.is_none() {
            let recovery = self.opened_with(opener).await?;
            if self.master_signing_key(&recovery, master_key).await?.is_none() {
                return Ok(OwnDeclaration::NotReset);
            }
        }
        Ok(OwnDeclaration::Outdated)
    }

    /// See [`IdentityProvider::publish_declaration`].
    async fn publish(&self, opener: &Opener) -> Result<()> {
        let _one = self.publishing.lock().await;
        let own = self.own_session().await?;
        let cross_signing = self.crypto.own_cross_signing().await?;
        self.shown_declaration(&own, &cross_signing).await?;
        let master_key = held_master_key(&cross_signing)?;
        if self.notes().await?.is_shared(&master_key) {
            return Err(not_reset());
        }
        let declaration = match self.fitting(&own, &master_key).await? {
            Some(last) => last,
            None => self.sign_declaration(&own, &master_key, opener).await?,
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
        self.note_found(OwnDeclaration::Published, &own, Some(&master_key))
            .await
    }

    /// The same, unless the operator of the server has suspended the account,
    /// which cannot change its profile then: once that is over,
    /// [`Self::set_up`] finds the declaration missing and publishes it.
    async fn publish_unless_suspended(&self, opener: &Opener) -> Result<()> {
        match self.publish(opener).await {
            Err(error) if error.is_suspended() => Ok(()),
            published => published,
        }
    }

    /// See [`IdentityProvider::check_own_declaration`].
    async fn check_own(&self, opener: &Opener) -> Result<OwnDeclaration> {
        let _one = self.publishing.lock().await;
        let own = self.own_session().await?;
        let cross_signing = self.crypto.own_cross_signing().await?;
        let (published, others) = self.shown_declaration(&own, &cross_signing).await?;
        // First what someone else signed.
        if let Some(others) = others {
            return Ok(others);
        }
        let (found, master_key) = match held_master_key(&cross_signing) {
            Ok(master_key) => (
                self.compare_declaration(&own, &master_key, published, opener).await?,
                Some(master_key),
            ),
            Err(error) if error.code == codes::NO_CROSS_SIGNING => (OwnDeclaration::NoCrossSigning, None),
            Err(error) if error.code == codes::CROSS_SIGNING_NOT_HELD => (OwnDeclaration::NotHeld, None),
            Err(error) => return Err(error),
        };
        self.note_found(found, &own, master_key.as_ref()).await?;
        Ok(found)
    }

    // -----------------------------------------------------------------------
    // Contacts

    /// Whether the declaration of `user` should be a new one by now: at the
    /// last check it still named another master key than the account uses, a
    /// minute or more after a check first found that. Until then the contact
    /// may be making a new identity right now, which is no reason to warn
    /// (`identity.md`, "核对的结论"). Asks no server.
    pub async fn is_overdue(&self, user: &UserId) -> Result<bool> {
        Ok(self.contact(user).await?.is_overdue())
    }

    fn checks(&self, user: &UserId) -> Arc<Checks> {
        let mut checking = lock(&self.checking);
        checking.retain(|_, checks| Arc::strong_count(checks) > 1);
        checking.entry(user.clone()).or_default().clone()
    }

    /// Fetches what a check of `user` needs.
    async fn fetch(&self, user: &UserId, others_rechecked: bool) -> Result<Fetched> {
        // The user signature counts as that of the identity held before. A
        // reset of the own one in between is seen when the check is read.
        let signer = self.signer().await?;
        // The master key first: a contact that resets cross-signing changes
        // it before the declaration.
        let mut peer = self.crypto.fetch_peer_cross_signing(user).await?;
        let mut declaration = Declared::Missing;
        let is_key_identity = contacts::root_id(user).is_some();
        if is_key_identity && let Some(json) = self.published(user).await? {
            declaration = read_declaration(&json, user, peer.master_key.as_ref());
            if declaration == Declared::of_another_key() {
                // It may have changed between the two requests.
                peer = self.crypto.fetch_peer_cross_signing(user).await?;
                declaration = read_declaration(&json, user, peer.master_key.as_ref());
            }
        }
        Ok(Fetched {
            master_key: peer.master_key,
            verified_by: signer.filter(|_| peer.verified),
            declaration,
            others_rechecked,
        })
    }

    /// One account's check, without checking other accounts first, and what
    /// `then` makes of it.
    async fn check_account<T>(
        &self,
        user: &UserId,
        others_rechecked: bool,
        then: impl Fn(&mut Contact, IdentityCheck) -> (T, Option<IdentityEvent>) + Send + Sync,
    ) -> Result<T> {
        let checks = self.checks(user);
        let _one = checks.one.lock().await;
        loop {
            let heard = checks.heard.load(Ordering::Relaxed);
            let fetched = self.fetch(user, others_rechecked).await?;
            let now = self.clock.now();
            let checked = self.remember(user, |contact| {
                // What was fetched can be from before the replacement that the
                // account speaks of, and would look like a retired key.
                if checks.heard.load(Ordering::Relaxed) != heard {
                    return Ok((None, Vec::new()));
                }
                let (check, changed) = contact.check(fetched, now);
                let (result, more) = then(contact, check);
                Ok((Some(result), Vec::from_iter(changed.into_iter().chain(more))))
            });
            if let Some(result) = checked.await? {
                return Ok(result);
            }
        }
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
        let StoredKey(key) = StoredKey::from_mnemonic(mnemonic, server_name)?;
        let mut known = self.own.lock().await;
        match self.own_of(&mut known).await? {
            // The words are those of its current key, also when that replaced
            // another. Its account is known here, and its chain.
            Some(own)
                if own.server_name() == key.own.server_name()
                    && own.chain.current_key() == key.own.chain.current_key() =>
            {
                self.keep_seed(&own, &key.seed).await
            }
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
        // The key identity last: a call that failed halfway can be repeated
        // as long as this device knows whose it is.
        for key in [
            DECLARATION_RECORD.to_owned(),
            DECLARED_TS_RECORD.to_owned(),
            record_key_record(&own.user_id),
            offered_record(&own.user_id),
            RENEWAL_RECORD.to_owned(),
            NEWS_RECORD.to_owned(),
        ] {
            self.write_record(key, None).await?;
        }
        *known = None;
        own::delete(&*self.secrets).await
    }

    async fn discard_unreadable_key_identity(&self) -> Result<()> {
        let mut known = self.own.lock().await;
        // What is stored now, whatever was read before.
        match self.read_own_key().await {
            Ok(None) => Ok(()),
            Ok(Some(_)) => Err(key_identity_exists()),
            Err(error) if error.code == codes::KEY_IDENTITY_UNREADABLE => {
                *known = None;
                own::delete(&*self.secrets).await
            }
            Err(error) => Err(error),
        }
    }

    async fn sign_key_login(&self, challenge: &[u8; 32]) -> Result<Json> {
        StoredKey(self.own_key().await?).sign_login(challenge, self.clock.now())
    }

    async fn sign_key_reauth(&self, reauth_id: &[u8; 32], purpose: ReauthPurpose) -> Result<Json> {
        StoredKey(self.own_key().await?).sign_reauth(reauth_id, purpose, self.clock.now())
    }

    async fn publish_declaration(&self) -> Result<()> {
        self.publish(&Opener::default()).await
    }

    async fn check_own_declaration(&self) -> Result<OwnDeclaration> {
        self.check_own(&Opener::default()).await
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
        let as_it_is = |_: &mut Contact, check| (check, None);
        let checks = join_all(others.iter().map(|other| self.check_account(other, true, as_it_is))).await;
        let mut rechecked = checks.iter().all(Result::is_ok);
        for other in &others {
            // What cannot be read of another account does not stop this one.
            let check = self.last_check(other).await.ok().flatten();
            rechecked &= check.is_some_and(|check| check.verdict() != IdentityVerdict::Warning);
        }
        self.check_account(user, rechecked, as_it_is).await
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
        // The check counts, and so does what was scanned, also when they do
        // not fit.
        self.check_account(user, true, |contact, _| contact.verify_in_person(scanned))
            .await?
    }

    async fn remember_peer_record(&self, user: &UserId, record: &RecordedIdentity) -> Result<RecordOutcome> {
        self.remember(user, |contact| contact.remember_record(record)).await
    }

    async fn set_up_record_key(&self, recovery: Option<&RecoverySecret>) -> Result<()> {
        match (self.is_key_identitys().await?, recovery) {
            (true, _) => self.make_record_key(&self.recovery_secret().await?).await,
            (false, Some(recovery)) => self.make_record_key(recovery).await,
            (false, None) => Err(UsirError::invalid_input(
                "only a key identity's device opens secret storage itself",
            )),
        }
    }

    async fn receive_record_key(&self, recovery: &RecoverySecret) -> Result<()> {
        self.read_record_key(recovery).await
    }

    async fn record_key_id(&self) -> Result<Option<String>> {
        self.kept_key_id().await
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

    async fn rotation_notice(&self) -> Result<Option<RotationNotice>> {
        self.own_notice().await
    }

    fn subscribe(&self) -> BoxStream<'static, IdentityEvent> {
        let (sender, receiver) = unbounded();
        lock(&self.subscribers).push(sender);
        receiver.boxed()
    }
}

// ---------------------------------------------------------------------------
// Records of the archive

/// The own declaration that is kept as `record`.
async fn kept_declaration(archive: &dyn Archive, record: &str) -> Result<Option<Value>> {
    let text = archive.record(MODULE, record).await?;
    Ok(text
        .and_then(|text| String::from_utf8(text).ok())
        .and_then(|text| crate::canonical_json::parse(&text).ok()))
}

/// The latest declaration of the current chain of `own` that this device has
/// had, with its `ts`.
async fn latest_declaration(archive: &dyn Archive, own: &Own) -> Result<Option<(i64, Value)>> {
    let last = kept_declaration(archive, DECLARATION_RECORD).await?;
    let latest = kept_declaration(archive, DECLARED_TS_RECORD).await?;
    let kept = [last, latest].into_iter().flatten();
    let of_the_chain = kept.filter_map(|kept| Some((ts_of(own, &kept)?, kept)));
    Ok(of_the_chain.max_by_key(|(ts, _)| *ts))
}

/// The `ts` of `declaration`, when it is one of the current chain of `own`.
/// Contacts compare it among the declarations of one chain only.
fn ts_of(own: &Own, declaration: &Value) -> Option<i64> {
    let (keys, ts) = declaration::signed_ts(declaration, own.user_id.as_str()).ok()?;
    (keys == own.chain.keys()).then_some(ts)
}

/// Reads what [`put_changed`] wrote. What cannot be read is never taken for
/// nothing remembered: that would be a first sight.
fn read_stored<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| UsirError::internal("what the archive remembers cannot be read"))
}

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

fn mismatch_record(user: &UserId) -> String {
    format!("mismatch/{user}")
}

fn check_record(user: &UserId) -> String {
    format!("check/{user}")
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

/// A declaration that checks out, whatever master key it names: one in the
/// own profile, or in the notice of a contact.
struct Shown {
    value: Value,
    says: VerifiedDeclaration,
}

impl Shown {
    /// `None` when `json` is no such declaration of `user`.
    fn read(json: &Json, user: &UserId) -> Option<Self> {
        let value = Value::from_json(json)?;
        let says = declaration::verify_but_master_key(&value, user.as_str()).ok()?;
        Some(Self { value, says })
    }
}

/// What the declaration `json` in the profile of `user` shows, whose
/// account uses `master_key`.
fn read_declaration(json: &Json, user: &UserId, master_key: Option<&MasterKey>) -> Declared {
    let Some(value) = Value::from_json(json) else {
        return Declared::invalid(DeclarationError::Malformed);
    };
    match declaration::verify_but_master_key(&value, user.as_str()) {
        Err(error) => Declared::invalid(error),
        Ok(declaration) if master_key.and_then(master_key_bytes) != Some(declaration.cross_signing_master_key) => {
            Declared::of_another_key()
        }
        Ok(declaration) => Declared::Valid {
            chain: keys_of(&declaration),
            ts: declaration.ts.as_millis(),
        },
    }
}

/// The keys of the chain in `declaration`, as contacts are remembered with.
fn keys_of(declaration: &VerifiedDeclaration) -> Vec<IdentityPublicKey> {
    let keys = declaration.keys.iter();
    keys.map(|key| IdentityPublicKey::new(b64::encode(key))).collect()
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

/// The link to `user` with `master_key`, which this device has registered for
/// a chat with them. Asks no server, and needs no login. `None` when there is
/// none that would open: for a key identity it takes the current key as well,
/// which `archive` remembers with the declaration that the user accepted, and
/// that has to be one of this master key.
pub async fn kept_link(archive: &dyn Archive, user: &UserId, master_key: &MasterKey) -> Result<Option<String>> {
    let current_key = match contacts::root_id(user) {
        None => None,
        Some(root) => {
            let known = archive.record(MODULE, &root_record(root)).await?;
            // One that cannot be read has no key to give.
            let known = known.and_then(|known| read_stored::<RootMemory>(&known).ok());
            known.and_then(|known| known.current_key_with(user, master_key))
        }
    };
    // Without a current key this refuses a key identity.
    let link = |master_key| Site::OFFICIAL.user_link(user.as_str(), &master_key, current_key.as_ref());
    Ok(master_key_bytes(master_key).and_then(|key| link(key).ok()))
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
pub(crate) fn is_not_readable(error: &UsirError) -> bool {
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

fn no_key_identity() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        codes::NO_KEY_IDENTITY,
        "this device holds no key identity",
    )
}

/// The key of the key identity is being replaced on this device.
fn rotation_under_way() -> UsirError {
    UsirError::new(
        ErrorKind::Unavailable,
        matrix_codes::KEY_ROTATION_UNDER_WAY,
        "the key is being replaced, which makes everything anew",
    )
}

fn not_reset() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_NOT_RESET,
        "the master key's private key is not under the current seed's key",
    )
}

#[cfg(test)]
mod tests;
