// SPDX-License-Identifier: AGPL-3.0-only

//! Backup files of the account on this phone (WP4): what one is made of, and
//! whether it was the user who wrote one. How they are read and written,
//! [`backup_files`] knows.

use std::path::PathBuf;
use std::sync::Arc;

use futures::stream::BoxStream;
use serde_json::Value as Json;
use tokio::sync::watch;
use usir_security::backup::body::Front;
use usir_security::backup::export::{Export, Exported};
use usir_security::backup::origin::{Origin, has_keys};
use usir_security::password::Password;
use usir_security::provider::kept_front;
use usir_store::SqlArchive;
use usir_types::{DeviceId, Result, Rng, UsirError};

use super::present::{Kept, Present};
use super::{Modules, Online};
use crate::account::State;
use crate::backup_files::{self, Progress};

/// What a backup of the account on this phone is made of. The keys in it are
/// those that there were when it was asked for.
pub struct ForBackup {
    pub(super) front: Front,
    /// `None` when nobody is logged in: they went with the login.
    room_keys: Option<BoxStream<'static, Result<Json>>>,
    archive: Arc<SqlArchive>,
    /// Whether the files of the messages go along.
    with_files: bool,
    account: watch::Receiver<State>,
}

impl Online {
    /// What a backup of the account on this phone is made of, whether it is
    /// logged in or can only be read. Asks no server.
    ///
    /// Fails with `USIR_CLIENT_NO_SESSION` when there is nothing to read, with
    /// `USIR_CLIENT_CLOSED` while everything rests, and as
    /// [`DeviceIdentity::backup_front`] does.
    ///
    /// [`DeviceIdentity::backup_front`]: usir_security::provider::DeviceIdentity::backup_front
    pub async fn for_backup(&self) -> Result<ForBackup> {
        let account = self.account.states();
        match self.present().await? {
            Present::Nothing => Err(UsirError::no_session()),
            Present::Kept(Kept { user_id, archive }) if account.borrow().login.is_none() => {
                let secrets = self.account.secrets();
                Ok(ForBackup {
                    front: kept_front(&user_id, &*secrets, &*archive, self.clock.now()).await?,
                    room_keys: None,
                    archive,
                    with_files: true,
                    account,
                })
            }
            Present::Kept(_) | Present::AtWork(_) => {
                self.with(|modules| async move {
                    let Modules {
                        user_id,
                        login,
                        archive,
                        identity,
                        ..
                    } = modules;
                    Ok(ForBackup {
                        front: identity.backup_front(&user_id).await?,
                        room_keys: Some(login.device.crypto.export_room_keys().await?),
                        archive,
                        with_files: true,
                        account,
                    })
                })
                .await
            }
        }
    }

    /// Whether a backup of the account on this phone holds the keys that make
    /// it more than something to read ([`has_keys`]), as things are now. Asks
    /// no server. Fails as [`Self::for_backup`].
    pub async fn backup_has_keys(&self) -> Result<bool> {
        let front = match self.present().await? {
            Present::Nothing => return Err(UsirError::no_session()),
            Present::Kept(Kept { user_id, archive }) if self.account.state().login.is_none() => {
                let secrets = self.account.secrets();
                kept_front(&user_id, &*secrets, &*archive, self.clock.now()).await?
            }
            Present::Kept(_) | Present::AtWork(_) => {
                self.with(|modules| async move { modules.identity.backup_front(&modules.user_id).await })
                    .await?
            }
        };
        Ok(has_keys(&front))
    }

    /// Who wrote the backup that begins with `front`, as this phone can tell
    /// with the login that it has right now, and which login that is. Asks
    /// the server when this phone never held an encryption identity of the
    /// account. Fails as [`Self::with`].
    pub async fn backup_origin(&self, front: &Front) -> Result<(DeviceId, Origin)> {
        self.with(|modules| async move {
            let origin = modules.identity.backup_origin(front).await?;
            Ok((modules.login.device_id, origin))
        })
        .await
    }
}

impl ForBackup {
    /// Leaves out the pictures, voice messages and files, for a phone that has
    /// no space for them all once more.
    #[must_use]
    pub fn without_files(self) -> Self {
        Self {
            with_files: false,
            ..self
        }
    }

    /// Writes it to a file, as [`backup_files::write`] does. Ends with
    /// `USIR_CLIENT_CLOSED` when the user removes the account from this phone,
    /// or the app closes.
    pub async fn write(
        self,
        path: PathBuf,
        password: Password,
        rng: Arc<dyn Rng>,
        step: impl Fn(Progress) -> Result<()>,
    ) -> Result<Exported> {
        let Self {
            front,
            room_keys,
            archive,
            with_files,
            account,
        } = self;
        let ours = Arc::clone(&archive);
        let is_here = || {
            let now = account.borrow().archive.clone();
            account.has_changed().is_ok() && now.is_some_and(|now| Arc::ptr_eq(&now, &ours))
        };
        let step = |progress| match is_here() {
            true => step(progress),
            false => Err(UsirError::closed("the account is not here any more")),
        };
        let rest = |writer| match Export::new(writer, room_keys, archive) {
            export if with_files => export,
            export => export.without_files(),
        };
        backup_files::write(path, front, password, rng, rest, step).await
    }
}
