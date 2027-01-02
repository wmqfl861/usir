// SPDX-License-Identifier: AGPL-3.0-only

//! What this device takes over from the one that the phone was before, when the
//! user had to log in again on it (`identity.md`, "重新登录的手机"). That one
//! still has its keys in its stores, although the server takes nothing from it
//! any more.
//!
//! Whoever calls this has made sure that nobody else has had the account since,
//! and that both are of the same one.

use std::future::ready;

use futures::stream::TryChunksError;
use futures::{StreamExt as _, TryStreamExt as _};
use usir_types::crypto::PrivateKeys;
use usir_types::matrix::{Device, codes as matrix_codes};
use usir_types::{Result, UsirError};

use super::DeviceIdentity;
use super::set_up::may_work_later;

/// How many room keys are taken at once.
pub(super) const ROOM_KEYS: usize = 256;

impl DeviceIdentity {
    /// Takes the private keys of the account from `before`, with which this
    /// device then signs itself: the user need not bring them, and contacts see
    /// the same identity. This device also goes on with starting over
    /// ([`Self::start_reset`]) where that one had to stop. To be called before
    /// [`Self::set_up`], which does the rest. Can be called again, and does
    /// nothing when this device holds the identity by then.
    ///
    /// Answers whether `before` is of no more use for that. `false` as long as
    /// it has private keys that cannot be taken, such as when the server shows
    /// another identity for now.
    ///
    /// The seed of a key identity brings them back as well ([`Self::set_up`]),
    /// but only from a server that has them: `before` may not have got to
    /// storing them there, or the server has lost them since.
    ///
    /// Fails only when it may work later.
    pub async fn take_private_keys_of(&self, before: &Device) -> Result<bool> {
        let _one = self.setting_up.lock().await;
        if self.crypto.held_master_key().await?.is_none() {
            let keys = match before.crypto.export_private_keys().await {
                // It paused to replace the key. Nobody goes on with that there,
                // and these are the private keys that were about to go.
                Err(error) if error.code == matrix_codes::KEY_ROTATION_UNDER_WAY => None,
                keys => unless_lost(keys)?,
            };
            let Some(keys) = keys else {
                return Ok(true);
            };
            let has_identity = keys.cross_signing.is_some();
            if keys != PrivateKeys::default() && unless_lost(self.take_private_keys(keys).await)? != Some(true) {
                return Ok(!has_identity);
            }
        }
        if let Some(session) = before.matrix.session() {
            self.go_on_with_reset_of(&session.device_id).await?;
        }
        Ok(true)
    }

    /// Takes the room keys of `before` that this device lacks. The last ones
    /// may not have got to the key backup, and a regular account that nothing
    /// recovers has none. To be called after [`Self::set_up`]: what comes from
    /// the key backup does not go there once more.
    ///
    /// Nobody vouches for them, as for those of a backup. Can be called again.
    /// Fails only when it may work later.
    pub async fn take_room_keys_of(&self, before: &Device) -> Result<()> {
        let Some(room_keys) = unless_lost(before.crypto.export_room_keys().await)? else {
            return Ok(());
        };
        // The store is read room by room, and nobody gets past one that is lost.
        let mut room_keys = room_keys
            .map(unless_lost)
            .try_take_while(|room_key| ready(Ok(room_key.is_some())))
            .try_chunks(ROOM_KEYS);
        while let Some(some) = room_keys.try_next().await.map_err(|TryChunksError(_, error)| error)? {
            let some = some.into_iter().flatten().collect();
            unless_lost(self.crypto.import_room_keys(some).await)?;
        }
        Ok(())
    }
}

/// What came of something with the keys from before; `None` when they are lost.
/// This device goes on without them then. An error only when it may work later.
fn unless_lost<T>(done: Result<T, UsirError>) -> Result<Option<T>> {
    match done {
        Err(error) if may_work_later(&error) => Err(error),
        done => Ok(done.ok()),
    }
}
