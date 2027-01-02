// SPDX-License-Identifier: AGPL-3.0-only

//! What a phone gets back from the server when the user asks for it (C1
//! `BackupApi::restore_from_server`): first the keys of the account, and then
//! the room keys of its messages, which take minutes when there are many.
//! What else follows from that this phone does by itself, once it has the
//! account (`set_up.rs`).

use std::future::ready;

use futures::FutureExt;
use futures::future::BoxFuture;
use tokio::sync::watch;
use usir_types::archive::codes::STORAGE_FULL;
use usir_types::crypto::RecoveryOutcome;
use usir_types::matrix::codes;
use usir_types::{ErrorKind, Result, UsirError};

use super::{Connection, Modules, Online};

/// What fetches the room keys, and tells how many have come. `None` when the
/// server has none that this phone can open.
pub type RoomKeys = BoxFuture<'static, Result<Option<u64>>>;

impl Online {
    /// Takes the keys of the account from the server with what the user typed,
    /// or with nothing ([`DeviceIdentity::restore_keys`]). What this gives has
    /// to run then: it fetches the room keys
    /// ([`DeviceIdentity::restore_room_keys`]). It can be dropped halfway, and
    /// does not hold on to the app. A phone that has only just logged in waits
    /// for its first sync when there are any to fetch.
    ///
    /// Both fail as those do, and as [`Self::with`].
    ///
    /// [`DeviceIdentity::restore_keys`]: usir_security::provider::DeviceIdentity::restore_keys
    /// [`DeviceIdentity::restore_room_keys`]: usir_security::provider::DeviceIdentity::restore_room_keys
    pub async fn restore_from_server(&self, secret: Option<&str>) -> Result<RoomKeys> {
        let connection = self.connection();
        let restored = self.with(|modules| async move {
            let at_keys = modules.user_is_at_keys();
            let restored = synced(connection, || modules.identity.restore_keys(secret)).await;
            modules.security.look().await;
            restored.map(|outcome| (outcome, at_keys))
        });
        let (outcome, at_keys) = restored.await?;
        Ok(match outcome {
            RecoveryOutcome::Complete => {
                let connection = self.connection();
                let room_keys = self.with(|modules| room_keys(modules, connection));
                room_keys.inspect(move |_| drop(at_keys)).boxed()
            }
            RecoveryOutcome::WithoutKeyBackup => ready(Ok(None)).boxed(),
        })
    }
}

async fn room_keys(modules: Modules, connection: watch::Receiver<Connection>) -> Result<Option<u64>> {
    synced(connection, || modules.identity.restore_room_keys()).await
}

/// What `work` gives, which it does once more when it fails because this phone
/// has only just logged in: its first sync tells which rooms it has room keys
/// to fetch for. Fails as `work` and as [`connected`].
pub(super) async fn synced<T, F>(connection: watch::Receiver<Connection>, work: impl Fn() -> F) -> Result<T>
where
    F: Future<Output = Result<T>>,
{
    match work().await {
        Err(error) if error.code == codes::NOT_SYNCED => {}
        done => return done,
    }
    connected(connection).await?;
    work().await
}

/// Waits until this phone has synced. Fails with `Network` when it has tried,
/// and does not reach the server, and with [`STORAGE_FULL`] when it has no
/// space for what comes.
pub(super) async fn connected(mut connection: watch::Receiver<Connection>) -> Result<()> {
    let has_tried = |now: &Connection| !matches!(now, Connection::Idle | Connection::Connecting);
    match connection.wait_for(has_tried).await.as_deref() {
        Ok(Connection::Connected) => Ok(()),
        Ok(Connection::StorageFull) => Err(UsirError::new(
            ErrorKind::Conflict,
            STORAGE_FULL,
            "this phone has no space for a sync",
        )),
        _ => Err(UsirError::network("this phone does not reach the server")),
    }
}
