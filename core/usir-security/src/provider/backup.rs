// SPDX-License-Identifier: AGPL-3.0-only

//! What this device puts into a backup of its account besides the archive,
//! and what it takes from one (contracts/formats/backup.md): the seed with
//! its chain, the private keys and the record key, and what is remembered
//! about contacts.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde_json::Value as Json;
use usir_types::archive::Mutation;
use usir_types::crypto::{CrossSigningKeys, KeyBackupKey, PrivateKeys, RoomKeysImported};
use usir_types::identity::{OwnKeyIdentity, codes};
use usir_types::matrix::codes as matrix_codes;
use usir_types::{Archive, ErrorKind, Result, SecretBytes, SecretStore, Timestamp, UserId, UsirError};
use zeroize::Zeroizing;

use super::standing::STANDING_RECORD;
use super::storage_keys::STORAGE_KEYS_RECORD;
use super::{
    DECLARED_TS_RECORD, DeviceIdentity, MODULE, accepted_record, check_record, in_person_record, last_signed,
    master_key_bytes, mismatch_record, no_key_identity, put_changed, read_stored, root_record, scan_record,
};
use crate::backup::body::{BackupIdentity, BackupSecrets, Front};
use crate::backup::origin::{LoggedIn, Origin, origin};
use crate::canonical_json::Value;
use crate::contacts::{self, Accepted, ContactKey, Memory, Mismatch, RootMemory, Scan};
use crate::declaration;
use crate::own::{Own, OwnKey};
use crate::record_key::{BoundRecordKey, RecordKeyError};
use crate::signing::PublicKey;
use crate::standing::Notes;
use crate::storage_keys::StorageKeys;
use crate::stored_key::{StoredKey, key_identity_exists};

/// How many contacts are put together with those of a backup at a time.
const CONTACTS: usize = 200;

/// Whose key a backup of a key identity holds, as far as this device knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyInBackup {
    /// The one that the account has now: the backup is good.
    Current,
    /// The new one that is about to replace that
    /// ([`DeviceIdentity::next_key`]): the backup is good once it has.
    Next,
    /// One that the account has replaced since.
    Earlier,
    /// That of another account.
    Other,
}

/// How [`DeviceIdentity::import_keys`] went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeysTaken {
    /// It read every key in the backup.
    All,
    /// A later version of the app wrote one of them.
    UpdateNeeded,
}

impl DeviceIdentity {
    /// What a backup of the account `user` begins with, whose archive this
    /// device has. Asks no server.
    ///
    /// The seed comes along while this device has it, and the other keys
    /// while the account is logged in here and this device holds them.
    /// Without them the backup can later only be read: that is what is left
    /// for somebody whose key nobody can read any more. Fails with
    /// `Unavailable`
    /// [`KEY_ROTATION_UNDER_WAY`](matrix_codes::KEY_ROTATION_UNDER_WAY) while
    /// the key is being replaced, and for a key identity with
    /// [`LOCKED`](usir_types::secret_store::codes::LOCKED) while the phone is
    /// locked.
    pub async fn backup_front(&self, user: &UserId) -> Result<Front> {
        // The private keys first: that fails while the key is being replaced.
        let secrets = match self.session_user() {
            Ok(session) if session == *user => self.secrets_for_backup().await?,
            _ => BackupSecrets::default(),
        };
        Ok(Front {
            user_id: user.clone(),
            created: self.clock.now(),
            identity: identity_for_backup(user, self.read_own_key(), &*self.archive).await?,
            secrets,
        })
    }

    /// What a key file of the key identity that is logged in here is made of
    /// (contracts/formats/backup.md, "密钥文件"); `NO_KEY_IDENTITY` without
    /// one. Fails as [`StoredKey::read`] does.
    pub async fn key_file_front(&self) -> Result<Front> {
        let user = self.session_user()?;
        let key = self.read_own_key().await?.filter(|key| key.own.user_id == user);
        let key = key.ok_or_else(no_key_identity)?;
        let mut front = StoredKey(key).key_file(self.clock.now());
        if let Some(identity) = &mut front.identity {
            identity.declaration = self.last_signed().await?;
        }
        Ok(front)
    }

