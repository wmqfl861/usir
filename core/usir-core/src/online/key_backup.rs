// SPDX-License-Identifier: AGPL-3.0-only

//! The backup of the key identity that is logged in (C1 `SecurityApi`): the
//! user looks whether what they have of it is right, and saves it once more.
//! That of a new key, before there is an account or before it takes the place
//! of the present one, is [`KeyBackup`](crate::KeyBackup).

use std::path::PathBuf;
use std::sync::Arc;

use usir_security::provider::KeyInBackup;
use usir_types::Result;

use super::Online;
use crate::backup_files::{self, BackupFile};

impl Online {
    /// Whose key `mnemonic` is, as the user typed it
    /// ([`DeviceIdentity::whose_mnemonic`](usir_security::provider::DeviceIdentity::whose_mnemonic)).
    /// Fails as that does, and as [`Self::with`].
    pub async fn check_mnemonic(&self, mnemonic: &str) -> Result<KeyInBackup> {
        self.with(|modules| async move { modules.identity.whose_mnemonic(mnemonic).await })
            .await
    }

    /// Whose key the key file or backup file at `path` holds
    /// ([`DeviceIdentity::whose_backup`](usir_security::provider::DeviceIdentity::whose_backup)).
    /// One with the present key, or the next one, is read to its end, as it is
    /// good only when it is whole. Fails as [`BackupFile::open`], [`BackupFile::check`] and
    /// [`Self::check_mnemonic`].
    pub async fn check_key_file(&self, path: PathBuf, password: &str) -> Result<KeyInBackup> {
        let file = BackupFile::open(path, password).await?;
        let found = self
            .with(async |modules| modules.identity.whose_backup(file.front()).await)
            .await?;
        if matches!(found, KeyInBackup::Current | KeyInBackup::Next) {
            file.check(|_| Ok(())).await?;
        }
        Ok(found)
    }

    /// Writes a key file to `path`, where no file is yet. Fails as
    /// [`backup_files::write_front`], with `USIR_SECURITY_NO_KEY_IDENTITY` for
    /// a regular account, when nobody can read the key right now or any more,
    /// and as [`Self::with`].
    pub async fn save_key_file(&self, path: PathBuf, password: &str) -> Result<()> {
        let front = self
            .with(|modules| async move { modules.identity.key_file_front().await })
            .await?;
        backup_files::write_front(path, front, password, Arc::clone(&self.rng)).await
    }
}
