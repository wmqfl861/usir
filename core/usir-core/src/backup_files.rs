// SPDX-License-Identifier: AGPL-3.0-only

//! Backup files and key files on the disk (WP4). What is in them is up to
//! [`usir_security::backup`], which does not touch the disk itself.
//!
//! A file is opened with its password once ([`BackupFile`]), and then read as
//! often as it takes. To be read by the user, it goes into an archive of its
//! own ([`FileArchive`]).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::PathBuf;
use std::sync::Arc;

use usir_security::backup::BackupError;
use usir_security::backup::body::{BackupReader, BackupSecrets, BackupWriter, Entry, Front};
use usir_security::backup::export::{Export, Exported};
use usir_security::backup::file::{FileReader, HEADER_BYTES, Header, sealed_len};
use usir_security::backup::import::Check;
use usir_security::password::{KdfParams, Password};
use usir_types::{Rng, UsirError};

use crate::disk;

mod pieces;
#[cfg(test)]
pub(crate) mod tests;
mod to_read;

pub use self::to_read::{FileArchive, clear};

/// How much of a file is read at once for its beginning.
const PIECE_BYTES: usize = 1 << 16;

/// How much space a file with pictures leaves on the disk while it is there:
/// the app goes on meanwhile.
const SPARE_BYTES: u64 = 64 * 1024 * 1024;

/// How far the writing or the reading of a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// What it is at.
    pub stage: Stage,
    /// The bytes of the file that are done.
    pub done: u64,
    /// All bytes of the file, of one that is being written only about how
    /// many. `None` as long as nobody knows how many there will be: before the
    /// files of the messages, and when there are none.
    pub total: Option<u64>,
}

/// What the writing or the reading of a file is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Whether the file is whole.
    Check,
    /// The encryption identity and the keys of the messages.
    Keys,
    /// The messages and everything else but their files.
    Messages,
    /// The pictures, voice messages and files of the messages, which come
    /// last.
    Files,
}

/// A backup file or a key file that its password has opened. It has the keys
/// that are in the file, and wipes them when it is dropped.
pub struct BackupFile {
    path: PathBuf,
    /// Reads the file, however often, without the password.
    unlocked: Arc<FileReader>,
    front: Front,
    is_key_file: bool,
}

impl BackupFile {
    /// Opens the file at `path`. Takes about a second.
    ///
    /// Fails with `NotFound` when there is no such file, and with the errors
    /// of a backup ([`BackupError`]) when its beginning cannot be read.
    /// Whether the rest can, [`Self::check`] says.
    pub async fn open(path: PathBuf, password: &str) -> Result<Self, UsirError> {
        let password = Password::new(password);
        on_disk("open a backup file", move || Self::open_now(path, &password)).await
    }

    fn open_now(path: PathBuf, password: &Password) -> Result<Self, Failure> {
        let mut file = File::open(&path)?;
        let mut header = Vec::with_capacity(HEADER_BYTES);
        (&mut file).take(HEADER_BYTES as u64).read_to_end(&mut header)?;
        let unlocked = Header::parse(&header)?.unlock(password)?;
        let mut entries = Entries {
            file,
            reader: BackupReader::from_file(unlocked.again()),
        };
        let Some(Entry::Front(front)) = entries.next()? else {
            return Err(BackupError::Damaged.into());
        };
        let has_only_the_key = front.identity.is_some() && front.secrets == BackupSecrets::default();
        let is_key_file = has_only_the_key
            && match entries.next() {
                Ok(next) => next == Some(Entry::End),
                Err(Failure::Disk(e)) => return Err(e.into()),
                Err(Failure::File(_)) => false,
            };
        Ok(Self {
            path,
            unlocked: Arc::new(unlocked),
            front: *front,
            is_key_file,
        })
    }

    /// Whose backup it is, as it says, and the keys in it.
    pub fn front(&self) -> &Front {
        &self.front
    }

    /// Whether the key of a key identity is all that is in it.
    pub fn is_key_file(&self) -> bool {
        self.is_key_file
    }

    /// Reads the file to its end. Fails with
    /// [`DAMAGED`](usir_security::backup::codes::DAMAGED) when it is not whole.
    /// `step` hears how far it is, each time a megabyte has been read, and
    /// stops it with an error.
    pub async fn check(&self, step: impl Fn(Progress) -> Result<(), UsirError>) -> Result<(), UsirError> {
        let mut check = Check::new(self.reader());
        let mut pieces = self.pieces().await?;
        step(pieces.progress(Stage::Check))?;
        while let Some(piece) = pieces.next().await? {
            let checked = on_disk("check a backup file", move || {
                check.push(&piece)?;
                Ok(check)
            });
            check = checked.await?;
            step(pieces.progress(Stage::Check))?;
        }
        check.end()
    }
}

/// Writes a file with `front` and nothing else to `path`, where no file is
/// yet: with the key of a key identity it is a key file. Takes about a second.
///
/// Fails with [`PASSWORD_WEAK`](usir_security::backup::codes::PASSWORD_WEAK).
/// After an error there is no file.
pub async fn write_front(path: PathBuf, front: Front, password: &str, rng: Arc<dyn Rng>) -> Result<(), UsirError> {
    let password = Password::new(password);
    on_disk("write a key file", move || {
        let written = BackupWriter::to_file(&front, &password, KdfParams::EXPORT, &*rng).map_err(UsirError::from)?;
        let mut file = NewFile::create(path)?;
        file.write(&written.finish())?;
        Ok(file.keep()?)
    })
    .await
}

