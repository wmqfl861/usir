// SPDX-License-Identifier: AGPL-3.0-only

//! What a backup file holds, for the user to read: whosever it is, and with or
//! without an account on this phone (contracts/formats/backup.md, "只读存档").
//!
//! The messages go into an archive like the account's, in a directory of its
//! own in the app's cache directory. The one with the data will not do: on an
//! iPhone the app shares it with its extensions, and the system ends an app
//! that has a file locked in there when it puts it to sleep. The account's
//! archive stops writing before that, and this one does not. Nor is the cache
//! part of the phone's own backups.
//!
//! The pictures, voice messages and files stay in the backup file, which is
//! open for as long as somebody reads it ([`super::attached`]).
//!
//! The key of the archive is nowhere but in the memory of the app, so nobody
//! else can open it, and it goes with the page that shows it. What is left of
//! one when the app is stopped in between goes when the app starts the next
//! time ([`clear`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io, mem};

use async_trait::async_trait;
use tokio::runtime::Handle;
use usir_security::backup::body::{BackupSecrets, BackupWriter, Front};
use usir_security::backup::export::Export;
use usir_security::backup::import::{Import, Imported};
use usir_store::{ArchiveConfig, SqlArchive};
use usir_types::{Archive, Result, Rng, SecretAccess, SecretBytes, SecretStore, Timestamp, UserId};

use super::attached::WithFiles;
use super::{BackupFile, Progress, Stage};
use crate::disk;

/// Where these archives are in the app's cache directory.
const DIRECTORY: &str = "reading";

/// An archive with what a backup file holds. It is gone when nobody has this
/// any more.
pub struct FileArchive {
    archive: Arc<SqlArchive>,
    with_files: Arc<dyn Archive>,
    user_id: UserId,
    created: Timestamp,
    imported: Imported,
    /// Goes last, with the archive.
    _passing: Passing,
}

impl BackupFile {
    /// Reads the file into an archive of its own. `cache_dir` is the app's
    /// cache directory. Of a file that is not whole it takes what comes before
    /// the damage ([`Imported::damaged`]). `step` hears how far it is, each
    /// time a megabyte has been read, and stops it with an error.
    pub async fn read(
        &self,
        cache_dir: &Path,
        rng: Arc<dyn Rng>,
        step: impl Fn(Progress) -> Result<()>,
    ) -> Result<FileArchive> {
        let mut passing = Passing {
            archive: None,
            directory: cache_dir.join(DIRECTORY).join(format!("{:016x}", rng.next_u64())),
            runtime: Handle::current(),
        };
        let config = ArchiveConfig {
            dir: passing.directory.clone(),
            key_name: "archive".to_owned(),
        };
        let archive = Arc::new(SqlArchive::open(&config, &KeepsNothing, rng).await?);
        passing.archive = Some(archive.clone());
        let mut import = Import::to_read(self.reader(), archive.clone(), true);
        let mut pieces = self.pieces().await?;
        step(pieces.progress(Stage::Messages))?;
        while let Some(piece) = pieces.next().await? {
            if !import.push(&piece).await? {
                break;
            }
            step(pieces.progress(Stage::Messages))?;
        }
        let mut imported = import.end().await?;
        let messages = pieces.progress(Stage::Messages);
        let found = self.find_files(|done| {
            // The way there goes past the messages once more.
            if done > messages.done {
                step(Progress {
                    stage: Stage::Files,
                    done,
                    ..messages
                })
            } else {
                step(messages)
            }
        });
        let found = found.await?;
        imported.files = found.files;
        imported.left_out += found.left_out;
        imported.needs_update |= found.needs_update;
        imported.damaged |= found.damaged;
        Ok(FileArchive {
            with_files: Arc::new(WithFiles::new(Arc::clone(&archive), found.index)),
            archive,
            user_id: self.front.user_id.clone(),
            created: self.front.created,
            imported,
            _passing: passing,
        })
    }
}

impl FileArchive {
    /// The archive, without the files of the messages. Whoever keeps it keeps
    /// this as well.
    pub fn archive(&self) -> &Arc<SqlArchive> {
        &self.archive
    }

    /// The same with the files of the messages, which are read from the backup
    /// file. That stays open meanwhile, whatever becomes of its name.
    pub fn with_files(&self) -> &Arc<dyn Archive> {
        &self.with_files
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
        Export::again(writer, Arc::clone(&self.with_files))
    }
}

/// Removes what is left of the archives of files that were open when the app
/// was stopped. For when it starts, before it opens one.
pub async fn clear(cache_dir: &Path) -> Result<()> {
    let directory = cache_dir.join(DIRECTORY);
    let clear = move || match fs::remove_dir_all(directory) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    disk::blocking("remove the archives of files", clear).await
}

/// An archive that goes with this, once it is there, and the directory that it
/// is in.
struct Passing {
    archive: Option<Arc<SqlArchive>>,
    directory: PathBuf,
    runtime: Handle,
}

impl Drop for Passing {
    fn drop(&mut self) {
        let (archive, directory) = (self.archive.take(), mem::take(&mut self.directory));
        // Closing it and removing it can take a moment each, and whoever drops
        // this may be drawing the app. The runtime ends after that: a program
        // that ends while SQLCipher closes a database crashes. What stays goes
        // with the next start.
        self.runtime.spawn_blocking(move || {
            drop(archive);
            fs::remove_dir_all(directory)
        });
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