    /// Whose key `mnemonic` is, as the user typed it, for them to see that
    /// what they wrote down is right.
    ///
    /// This works while the phone is locked, and when nobody can read the key
    /// here any more ([`Concern::KeyUnreadable`](super::Concern)): it goes by
    /// what the servers know of it as well. When not even that can be read
    /// any more, it is in the declaration that this device signed last. A
    /// device that has none asks the server for the one in the profile, which
    /// the first key of the account vouches for. When there is none either,
    /// the key was never replaced, and the first is the present one.
    ///
    /// Fails with `NO_KEY_IDENTITY` for a regular account, with one of the
    /// `USIR_SECURITY_MNEMONIC_*` codes when it is no mnemonic, with
    /// `KEY_IDENTITY_NEWER` when a later version of the app stored the key,
    /// when the server is needed and does not answer, and with
    /// `KEY_IDENTITY_UNREADABLE` when what it shows does not check out:
    /// nobody can say then which key is the present one.
    pub async fn whose_mnemonic(&self, mnemonic: &str) -> Result<KeyInBackup> {
        let user = self.key_account()?;
        let StoredKey(key) = StoredKey::from_mnemonic(mnemonic, user.server_name().unwrap_or_default())?;
        self.whose_key(&user, &key.own).await
    }

    /// Whose key the backup or key file that begins with `front` holds, as
    /// [`Self::whose_mnemonic`] does. The same key on another server is
    /// another account's. Fails with `NotFound`
    /// [`NO_KEY`](crate::backup::codes::NO_KEY) when there is none in it.
    pub async fn whose_backup(&self, front: &Front) -> Result<KeyInBackup> {
        let user = self.key_account()?;
        let StoredKey(key) = StoredKey::from_backup(front)?;
        match key.own.user_id == user {
            true => self.whose_key(&user, &key.own).await,
            false => Ok(KeyInBackup::Other),
        }
    }

    /// The account that is logged in here, a key identity.
    fn key_account(&self) -> Result<UserId> {
        let user = self.session_user()?;
        contacts::root_id(&user).ok_or_else(no_key_identity)?;
        Ok(user)
    }

    /// Whose key the current one of `backed_up` is, for the key identity
    /// `user`, which is logged in here.
    async fn whose_key(&self, user: &UserId, backed_up: &Own) -> Result<KeyInBackup> {
        let key = backed_up.chain.current_key();
        let public = unless_unreadable(self.public().await)?.flatten();
        let next = public.as_ref().and_then(|public| public.next.as_ref());
        if next.is_some_and(|next| next.chain.current_key() == key) {
            return Ok(KeyInBackup::Next);
        }
        let keys = match public {
            Some(public) => Some(public.own.chain.keys().to_vec()),
            None => self.declared_keys(user).await?,
        };
        Ok(match keys {
            Some(keys) if keys.last() == Some(&key) => KeyInBackup::Current,
            Some(keys) if keys.contains(&key) => KeyInBackup::Earlier,
            None if backed_up.user_id == *user => KeyInBackup::Current,
            _ => KeyInBackup::Other,
        })
    }

    /// The keys of the key identity `user`, for a device that cannot read its
    /// own: as in the declaration that this device signed last, or else in
    /// the one that the server has. `None` without any, which only an account
    /// has that never replaced its key.
    async fn declared_keys(&self, user: &UserId) -> Result<Option<Vec<PublicKey>>> {
        let keys = |declared: &Value| declaration::signed_ts(declared, user.as_str()).map(|(keys, _)| keys);
        let signed = self.last_signed().await?;
        if let Some(keys) = signed.and_then(|signed| keys(&signed).ok()) {
            return Ok(Some(keys));
        }
        let Some(published) = self.published(user).await? else {
            return Ok(None);
        };
        let keys = Value::from_json(&published).and_then(|published| keys(&published).ok());
        keys.map(Some).ok_or_else(|| {
            let message = "neither this phone nor the server says which key is the present one";
            UsirError::new(ErrorKind::Internal, codes::KEY_IDENTITY_UNREADABLE, message)
        })
    }

