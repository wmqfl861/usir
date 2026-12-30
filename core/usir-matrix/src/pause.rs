// SPDX-License-Identifier: AGPL-3.0-only

//! The pause of a key rotation (C7 `identity.md`, "停下的几件事"):
//! [`usir_types::CryptoGateway::pause_for_key_rotation`].
//!
//! From the moment a rotation is submitted until the new identity
//! declaration is out, this device still has the old cross-signing keys and
//! the old key backup, and so has whoever has the old seed. Everything that
//! could hand them something new asks [`RotationPause`] first:
//! - the crypto store ([`crate::stores`]) tells matrix-sdk that no room key
//!   is left to back up, except in the backup version started during the
//!   pause, and neither keeps nor shows the backup keys that other devices
//!   of the account sent;
//! - the key rules ([`crate::key_rules`]) refuse every outbound room key;
//! - the client ([`crate::client`]) refuses what would store or use the old
//!   keys, calls no identity verified, and has matrix-sdk answer no other
//!   device of the account that asks for a room key.
//!
//! The pause is written to the crypto store before it begins and read back
//! before matrix-sdk starts any task, so a restart leaves no gap: a rotation
//! whose answer was lost may have succeeded.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

use futures::lock::Mutex as AsyncMutex;
use matrix_sdk_base::crypto::store::DynCryptoStore;
use serde_json::{Value, json};
use usir_types::matrix::codes;
use usir_types::{ErrorKind, MasterKey, Result, UsirError};

use crate::error::stores_error;

/// The custom value of the crypto store that keeps the pause.
const STORE_KEY: &str = "org.usir.key_rotation_pause";

/// What a pause remembers since it began.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Paused {
    /// The master key, unpadded base64, that the last reset of cross-signing
    /// started during the pause made. Nothing else tells that reset from what
    /// a server and an old phone can show together: the server any master
    /// key, and the phone its private keys.
    reset: Option<String>,
    /// The key backup version this device started during the pause: the only
    /// one it uploads room keys to.
    backup: Option<String>,
}

impl Paused {
    fn to_bytes(&self) -> Vec<u8> {
        json!({ "v": 1, "reset": self.reset, "backup": self.backup })
            .to_string()
            .into_bytes()
    }

    /// `None` for anything but what [`Self::to_bytes`] writes.
    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(bytes).ok()?;
        let text = |name: &str| match value.get(name)? {
            Value::Null => Some(None),
            Value::String(text) => Some(Some(text.clone())),
            _ => None,
        };
        (value.get("v")? == 1).then_some(())?;
        Some(Self {
            reset: text("reset")?,
            backup: text("backup")?,
        })
    }
}

/// Whether a key rotation pauses this device, shared by the client, its key
/// rules and its crypto store.
#[derive(Debug, Default)]
pub(crate) struct RotationPause {
    paused: RwLock<Option<Paused>>,
    /// How many calls take new private cross-signing keys right now
    /// ([`Self::close_inbox`]).
    inbox_closed: AtomicUsize,
    /// One change of the pause at a time, in the store and in memory.
    changes: AsyncMutex<()>,
}

impl RotationPause {
    /// The pause that `store` keeps. A value nobody can read is an error: a
    /// guess would either end a pause or start one.
    pub(crate) async fn load(store: &DynCryptoStore) -> Result<Self> {
        let stored = store
            .get_custom_value(STORE_KEY)
            .await
            .map_err(|e| stores_error("read the pause of a key rotation", &e))?;
        let paused = match stored {
            None => None,
            Some(bytes) => Some(
                Paused::from_bytes(&bytes)
                    .ok_or_else(|| UsirError::internal("the stored pause of a key rotation cannot be read"))?,
            ),
        };
        Ok(Self {
            paused: RwLock::new(paused),
            ..Self::default()
        })
    }

    fn read(&self) -> RwLockReadGuard<'_, Option<Paused>> {
        self.paused.read().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn write(&self) -> RwLockWriteGuard<'_, Option<Paused>> {
        self.paused.write().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Whether a rotation pauses this device.
    pub(crate) fn is_paused(&self) -> bool {
        self.read().is_some()
    }

    /// Begins the pause. One that is under way already keeps what it
    /// remembers.
    pub(crate) async fn begin(&self, store: &DynCryptoStore) -> Result<()> {
        let _one_at_a_time = self.changes.lock().await;
        if self.is_paused() {
            return Ok(());
        }
        self.keep(store, Paused::default()).await
    }

    /// Keeps `paused`, in the store first: what holds in memory holds after a
    /// restart.
    async fn keep(&self, store: &DynCryptoStore, paused: Paused) -> Result<()> {
        store
            .set_custom_value(STORE_KEY, paused.to_bytes())
            .await
            .map_err(|e| UsirError::internal(format!("keep the pause of a key rotation: {e}")))?;
        *self.write() = Some(paused);
        Ok(())
    }

    /// Ends the pause, if there is one.
    pub(crate) async fn end(&self, store: &DynCryptoStore) -> Result<()> {
        let _one_at_a_time = self.changes.lock().await;
        if !self.is_paused() {
            return Ok(());
        }
        store
            .remove_custom_value(STORE_KEY)
            .await
            .map_err(|e| UsirError::internal(format!("end the pause of a key rotation: {e}")))?;
        *self.write() = None;
        Ok(())
    }

