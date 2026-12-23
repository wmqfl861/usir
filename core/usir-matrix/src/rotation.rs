// SPDX-License-Identifier: AGPL-3.0-only

//! The steps of a key rotation in secret storage (C7 `identity.md`,
//! "更换密钥的做法"): the rotation methods of [`usir_types::CryptoGateway`].
//!
//! Secret storage cannot tell an old ciphertext from a new one, and the
//! server can show any it ever got. So no value from before the rotation is
//! ever written under the new key, except in the transition secret
//! ([`usir_types::key_rotation`]), which has a name of its own: first the new
//! key gets the transition secret alone ([`Recovery::prepare`]), then it
//! becomes the default, then new values are stored under it, and last the old
//! keys go with everything under them ([`Recovery::finish_rotation`]).
//!
//! The room keys of the old key backups are downloaded here rather than with
//! matrix-sdk's own download, which takes them only from the version that
//! this device backs up to: with the key of an old version in its store it
//! would also upload to it again. They are imported as if from a file, so
//! they count as not backed up and go to the new version, and they get no
//! time of use for later history invites (ADR 0009). An old version is
//! deleted only once the server shows its room keys in the new one.

use std::collections::{BTreeMap, BTreeSet};

use matrix_sdk::ruma::OwnedRoomId;
use matrix_sdk::ruma::api::client::backup::{delete_backup_version, get_backup_info, get_backup_keys_for_room};
use matrix_sdk_base::crypto::olm::ExportedRoomKey;
use matrix_sdk_base::crypto::store::types::BackupDecryptionKey;
use matrix_sdk_base::crypto::types::RoomKeyBackupInfo;
use serde_json::{Map, Value, json};
use usir_types::canonical_json;
use usir_types::crypto::{KeyRotationChain, KeyRotationPrepared, OldKeyBackups, RecoverySecret};
use usir_types::key_rotation::{
    KEY_ROTATION_SECRET, RotatedBackup, StoredTransition, TransitionSecret, newest_backups,
};
use usir_types::matrix::codes;
use usir_types::{ErrorKind, Result, UsirError};
use zeroize::Zeroizing;

use crate::error::http_error;
use crate::history;
use crate::recovery::{
    BACKUP, KEY_PREFIX, Recovery, Vault, all_secret_names, backup_key_missing, copies, create_key, default_key_id, get,
    incomplete, keys_missing, not_found, not_synced, open_first, opened_by, put, put_copies, readers, store_error,
};

/// The IDs of Megolm sessions, by room.
type SessionIds = BTreeMap<OwnedRoomId, BTreeSet<String>>;

fn not_kept(what: &str) -> UsirError {
    UsirError::new(
        ErrorKind::Unavailable,
        codes::SECRET_NOT_KEPT,
        format!("the server does not show {what} just written to it"),
    )
}

fn newer() -> UsirError {
    UsirError::new(
        ErrorKind::Unsupported,
        codes::KEY_ROTATION_NEWER,
        "a newer app started a key rotation to this secret",
    )
}

fn is_default() -> UsirError {
    UsirError::invalid_input("the new secret opens the default secret storage key already")
}

/// The transition secret in `copies` under the key of `vault`; `None` when
/// there is none. One that cannot be decrypted is as good as malformed.
fn transition(vault: &Vault, copies: &Map<String, Value>) -> Option<StoredTransition> {
    match vault.decrypt(KEY_ROTATION_SECRET, copies) {
        Ok(None) => None,
        Ok(Some(text)) => Some(StoredTransition::read(&text)),
        Err(_) => Some(StoredTransition::Malformed),
    }
}

/// The key backups that a readable transition secret lists.
fn backups_of(transition: Option<StoredTransition>) -> Vec<RotatedBackup> {
    match transition {
        Some(StoredTransition::Read(secret)) => secret.into_backups(),
        _ => Vec::new(),
    }
}