    async fn secrets_for_backup(&self) -> Result<BackupSecrets> {
        let keys = self.crypto.export_private_keys().await?;
        let mut secrets = BackupSecrets::default();
        if let Some(cross_signing) = &keys.cross_signing {
            secrets.master = Some(text(&cross_signing.master)?);
            secrets.self_signing = Some(text(&cross_signing.self_signing)?);
            secrets.user_signing = Some(text(&cross_signing.user_signing)?);
        }
        if let Some(key_backup) = keys.key_backup {
            secrets.key_backup = Some(text(&key_backup.key)?);
            secrets.key_backup_version = Some(key_backup.version);
        }
        // Which key it goes with is known only with the key identity.
        secrets.record_key = unless_unreadable(self.record_key_for_backup().await)?.flatten();
        Ok(secrets)
    }

    /// Keeps the seed and the chain in a backup or a key file as this
    /// device's key identity, to log in with
    /// (`BackupInfo::can_log_in` in C1). Before anybody is logged in here,
    /// or with the key identity that is here already, whose seed comes back
    /// when nobody could read it here any more. Fails with `NotFound`
    /// [`NO_KEY`](crate::backup::codes::NO_KEY) when the backup has none, and with
    /// `KEY_IDENTITY_EXISTS` when another one is here.
    pub async fn restore_from_backup(&self, front: &Front) -> Result<OwnKeyIdentity> {
        let StoredKey(key) = StoredKey::from_backup(front)?;
        let mut known = self.own.lock().await;
        match self.own_of(&mut known).await? {
            Some(own) if *own == key.own => drop(self.keep_seed(&own, &key.seed).await?),
            Some(_) => return Err(key_identity_exists()),
            None => self.keep_own_key(&mut known, &key).await?,
        }
        drop(known);
        if let Some(identity) = &front.identity {
            self.keep_declared_ts(&key.own, identity).await?;
        }
        Ok(key.own.identity())
    }

    /// Who wrote the backup that begins with `front`, as this device can
    /// tell now. For a regular account that held no identity here yet this
    /// asks the server.
    pub async fn backup_origin(&self, front: &Front) -> Result<Origin> {
        let Ok(user) = self.session_user() else {
            return Ok(Origin::Unknown);
        };
        if user != front.user_id {
            return Ok(Origin::Unknown);
        }
        let own = self.own().await?.filter(|own| own.user_id == user);
        let mut master_key = None;
        if contacts::root_id(&user).is_none() {
            master_key = self.crypto.last_held_master_key().await?;
            if master_key.is_none() {
                master_key = self.crypto.own_cross_signing().await?.master_key;
            }
        }
        let phone = LoggedIn {
            user_id: &user,
            current_key: own.as_ref().map(|own| own.chain.current_key()),
            chain: own.as_ref().map(|own| &own.chain),
            master_key: master_key.as_ref().and_then(master_key_bytes),
        };
        Ok(origin(front, &phone))
    }

    // -----------------------------------------------------------------------
    // Taking the keys

