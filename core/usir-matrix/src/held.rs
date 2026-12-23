// SPDX-License-Identifier: AGPL-3.0-only

//! The identities of the account whose three private cross-signing keys this
//! device has held, by their master keys.
//!
//! matrix-sdk goes by the identity that the server shows: when that is
//! another one it drops the private keys here, and nothing tells any more
//! which identity this device used. A server could then show one from before
//! a reset again. Its private keys are in the user's own old backup file, and
//! in the secret storage of that time, which the user's secret may still open;
//! taking them would undo the reset, which was perhaps made because somebody
//! else had them. So this device notes each identity before it takes its
//! private keys, in its crypto store, and never goes back to one that it held
//! before the last one ([`crate::recovery::Recovery`]). Master keys are never
//! used twice, so that refuses nobody who tells the truth.
//!
//! An identity that this device makes itself is noted once the server has it:
//! until then it is not the account's, whatever matrix-sdk says.

use futures::lock::Mutex as AsyncMutex;
use matrix_sdk_base::crypto::store::DynCryptoStore;
use serde_json::{Value, json};
use usir_types::{MasterKey, Result, UsirError};

/// The custom value of the crypto store that keeps the list.
const STORE_KEY: &str = "org.usir.held_master_keys";

/// The list, the identity held last at the end. The lock is for changing it.
#[derive(Debug, Default)]
pub(crate) struct HeldIdentities(AsyncMutex<()>);

impl HeldIdentities {
    /// Notes `master_key` as the one held last, unless it is noted already.
    pub(crate) async fn note(&self, store: &DynCryptoStore, master_key: &MasterKey) -> Result<()> {
        let _one_at_a_time = self.0.lock().await;
        let mut keys = load(store).await?;
        if keys.contains(master_key) {
            return Ok(());
        }
        keys.push(master_key.clone());
        store
            .set_custom_value(STORE_KEY, to_bytes(&keys))
            .await
            .map_err(|e| UsirError::internal(format!("note the identity of the account: {e}")))
    }
}

/// The master keys that `store` has noted. A value nobody can read is an
/// error: without it nothing says which identities are replaced.
pub(crate) async fn load(store: &DynCryptoStore) -> Result<Vec<MasterKey>> {
    let stored = store
        .get_custom_value(STORE_KEY)
        .await
        .map_err(|e| UsirError::internal(format!("read the identities of the account: {e}")))?;
    match stored {
        None => Ok(Vec::new()),
        Some(bytes) => {
            from_bytes(&bytes).ok_or_else(|| UsirError::internal("the stored identities of the account cannot be read"))
        }
    }
}

/// Whether `held` has `master_key` before its last one.
pub(crate) fn is_replaced(held: &[MasterKey], master_key: &MasterKey) -> bool {
    held.split_last()
        .is_some_and(|(last, earlier)| last != master_key && earlier.contains(master_key))
}

fn to_bytes(keys: &[MasterKey]) -> Vec<u8> {
    let keys: Vec<&str> = keys.iter().map(MasterKey::as_str).collect();
    json!({ "v": 1, "keys": keys }).to_string().into_bytes()
}

/// `None` for anything but what [`to_bytes`] writes.
fn from_bytes(bytes: &[u8]) -> Option<Vec<MasterKey>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    (value.get("v")? == 1).then_some(())?;
    let keys = value.get("keys")?.as_array()?;
    keys.iter().map(|key| Some(MasterKey::new(key.as_str()?))).collect()
}

#[cfg(test)]
mod tests {
    use matrix_sdk_base::crypto::store::{IntoCryptoStore, MemoryStore};

    use super::*;

    #[tokio::test]
    async fn the_list_grows_by_what_is_new() {
        let store = MemoryStore::new().into_crypto_store();
        let held = HeldIdentities::default();
        let [first, second] = ["first", "second"].map(MasterKey::new);
        assert_eq!(load(store.as_ref()).await.unwrap(), []);
        for key in [&first, &first, &second, &second, &first] {
            held.note(store.as_ref(), key).await.unwrap();
        }
        let keys = load(store.as_ref()).await.unwrap();
        assert_eq!(keys, [first.clone(), second.clone()]);

        assert!(is_replaced(&keys, &first));
        assert!(!is_replaced(&keys, &second));
        assert!(!is_replaced(&keys, &MasterKey::new("third")));
        assert!(!is_replaced(&[], &first));
        assert!(!is_replaced(&keys[..1], &first));
    }

    #[tokio::test]
    async fn an_unreadable_list_is_an_error() {
        for bytes in [
            &b""[..],
            b"[]",
            b"{}",
            br#"{"v":2,"keys":[]}"#,
            br#"{"v":1,"keys":[1]}"#,
        ] {
            let store = MemoryStore::new().into_crypto_store();
            store.set_custom_value(STORE_KEY, bytes.to_vec()).await.unwrap();
            assert!(load(store.as_ref()).await.is_err());
            let noted = HeldIdentities::default()
                .note(store.as_ref(), &MasterKey::new("new"))
                .await;
            assert!(noted.is_err(), "the list is not written over");
        }
    }
}