/// Writes a backup that begins with `front` to a file at `path`, where none is
/// yet; `rest` has what comes after that. `step` hears how far it is, each
/// time some megabytes at most have been written, and stops it with an error.
///
/// Fails with [`PASSWORD_WEAK`](usir_security::backup::codes::PASSWORD_WEAK).
/// After an error, or when this is dropped, there is no file.
pub async fn write(
    path: PathBuf,
    front: Front,
    password: Password,
    rng: Arc<dyn Rng>,
    rest: impl FnOnce(BackupWriter) -> Export,
    step: impl Fn(Progress) -> Result<(), UsirError>,
) -> Result<Exported, UsirError> {
    let mut progress = Progress {
        stage: Stage::Keys,
        done: 0,
        total: None,
    };
    step(progress)?;
    let begun = on_disk("begin a backup file", move || {
        let file = NewFile::create(path)?;
        let writer = BackupWriter::to_file(&front, &password, KdfParams::EXPORT, &*rng).map_err(UsirError::from)?;
        Ok((file, writer))
    });
    let (mut file, writer) = begun.await?;
    let mut export = rest(writer);
    while let Some(bytes) = export.next().await? {
        progress.done += bytes.len() as u64;
        let written = on_disk("write a backup file", move || {
            file.write(&bytes)?;
            Ok(file)
        });
        file = written.await?;
        if export.has_keys() && progress.stage == Stage::Keys {
            progress.stage = Stage::Messages;
        }
        if export.has_messages() && progress.stage == Stage::Messages {
            let bytes = sealed_len(export.bytes_of_files().await?);
            if bytes > 0 {
                let has_space = on_disk("look for space", move || {
                    file.has_space(bytes)?;
                    Ok(file)
                });
                file = has_space.await?;
                progress.stage = Stage::Files;
                progress.total = Some(progress.done.saturating_add(bytes));
            }
        }
        progress.total = progress.total.map(|total| total.max(progress.done));
        step(progress)?;
    }
    on_disk("end a backup file", move || Ok(file.keep()?)).await?;
    Ok(export.exported())
}

/// Writes `text` to a file at `path`, where none is yet, for everybody to
/// read. After an error there is no file.
pub(crate) async fn write_text(path: PathBuf, text: String) -> Result<(), UsirError> {
    on_disk("write a text", move || {
        let mut file = NewFile::create(path)?;
        file.write(text.as_bytes())?;
        Ok(file.keep()?)
    })
    .await
}

/// The entries of a file, whose next byte is the first one after the header.
struct Entries {
    file: File,
    reader: BackupReader,
}

impl Entries {
    /// `None` after the last one.
    fn next(&mut self) -> Result<Option<Entry>, Failure> {
        let mut piece = vec![0; PIECE_BYTES];
        loop {
            if let Some(entry) = self.reader.next_entry()? {
                return Ok(Some(entry));
            }
            match self.file.read(&mut piece)? {
                0 => {
                    self.reader.end();
                    return Ok(self.reader.next_entry()?);
                }
                n => self.reader.push(&piece[..n]),
            }
        }
    }
}

/// A file that is being written, and goes with this unless it is to be kept.
struct NewFile {
    path: PathBuf,
    file: File,
    is_kept: bool,
}

impl NewFile {
    /// At `path`, where no file is yet.
    fn create(path: PathBuf) -> io::Result<Self> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        // Others use a computer too.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(&path)?;
        Ok(Self {
            path,
            file,
            is_kept: false,
        })
    }

    /// Fails when the disk has no space for so many more bytes, and
    /// [`SPARE_BYTES`] besides. The user hears it now, and not after minutes
    /// that filled the disk to the last byte.
    fn has_space(&self, bytes: u64) -> io::Result<()> {
        match rustix::fs::fstatvfs(&self.file) {
            Ok(disk) if disk.f_bavail.saturating_mul(disk.f_frsize) < bytes.saturating_add(SPARE_BYTES) => {
                Err(io::ErrorKind::StorageFull.into())
            }
            // Whoever cannot tell hears it from the disk.
            _ => Ok(()),
        }
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)
    }

    /// All of it is written.
    fn keep(mut self) -> io::Result<()> {
        // Some systems say only here that the disk is full.
        self.file.sync_all()?;
        self.is_kept = true;
        Ok(())
    }
}

impl Drop for NewFile {
    fn drop(&mut self) {
        if !self.is_kept {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// What can go wrong with a file.
enum Failure {
    Disk(io::Error),
    File(UsirError),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::File(UsirError::not_found("there is no such file")),
            _ => Self::Disk(error),
        }
    }
}

impl From<BackupError> for Failure {
    fn from(error: BackupError) -> Self {
        Self::File(error.into())
    }
}

impl From<UsirError> for Failure {
    fn from(error: UsirError) -> Self {
        Self::File(error)
    }
}

/// [`disk::blocking`] for what can also fail because of what is in a file.
async fn on_disk<T: Send + 'static>(
    step: &'static str,
    work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, UsirError> {
    disk::blocking(step, move || match work() {
        Ok(done) => Ok(Ok(done)),
        Err(Failure::File(e)) => Ok(Err(e)),
        Err(Failure::Disk(e)) => Err(e),
    })
    .await?
}