/// `text`, the private key of a key backup, when it is the one that `info`
/// belongs to.
fn fitting(text: &str, info: &RoomKeyBackupInfo) -> Option<Zeroizing<String>> {
    let key = BackupDecryptionKey::from_base64(text).ok()?;
    key.backup_key_matches(info).then(|| Zeroizing::new(key.to_base64()))
}

impl Recovery<'_> {
    pub(crate) async fn prepare(
        &self,
        current: &RecoverySecret,
        new: &RecoverySecret,
        chain: &canonical_json::Value,
    ) -> Result<KeyRotationPrepared> {
        // Refuses what is not a chain before any request.
        TransitionSecret::new(chain, Vec::new())?;
        let default = default_key_id(self.client).await?;
        let keys = self.all_keys().await?;
        let target = opened_by(self.client, &keys, new).await?;
        if target
            .as_ref()
            .is_some_and(|vault| Some(vault.id()) == default.as_deref())
        {
            return Err(is_default());
        }
        let transitions = copies(self.client, KEY_ROTATION_SECRET).await?;
        let prepared = target.as_ref().and_then(|vault| transition(vault, &transitions));
        if matches!(prepared, Some(StoredTransition::Newer)) {
            return Err(newer());
        }

        // The keys that `current` opens and that something needed is under:
        // the default, and what an earlier rotation left.
        let stored = copies(self.client, BACKUP).await?;
        let mut sources = Vec::new();
        for key_id in &keys {
            let is_target = target.as_ref().is_some_and(|vault| vault.id() == key_id);
            if !is_target && (stored.contains_key(key_id) || transitions.contains_key(key_id)) {
                sources.extend(opened_by(self.client, std::slice::from_ref(key_id), current).await?);
            }
        }
        let mut earlier = backups_of(prepared);
        for vault in &sources {
            earlier.extend(backups_of(transition(vault, &transitions)));
        }
        let (backups, unreadable_backup) = self.old_backups(&sources, &stored, earlier).await?;
        let (backups, dropped_backups) = newest_backups(backups);

        let text = TransitionSecret::new(chain, backups)?.to_text();
        let target = match target {
            Some(vault) => vault,
            None => {
                let vault = create_key(self.client, new).await?;
                let shown = get(self.client, &format!("{KEY_PREFIX}{}", vault.id())).await?;
                if shown != Some(vault.description()?) {
                    return Err(not_kept("the new key"));
                }
                vault
            }
        };
        self.write_transition(&target, &text).await?;
        Ok(KeyRotationPrepared {
            dropped_backups,
            unreadable_backup,
        })
    }

    /// The key backups with the keys that read them, newest first: the
    /// server's current version, a version that this device backed up to
    /// before, and `earlier`, those that transition secrets list. Also
    /// answers the current version when none of the keys is its own; `stored`
    /// holds the copies of the backup key in secret storage, which `sources`
    /// decrypt.
    async fn old_backups(
        &self,
        sources: &[Vault],
        stored: &Map<String, Value>,
        earlier: Vec<RotatedBackup>,
    ) -> Result<(Vec<RotatedBackup>, Option<String>)> {
        let current = self.current_backup().await?;
        let held = self
            .store
            .load_backup_keys()
            .await
            .map_err(|e| store_error("read the backup key", e))?;
        let held_key = held.decryption_key.map(|key| Zeroizing::new(key.to_base64()));
        let mut found = Vec::new();
        let mut unreadable = None;
        if let Some(current) = &current {
            let held = held_key.as_ref().and_then(|key| fitting(key, &current.info));
            let from_storage = || {
                sources.iter().find_map(|vault| {
                    let text = vault.decrypt(BACKUP, stored).ok().flatten()?;
                    fitting(std::str::from_utf8(&text).ok()?, &current.info)
                })
            };
            let from_earlier = || {
                let of_version = earlier.iter().filter(|backup| backup.version == current.version);
                of_version
                    .into_iter()
                    .find_map(|backup| fitting(&backup.key, &current.info))
            };
            match held.or_else(from_storage).or_else(from_earlier) {
                Some(key) => found.push(RotatedBackup {
                    version: current.version.clone(),
                    key,
                }),
                None => unreadable = Some(current.version.clone()),
            }
        }
        if let (Some(key), Some(version)) = (held_key, held.backup_version)
            && current.is_none_or(|current| current.version != version)
        {
            found.push(RotatedBackup { version, key });
        }
        found.extend(earlier);
        Ok((found, unreadable))
    }

    /// Writes `text` as the transition secret under the key of `vault`, next
    /// to the copies under other keys, and checks that the server shows it.
    async fn write_transition(&self, vault: &Vault, text: &str) -> Result<()> {
        for _ in 0..2 {
            let mut kept = copies(self.client, KEY_ROTATION_SECRET).await?;
            kept.insert(
                vault.id().to_owned(),
                vault.encrypt(KEY_ROTATION_SECRET, text.as_bytes())?,
            );
            put_copies(self.client, KEY_ROTATION_SECRET, kept).await?;
            let shown = copies(self.client, KEY_ROTATION_SECRET).await?;
            if matches!(vault.decrypt(KEY_ROTATION_SECRET, &shown), Ok(Some(shown)) if shown.as_slice() == text.as_bytes())
            {
                return Ok(());
            }
        }
        Err(not_kept("the transition secret"))
    }

    pub(crate) async fn rotation_chain(&self, recovery: &RecoverySecret) -> Result<KeyRotationChain> {
        let (keys, transitions) = readers(self.client, KEY_ROTATION_SECRET).await?;
        let vault = open_first(self.client, &keys, recovery).await?;
        Ok(match transition(&vault, &transitions) {
            None => KeyRotationChain::Missing,
            Some(StoredTransition::Malformed) => KeyRotationChain::Malformed,
            Some(StoredTransition::Newer) => KeyRotationChain::Newer,
            Some(StoredTransition::Read(secret)) => KeyRotationChain::Chain(secret.chain().clone()),
        })
    }

    /// The key that a rotation to `new` made, to give it up; `None` when
    /// `new` opens none, and an error when it opens the default key.
    pub(crate) async fn key_to_abandon(&self, new: &RecoverySecret) -> Result<Option<Vault>> {
        let target = opened_by(self.client, &self.all_keys().await?, new).await?;
        let default = default_key_id(self.client).await?;
        if target
            .as_ref()
            .is_some_and(|vault| Some(vault.id()) == default.as_deref())
        {
            return Err(is_default());
        }
        Ok(target)
    }

    /// Empties the description of the key of `vault` and removes the
    /// transition secret under it.
    pub(crate) async fn abandon_key(&self, vault: &Vault) -> Result<()> {
        put(self.client, &format!("{KEY_PREFIX}{}", vault.id()), &json!({})).await?;
        let mut transitions = copies(self.client, KEY_ROTATION_SECRET).await?;
        if transitions.remove(vault.id()).is_some() {
            put_copies(self.client, KEY_ROTATION_SECRET, transitions).await?;
        }
        Ok(())
    }

    /// The end of a key rotation; `synced` says whether this device has
    /// completed a sync, without which it knows no rooms to restore the room
    /// keys of.
    pub(crate) async fn finish_rotation(&self, recovery: &RecoverySecret, synced: bool) -> Result<OldKeyBackups> {
        let vault = self.open_default(recovery).await?;
        let transitions = copies(self.client, KEY_ROTATION_SECRET).await?;
        let transition = transition(&vault, &transitions);
        let is_newer = matches!(transition, Some(StoredTransition::Newer));

        // What is new is in place, on this device and under the default key,
        // before anything old goes.
        let held = self.held_cross_signing_keys().await?.ok_or_else(keys_missing)?;
        let current = self.held_backup().await?;
        let listed = match &transition {
            Some(StoredTransition::Read(secret)) => secret.backups(),
            _ => &[],
        };
        let is_old = listed.iter().any(|backup| backup.version == current.version);
        if is_old || !self.pause.takes_uploads(&current.version) {
            return Err(backup_key_missing());
        }
        let stored = self.stored_cross_signing_keys(&vault).await?;
        if !self.are_held(&stored, &held).await {
            return Err(incomplete("current cross-signing key"));
        }
        let stored = vault.decrypt(BACKUP, &copies(self.client, BACKUP).await?)?;
        let reads_current = |text: &[u8]| std::str::from_utf8(text).is_ok_and(|t| fitting(t, &current.info).is_some());
        if !stored.is_some_and(|text| reads_current(&text)) {
            return Err(incomplete(BACKUP));
        }

        // Which of the old versions there are to restore.
        let mut to_restore = Vec::new();
        let mut left = Vec::new();
        for backup in listed {
            let request = get_backup_info::v3::Request::new(backup.version.clone());
            let info = match self.client.send(request).await {
                Ok(response) => response.algorithm.deserialize_as::<RoomKeyBackupInfo>().ok(),
                // Restored and deleted by an earlier run, or deleted by
                // someone else.
                Err(e) if not_found(&e) => continue,
                Err(e) => return Err(http_error("read an old key backup version", &e)),
            };
            let key = BackupDecryptionKey::from_base64(&backup.key).ok();
            match (info, key) {
                (Some(info), Some(key)) if key.backup_key_matches(&info) => to_restore.push((&backup.version, key)),
                _ => left.push(backup.version.clone()),
            }
        }
        if !to_restore.is_empty() && !synced {
            return Err(not_synced());
        }
        let mut room_keys = 0;
        let mut restored = BTreeMap::new();
        for (version, key) in &to_restore {
            room_keys += self.take_room_keys(version, key, &mut restored).await?;
        }
        self.wait_for_upload(&current.version).await?;
        // What the server has in the new version is what the next device
        // gets, so the old ones go only once the server shows it.
        if !self.backup_holds(&current.version, &restored).await? {
            self.reset_backup_state().await?;
            self.wait_for_upload(&current.version).await?;
            if !self.backup_holds(&current.version, &restored).await? {
                return Err(not_kept("the restored room keys"));
            }
        }
        for (version, _) in &to_restore {
            let request = delete_backup_version::v3::Request::new((*version).clone());
            match self.client.send(request).await {
                Ok(_) => {}
                // Gone meanwhile counts as deleted.
                Err(e) if not_found(&e) => {}
                Err(e) => return Err(http_error("delete an old key backup version", &e)),
            }
        }

        self.forget_other_keys(&vault).await?;
        if !is_newer && copies(self.client, KEY_ROTATION_SECRET).await?.contains_key(vault.id()) {
            put_copies(self.client, KEY_ROTATION_SECRET, Map::new()).await?;
        }
        Ok(match transition {
            None => OldKeyBackups::Missing,
            Some(StoredTransition::Malformed) => OldKeyBackups::Malformed,
            Some(StoredTransition::Newer) => OldKeyBackups::Newer,
            Some(StoredTransition::Read(_)) => OldKeyBackups::Restored { room_keys, left },
        })
    }

    /// Imports the room keys that key backup version `version` holds and
    /// `key` decrypts, of every room this device knows but those it knows to
    /// be unencrypted, and adds them to `read`. Answers how many it did not
    /// have, or had only from a later message index.
    async fn take_room_keys(&self, version: &str, key: &BackupDecryptionKey, read: &mut SessionIds) -> Result<u64> {
        let mut taken: usize = 0;
        for room in self.rooms_with_room_keys() {
            let request = get_backup_keys_for_room::v3::Request::new(version.to_owned(), room.clone());
            let response = match self.client.send(request).await {
                Ok(response) => response,
                // Synapse answers an empty list for a room without keys.
                Err(e) if not_found(&e) => continue,
                Err(e) => return Err(http_error("restore room keys from an old key backup", &e)),
            };
            let room_keys: Vec<ExportedRoomKey> = response
                .sessions
                .into_iter()
                .filter_map(|(session_id, data)| {
                    // As matrix-sdk does: one that cannot be read keeps no
                    // other from being restored.
                    let data = data.deserialize().ok()?;
                    let room_key = key.decrypt_session_data(data.session_data).ok()?;
                    Some(ExportedRoomKey::from_backed_up_room_key(
                        room.clone(),
                        session_id,
                        room_key,
                    ))
                })
                .collect();
            if room_keys.is_empty() {
                continue;
            }
            let session_ids = room_keys.iter().map(|key| key.session_id.clone());
            read.entry(room.clone()).or_default().extend(session_ids);
            taken += self.import_room_keys(&room, room_keys).await?;
        }
        Ok(u64::try_from(taken).unwrap_or(u64::MAX))
    }

    /// Whether the server shows in key backup version `version` every room
    /// key of `sessions` that this device has, each from the first message on
    /// that this device can read.
    async fn backup_holds(&self, version: &str, sessions: &SessionIds) -> Result<bool> {
        for (room, session_ids) in sessions {
            let request = get_backup_keys_for_room::v3::Request::new(version.to_owned(), room.clone());
            let shown = match self.client.send(request).await {
                Ok(response) => response.sessions,
                Err(e) if not_found(&e) => return Ok(false),
                Err(e) => return Err(http_error("read the restored room keys in the key backup", &e)),
            };
            for session_id in session_ids {
                let held = self
                    .store
                    .get_inbound_group_session(room, session_id)
                    .await
                    .map_err(|e| store_error("read a restored room key", e))?;
                // One that matrix-sdk could not import is of no use to any
                // device.
                let Some(held) = held else {
                    continue;
                };
                let shown = shown.get(session_id).and_then(|data| data.deserialize().ok());
                if shown.is_none_or(|shown| shown.first_message_index > held.first_known_index().into()) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Imports `room_keys` of `room` as from a file: those this device does
    /// not have, or has only from a later message index.
    async fn import_room_keys(&self, room: &OwnedRoomId, room_keys: Vec<ExportedRoomKey>) -> Result<usize> {
        debug_assert!(room_keys.iter().all(|key| key.room_id == *room));
        let machine = self.base.olm_machine().await;
        let machine = machine
            .as_ref()
            .ok_or_else(|| UsirError::internal("import room keys: no crypto machine"))?;
        let result = history::importing(machine.store().import_exported_room_keys(room_keys, |_, _| {}))
            .await
            .map_err(|e| store_error("import room keys", e))?;
        Ok(result.imported_count)
    }

    /// Leaves every secret with its copy under the key of `vault` alone, or
    /// with none, and empties the descriptions of the keys that the other
    /// copies were under. The descriptions go first: a run that stopped
    /// between the two finds the same keys again when it is repeated.
    async fn forget_other_keys(&self, vault: &Vault) -> Result<()> {
        let mut names = all_secret_names(self.client).await?;
        names.push(KEY_ROTATION_SECRET.to_owned());
        let mut found: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
        let mut others: BTreeSet<String> = BTreeSet::new();
        for name in names {
            let copies = copies(self.client, &name).await?;
            let under_others: Vec<String> = copies.keys().filter(|id| *id != vault.id()).cloned().collect();
            if !under_others.is_empty() {
                others.extend(under_others);
                found.insert(name, copies);
            }
        }
        for key_id in &others {
            put(self.client, &format!("{KEY_PREFIX}{key_id}"), &json!({})).await?;
        }
        for (name, mut copies) in found {
            copies.retain(|key_id, _| key_id == vault.id());
            put_copies(self.client, &name, copies).await?;
        }
        Ok(())
    }
}