    /// Takes the keys of the user's own backup
    /// ([`Origin::Own`]) that this device lacks: the private keys when they
    /// are the account's present ones, then the record key when it belongs to
    /// them. Keys of another identity, one from before a reset, are left
    /// where they are.
    pub(crate) async fn import_keys(&self, front: &Front) -> Result<KeysTaken> {
        let secrets = &front.secrets;
        let cross_signing = match (&secrets.master, &secrets.self_signing, &secrets.user_signing) {
            (Some(master), Some(self_signing), Some(user_signing)) => Some(CrossSigningKeys {
                master: secret(master),
                self_signing: secret(self_signing),
                user_signing: secret(user_signing),
            }),
            _ => None,
        };
        let key_backup = match (&secrets.key_backup, &secrets.key_backup_version) {
            (Some(key), Some(version)) => Some(KeyBackupKey {
                version: version.clone(),
                key: secret(key),
            }),
            _ => None,
        };
        let mut keys = PrivateKeys {
            cross_signing,
            key_backup,
        };
        let record_key = secrets.record_key.as_ref();
        let record_key = record_key.map(|text| BoundRecordKey::read_secret(text));
        if let Some(Ok(record_key)) = &record_key {
            // A phone that has the identity asks the user for nothing any more,
            // so this comes first and waits for it.
            self.keep_record_key_of_backup(record_key).await?;
        }
        if keys != PrivateKeys::default() {
            let failed_with = |taken: &Result<_>, code: &str| taken.as_ref().is_err_and(|e: &UsirError| e.code == code);
            let mut taken = self.crypto.import_private_keys(&keys).await;
            if failed_with(&taken, matrix_codes::CROSS_SIGNING_MISMATCH)
                && keys.key_backup.is_some()
                && keys.cross_signing.take().is_some()
            {
                // The key backup may still be the same one, for a device that
                // holds the present private keys itself.
                taken = self.crypto.import_private_keys(&keys).await;
            }
            let of_another_identity = failed_with(&taken, matrix_codes::CROSS_SIGNING_MISMATCH)
                || failed_with(&taken, matrix_codes::CROSS_SIGNING_KEYS_MISSING);
            if !of_another_identity {
                taken?;
            }
        }
        if let Some(own) = self.own().await?.filter(|own| own.user_id == front.user_id)
            && let Some(identity) = &front.identity
        {
            self.keep_declared_ts(&own, identity).await?;
        }
        match record_key {
            Some(Ok(record_key)) => self.keep_record_key_of_backup(&record_key).await?,
            Some(Err(RecordKeyError::UnsupportedVersion)) => return Ok(KeysTaken::UpdateNeeded),
            Some(Err(_)) | None => {}
        }
        Ok(KeysTaken::All)
    }

    /// Lets the next declaration be later than the one in the backup, which
    /// this identity may have signed on another phone after the last one that
    /// the server shows here.
    async fn keep_declared_ts(&self, own: &Own, identity: &BackupIdentity) -> Result<()> {
        let declared = identity
            .declaration
            .as_ref()
            .and_then(|declaration| declaration::signed_ts(declaration, own.user_id.as_str()).ok())
            .filter(|(keys, _)| keys == own.chain.keys())
            .map(|(_, ts)| ts);
        let mut mutations = Vec::new();
        let known: Option<i64> = self.stored(DECLARED_TS_RECORD).await?;
        put_changed(
            &mut mutations,
            DECLARED_TS_RECORD.to_owned(),
            &known,
            &declared.max(known),
        );
        if !mutations.is_empty() {
            self.archive.commit(mutations).await?;
        }
        Ok(())
    }

    /// Takes room keys of a backup.
    pub(crate) async fn import_room_keys(&self, room_keys: Vec<Json>) -> Result<RoomKeysImported> {
        self.crypto.import_room_keys(room_keys).await
    }

    // -----------------------------------------------------------------------
    // Taking what is remembered about contacts