    /// Notes the master key that a reset of cross-signing has just made, in
    /// place of the one before. Nothing to do outside a pause.
    pub(crate) async fn note_reset(&self, store: &DynCryptoStore, master_key: &MasterKey) -> Result<()> {
        let _one_at_a_time = self.changes.lock().await;
        let Some(mut paused) = self.read().clone() else {
            return Ok(());
        };
        paused.reset = Some(master_key.as_str().to_owned());
        self.keep(store, paused).await
    }

    /// Lets room keys go to key backup version `version`, which this device
    /// has just started. Nothing to do outside a pause.
    pub(crate) async fn allow_backup(&self, store: &DynCryptoStore, version: &str) -> Result<()> {
        let _one_at_a_time = self.changes.lock().await;
        let Some(mut paused) = self.read().clone() else {
            return Ok(());
        };
        paused.backup = Some(version.to_owned());
        self.keep(store, paused).await
    }

    /// Whether room keys may go to key backup version `version`.
    pub(crate) fn takes_uploads(&self, version: &str) -> bool {
        match self.read().as_ref() {
            Some(paused) => paused.backup.as_deref() == Some(version),
            None => true,
        }
    }

    /// The master key that the last reset of cross-signing since the pause
    /// began made; `None` before one, and outside a pause.
    pub(crate) fn reset_master_key(&self) -> Option<MasterKey> {
        self.read()
            .as_ref()
            .and_then(|paused| paused.reset.clone())
            .map(MasterKey::new)
    }

    /// Takes no backup key from other devices of the account until the
    /// answer is dropped: while this device replaces its private
    /// cross-signing keys, a device that the old keys signed still counts.
    pub(crate) fn close_inbox(&self) -> InboxClosed<'_> {
        self.inbox_closed.fetch_add(1, Ordering::SeqCst);
        InboxClosed(self)
    }

    /// Whether backup keys from other devices of the account may be taken.
    pub(crate) fn takes_secrets(&self) -> bool {
        self.inbox_closed.load(Ordering::SeqCst) == 0 && !self.is_paused()
    }
}

/// See [`RotationPause::close_inbox`].
pub(crate) struct InboxClosed<'a>(&'a RotationPause);

impl Drop for InboxClosed<'_> {
    fn drop(&mut self) {
        self.0.inbox_closed.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The error of what a pause holds back.
pub(crate) fn under_way() -> UsirError {
    UsirError::new(
        ErrorKind::Unavailable,
        codes::KEY_ROTATION_UNDER_WAY,
        "a key rotation pauses this device",
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use matrix_sdk_base::crypto::store::{IntoCryptoStore, MemoryStore};

    use super::*;

    fn store() -> Arc<DynCryptoStore> {
        MemoryStore::new().into_crypto_store()
    }

    #[tokio::test]
    async fn a_pause_and_what_it_remembers_outlive_a_restart() {
        let store = store();
        let pause = RotationPause::load(store.as_ref()).await.unwrap();
        assert!(!pause.is_paused());
        assert!(pause.takes_uploads("1") && pause.takes_secrets());
        // Outside a pause no reset is remembered.
        let [early, first, second] = ["early", "first", "second"].map(MasterKey::new);
        pause.note_reset(store.as_ref(), &early).await.unwrap();

        pause.begin(store.as_ref()).await.unwrap();
        for pause in [&pause, &RotationPause::load(store.as_ref()).await.unwrap()] {
            assert!(pause.is_paused());
            assert!(!pause.takes_uploads("1") && !pause.takes_secrets());
            assert_eq!(pause.reset_master_key(), None);
        }

        pause.note_reset(store.as_ref(), &first).await.unwrap();
        pause.allow_backup(store.as_ref(), "2").await.unwrap();
        // Beginning again changes nothing.
        pause.begin(store.as_ref()).await.unwrap();
        for pause in [&pause, &RotationPause::load(store.as_ref()).await.unwrap()] {
            assert!(!pause.takes_uploads("1") && pause.takes_uploads("2"));
            assert_eq!(pause.reset_master_key().as_ref(), Some(&first));
        }
        // Another reset counts instead of the one before.
        pause.note_reset(store.as_ref(), &second).await.unwrap();
        for pause in [&pause, &RotationPause::load(store.as_ref()).await.unwrap()] {
            assert_eq!(pause.reset_master_key().as_ref(), Some(&second));
            assert!(pause.takes_uploads("2"));
        }

        pause.end(store.as_ref()).await.unwrap();
        for pause in [&pause, &RotationPause::load(store.as_ref()).await.unwrap()] {
            assert!(!pause.is_paused() && pause.takes_uploads("1") && pause.takes_secrets());
            assert_eq!(pause.reset_master_key(), None);
        }
        // Outside a pause no version is remembered.
        pause.allow_backup(store.as_ref(), "3").await.unwrap();
        assert!(!RotationPause::load(store.as_ref()).await.unwrap().is_paused());
    }

    #[tokio::test]
    async fn an_unreadable_pause_is_an_error() {
        for bytes in [
            &b"not json"[..],
            b"{}",
            br#"{"v":2,"reset":null,"backup":null}"#,
            br#"{"v":1,"reset":null}"#,
            br#"{"v":1,"reset":7,"backup":null}"#,
        ] {
            let store = store();
            store.set_custom_value(STORE_KEY, bytes.to_vec()).await.unwrap();
            RotationPause::load(store.as_ref()).await.unwrap_err();
        }
    }

    #[test]
    fn the_inbox_opens_when_the_last_guard_goes() {
        let pause = RotationPause::default();
        let first = pause.close_inbox();
        let second = pause.close_inbox();
        assert!(!pause.takes_secrets());
        drop(first);
        assert!(!pause.takes_secrets());
        drop(second);
        assert!(pause.takes_secrets());
    }
}
