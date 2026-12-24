// SPDX-License-Identifier: AGPL-3.0-only

//! What a backup file holds, for the user to read: whosever it is, and with or
//! without an account on this phone (contracts/formats/backup.md, "只读存档").
//!
//! It goes into an archive like the account's, in a directory of its own
//! beside those of the account. Its key is nowhere but in the memory of the
//! app, so nobody else can open it, and it goes with the page that shows it.
//! What is left of one when the app is stopped in between goes when the app
//! starts the next time ([`clear`]).

use std::fs::{self, File};
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use tokio::runtime::Handle;
use usir_security::backup::body::{BackupReader, BackupSecrets, BackupWriter, Front};
use usir_security::backup::export::Export;
use usir_security::backup::file::HEADER_BYTES;
use usir_security::backup::import::{Import, Imported};
use usir_store::{ArchiveConfig, SqlArchive};
use usir_types::{Result, Rng, SecretAccess, SecretBytes, SecretStore, Timestamp, UserId};

use super::{BackupFile, Progress, Stage, on_disk};
use crate::disk;

/// Where these archives are in the app's data directory.
const DIRECTORY: &str = "reading";

/// How much of a file is read at once.
const PIECE_BYTES: u64 = 1 << 20;

/// An archive with what a backup file holds. It is gone when nobody has this
/// any more.
pub struct FileArchive {
    /// Goes before the directory that it is in.
    archive: Arc<SqlArchive>,
    user_id: UserId,
    created: Timestamp,
    imported: Imported,
    _directory: Passing,
}

impl BackupFile {
    /// Reads the file into an archive of its own. `data_dir` is the app's data
    /// directory. Of a file that is not whole it takes what comes before the
    /// damage ([`Imported::damaged`]). `step` hears how far it is, each time a
    /// megabyte has been read, and stops it with an error.
    pub async fn read(
        &self,
        data_dir: &Path,
        rng: &dyn Rng,
        step: impl Fn(Progress) -> Result<()>,
    ) -> Result<FileArchive> {
        let directory = Passing(data_dir.join(DIRECTORY).join(format!("{:016x}", rng.next_u64())));
        let config = ArchiveConfig {
            dir: directory.0.clone(),
            key_name: "archive".to_owned(),
        };
        let archive = Arc::new(SqlArchive::open(&config, &KeepsNothing, rng).await?);
        let mut import = Import::to_read(BackupReader::from_file(self.unlocked.again()), archive.clone(), true);
        let mut rest = Rest::of(self.path.clone()).await?;
        let mut progress = Progress {
            stage: Stage::Messages,
            done: HEADER_BYTES as u64,
            total: Some(rest.size),
        };
        loop {
            step(progress)?;
            let (now, piece) = rest.next().await?;
            rest = now;
            if piece.is_empty() || !import.push(&piece).await? {
                break;
            }
            progress.done += piece.len() as u64;
        }
        let imported = import.end().await?;
        Ok(FileArchive {
            archive,
            user_id: self.front.user_id.clone(),
            created: self.front.created,
            imported,
            _directory: directory,
        })
    }
}

impl FileArchive {
    /// The archive. Whoever keeps it keeps this as well.
    pub fn archive(&self) -> &Arc<SqlArchive> {
        &self.archive
    }

    /// Whose messages they are, as the file says.
    pub fn user_id(&self) -> &UserId {
        &self.user_id
    }

    /// What of the file is in it, and what is not.
    pub fn imported(&self) -> Imported {
        self.imported
    }

    /// What another file with the same begins with: the account and the time
    /// of the first one, and no keys.
    pub fn front(&self) -> Front {
        Front {
            user_id: self.user_id.clone(),
            created: self.created,
            identity: None,
            secrets: BackupSecrets::default(),
        }
    }

    /// What comes after that in the other file.
    pub fn export(&self, writer: BackupWriter) -> Export {
        Export::again(writer, self.archive.clone())
    }
}

/// Removes what is left of the archives of files that were open when the app
/// was stopped. For when it starts, before it opens one.
pub async fn clear(data_dir: &Path) -> Result<()> {
    let directory = data_dir.join(DIRECTORY);
    let clear = move || match fs::remove_dir_all(directory) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    disk::blocking("remove the archives of files", clear).await
}

/// The file after its header.
struct Rest {
    file: File,
    /// Of the whole file.
    size: u64,
}

impl Rest {
    async fn of(path: PathBuf) -> Result<Self> {
        on_disk("open a backup file", move || {
            let mut file = File::open(path)?;
            let size = file.metadata()?.len();
            file.seek(SeekFrom::Start(HEADER_BYTES as u64))?;
            Ok(Self { file, size })
        })
        .await
    }

    /// The next piece of it; empty at the end.
    async fn next(mut self) -> Result<(Self, Vec<u8>)> {
        on_disk("read a backup file", move || {
            let mut piece = Vec::new();
            (&mut self.file).take(PIECE_BYTES).read_to_end(&mut piece)?;
            Ok((self, piece))
        })
        .await
    }
}

/// A directory that goes with this, and all that is in it.
struct Passing(PathBuf);

impl Drop for Passing {
    fn drop(&mut self) {
        let directory = std::mem::take(&mut self.0);
        let remove = move || drop(fs::remove_dir_all(directory));
        // It can take a moment, and nobody waits for it.
        match Handle::try_current() {
            Ok(runtime) => drop(runtime.spawn_blocking(remove)),
            Err(_) => remove(),
        }
    }
}

/// Does not keep the key of an archive: that is with whoever has the archive
/// open, and with nobody after that.
struct KeepsNothing;

#[async_trait]
impl SecretStore for KeepsNothing {
    async fn get(&self, _: &str) -> Result<Option<SecretBytes>> {
        Ok(None)
    }

    async fn put_with_access(&self, _: &str, _: SecretBytes, _: SecretAccess) -> Result<()> {
        Ok(())
    }

    async fn delete(&self, _: &str) -> Result<()> {
        Ok(())
    }
}