    /// Puts what the user's own backup, written at `created`, remembers about
    /// contacts and about the own identity together with what this device
    /// does. `records` are those of this module in the backup, by key. Answers
    /// how many of them cannot be read. The same records once more change
    /// nothing.
    pub(crate) async fn import_contacts(&self, records: Vec<(String, Vec<u8>)>, created: Timestamp) -> Result<u64> {
        let mut unreadable = 0;
        let mut contacts = BTreeMap::new();
        for (key, value) in &records {
            if key == STANDING_RECORD
                && let Ok(theirs) = serde_json::from_slice::<Notes>(value)
            {
                self.note(|notes| notes.join(theirs)).await?;
            } else if key == STORAGE_KEYS_RECORD
                && let Ok(theirs) = serde_json::from_slice(value)
                && let Some(theirs) = StorageKeys::of_account(&theirs)
            {
                self.remember_keys(|keys| keys.join(theirs)).await?;
            } else if read_contact(&mut contacts, key, value, created.as_millis()).is_none() {
                unreadable += 1;
            }
        }
        let mut contacts = contacts.into_iter().peekable();
        while contacts.peek().is_some() {
            let _one = self.remembering.lock().await;
            let signer = self.signer().await?;
            let (mut mutations, mut events) = (Vec::new(), Vec::new());
            for (contact, theirs) in contacts.by_ref().take(CONTACTS) {
                let before = self.memory(&contact).await?;
                let (after, changed) = before.join(theirs, signer.as_ref());
                put_memory(&mut mutations, &contact, &before, &after);
                events.extend(changed);
            }
            if !mutations.is_empty() {
                self.archive.commit(mutations).await?;
            }
            events.into_iter().for_each(|event| self.send(event));
        }
        Ok(unreadable)
    }

    /// Everything this device remembers about a contact.
    async fn memory(&self, contact: &ContactKey) -> Result<Memory> {
        let mut memory = Memory::default();
        match contact {
            ContactKey::Root(root_id) => {
                memory.root = self.stored(&root_record(root_id)).await?;
                memory.scan = self.stored(&scan_record(root_id)).await?;
                // Every account of a key identity starts with its root ID.
                let start = format!("@k{root_id}:");
                memory.in_person = self.stored_by_user("in_person/", &start).await?;
                memory.mismatch = self.stored_by_user("mismatch/", &start).await?;
                memory.last = self.stored_by_user("check/", &start).await?;
            }
            ContactKey::Account(user) => {
                let accepted = self.stored(&accepted_record(user)).await?;
                memory
                    .accepted
                    .extend(accepted.map(|accepted| (user.clone(), accepted)));
                let in_person = self.stored(&in_person_record(user)).await?;
                memory
                    .in_person
                    .extend(in_person.map(|master_key| (user.clone(), master_key)));
                let mismatch = self.stored(&mismatch_record(user)).await?;
                memory
                    .mismatch
                    .extend(mismatch.map(|mismatch| (user.clone(), mismatch)));
                let last = self.stored(&check_record(user)).await?;
                memory.last.extend(last.map(|last| (user.clone(), last)));
            }
        }
        Ok(memory)
    }

    /// The records `<kind><user>` of the users whose ID starts with `start`.
    async fn stored_by_user<T: DeserializeOwned>(&self, kind: &str, start: &str) -> Result<BTreeMap<UserId, T>> {
        let records = self.archive.records(MODULE, &format!("{kind}{start}")).await?;
        let read = |(key, value): (String, Vec<u8>)| Ok((UserId::new(&key[kind.len()..]), read_stored(&value)?));
        records.into_iter().map(read).collect()
    }
}

/// What a backup begins with of the account `user` while nobody is logged in to
/// it: its messages are in `archive`, on this phone, whose secure storage
/// `secrets` is. Otherwise as [`DeviceIdentity::backup_front`]. The private
/// keys are gone with the login, so the backup of a regular account can later
/// only be read.
pub async fn kept_front(
    user: &UserId,
    secrets: &dyn SecretStore,
    archive: &dyn Archive,
    now: Timestamp,
) -> Result<Front> {
    Ok(Front {
        user_id: user.clone(),
        created: now,
        identity: identity_for_backup(user, OwnKey::read(secrets), archive).await?,
        secrets: BackupSecrets::default(),
    })
}

/// The seed and the chain of `user`, if `key` reads that key identity. For any
/// other account it does not matter what this device stores.
async fn identity_for_backup(
    user: &UserId,
    key: impl Future<Output = Result<Option<OwnKey>>>,
    archive: &dyn Archive,
) -> Result<Option<BackupIdentity>> {
    if contacts::root_id(user).is_none() {
        return Ok(None);
    }
    let key = unless_unreadable(key.await)?.flatten();
    let Some(key) = key.filter(|key| key.own.user_id == *user) else {
        return Ok(None);
    };
    Ok(Some(BackupIdentity {
        seed: key.seed,
        chain: key.own.chain,
        declaration: last_signed(archive).await?,
    }))
}

