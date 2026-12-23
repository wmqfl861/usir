// SPDX-License-Identifier: AGPL-3.0-only

//! Backup files and key files on the disk (WP4). What is in them is up to
//! [`usir_security::backup`], which does not touch the disk itself.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use usir_security::backup::BackupError;
use usir_security::backup::body::{BackupReader, BackupSecrets, BackupWriter, Entry, Front};
use usir_security::backup::file::{FileReader, HEADER_BYTES, Header};
use usir_security::backup::import::Check;
use usir_security::password::{KdfParams, Password};
use usir_types::{Rng, UsirError};

use crate::disk;

#[cfg(test)]
pub(crate) mod tests;

/// How much of a file is read at once.
const PIECE_BYTES: usize = 1 << 16;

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
    pub async fn check(&self) -> Result<(), UsirError> {
        let (path, unlocked) = (self.path.clone(), Arc::clone(&self.unlocked));
        on_disk("check a backup file", move || {
            let mut file = File::open(path)?;
            file.seek(SeekFrom::Start(HEADER_BYTES as u64))?;
            let mut check = Check::new(BackupReader::from_file(unlocked.again()));
            let mut piece = vec![0; PIECE_BYTES];
            loop {
                match file.read(&mut piece)? {
                    0 => return Ok(check.end()?),
                    n => check.push(&piece[..n])?,
                }
            }
        })
        .await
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
        Ok(create(&path, &written.finish())?)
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

/// Writes `bytes` to a new file at `path`, which does not stay when that
/// fails.
fn create(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    // Others use a computer too.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    // Some systems say only here that the disk is full.
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    if written.is_err() {
        let _ = fs::remove_file(path);
    }
    written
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