/// `None` when `read` failed because nobody can read this device's key
/// identity any more.
fn unless_unreadable<T>(read: Result<T>) -> Result<Option<T>> {
    match read {
        Err(error) if error.code == codes::KEY_IDENTITY_UNREADABLE => Ok(None),
        read => read.map(Some),
    }
}

/// Reads a record of a backup into what that remembers about its contact.
/// `None` when this version cannot read it, or no device writes it.
fn read_contact(contacts: &mut BTreeMap<ContactKey, Memory>, key: &str, value: &[u8], created_ts: i64) -> Option<()> {
    let (kind, of) = key.split_once('/')?;
    let user = UserId::new(of);
    match kind {
        "root" => {
            let root: RootMemory = serde_json::from_slice(value).ok()?;
            let root = root.taken_over(of, created_ts)?;
            contacts.entry(ContactKey::Root(of.to_owned())).or_default().root = Some(root);
        }
        "scan" => {
            let scan: Scan = serde_json::from_slice(value).ok()?;
            let scan = scan.taken_over(of)?;
            contacts.entry(ContactKey::Root(of.to_owned())).or_default().scan = Some(scan);
        }
        "accepted" if contacts::root_id(&user).is_none() => {
            let accepted: Accepted = serde_json::from_slice(value).ok()?;
            let memory = contacts.entry(ContactKey::of(&user)).or_default();
            memory.accepted.insert(user, accepted.taken_over(created_ts));
        }
        "in_person" => {
            let master_key = serde_json::from_slice(value).ok()?;
            let memory = contacts.entry(ContactKey::of(&user)).or_default();
            memory.in_person.insert(user, master_key);
        }
        "mismatch" => {
            let mismatch: Mismatch = serde_json::from_slice(value).ok()?;
            let mismatch = mismatch.taken_over(&user, created_ts)?;
            let memory = contacts.entry(ContactKey::of(&user)).or_default();
            memory.mismatch.insert(user, mismatch);
        }
        _ => return None,
    }
    Some(())
}

/// Writes what `after` remembers about `contact` and `before` did not.
fn put_memory(mutations: &mut Vec<Mutation>, contact: &ContactKey, before: &Memory, after: &Memory) {
    if let ContactKey::Root(root_id) = contact {
        put_changed(mutations, root_record(root_id), &before.root, &after.root);
        put_changed(mutations, scan_record(root_id), &before.scan, &after.scan);
    }
    // Joining takes no account away.
    for (user, accepted) in &after.accepted {
        let before = before.accepted.get(user).cloned();
        put_changed(mutations, accepted_record(user), &before, &Some(accepted.clone()));
    }
    for (user, master_key) in &after.in_person {
        let before = before.in_person.get(user).cloned();
        put_changed(mutations, in_person_record(user), &before, &Some(master_key.clone()));
    }
    for (user, mismatch) in &after.mismatch {
        let before = before.mismatch.get(user).cloned();
        put_changed(mutations, mismatch_record(user), &before, &Some(mismatch.clone()));
    }
    for (user, last) in &after.last {
        let before = before.last.get(user).cloned();
        put_changed(mutations, check_record(user), &before, &Some(last.clone()));
    }
}

/// A secret of C2 as a backup has it.
fn text(secret: &SecretBytes) -> Result<Zeroizing<String>> {
    let text = std::str::from_utf8(secret.expose());
    let text = text.map_err(|_| UsirError::internal("a private key that is no text"))?;
    Ok(Zeroizing::new(text.to_owned()))
}

/// A secret of a backup as C2 takes it.
fn secret(text: &Zeroizing<String>) -> SecretBytes {
    SecretBytes::new(text.as_bytes().to_vec())
}
