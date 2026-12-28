// SPDX-License-Identifier: AGPL-3.0-only

//! Files on the disk: small ones that have to survive a power cut, and what
//! the user gets.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use usir_types::archive::codes;
use usir_types::{ErrorKind, Result, UsirError};

/// How much space a big new file leaves on the disk: the app goes on meanwhile.
const SPARE_BYTES: u64 = 64 * 1024 * 1024;

/// Runs `work`, which waits for the disk, where that holds nothing up.
/// `step` is for the message of an error.
pub(crate) async fn blocking<T: Send + 'static>(
    step: &'static str,
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T> {
    let done = tokio::task::spawn_blocking(work).await;
    match done.map_err(|_| UsirError::internal(format!("{step}: stopped")))? {
        Ok(done) => Ok(done),
        // As the archive says it, which the app has a text for.
        Err(e) if e.kind() == io::ErrorKind::StorageFull => Err(UsirError::new(
            ErrorKind::Conflict,
            codes::STORAGE_FULL,
            format!("{step}: no space left"),
        )),
        // The path stays out.
        Err(e) => Err(UsirError::internal(format!("{step}: {}", e.kind()))),
    }
}

/// How many bytes the files in `dir` have, with those in the directories in
/// there. What goes while this counts does not count.
pub(crate) fn bytes_in(dir: &Path) -> io::Result<u64> {
    let entries = unless_gone(fs::read_dir(dir))?.into_iter().flatten();
    let bytes = entries.map(|entry| {
        let entry = entry?;
        match unless_gone(entry.metadata())? {
            Some(found) if found.is_dir() => bytes_in(&entry.path()),
            found => Ok(found.map_or(0, |file| file.len())),
        }
    });
    bytes.sum()
}

fn unless_gone<T>(found: io::Result<T>) -> io::Result<Option<T>> {
    match found {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        found => found.map(Some),
    }
}

/// Puts `bytes` in the place of the file at `path`. After a power cut there is
/// the old file or the new one, and after this has succeeded always the new
/// one. Meanwhile a file beside it has the same name with the ending `new`.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let new = path.with_extension("new");
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    // Others use a computer too.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&new)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&new, path)?;
    // The name is in the directory.
    match path.parent() {
        Some(dir) => File::open(dir)?.sync_all(),
        None => Ok(()),
    }
}

/// A file that is being written, and goes with this unless it is to be kept.
pub(crate) struct NewFile {
    path: PathBuf,
    file: File,
    is_kept: bool,
}

impl NewFile {
    /// At `path`, where no file is yet.
    pub(crate) fn create(path: PathBuf) -> io::Result<Self> {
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
    pub(crate) fn has_space(&self, bytes: u64) -> io::Result<()> {
        match rustix::fs::fstatvfs(&self.file) {
            Ok(disk) if disk.f_bavail.saturating_mul(disk.f_frsize) < bytes.saturating_add(SPARE_BYTES) => {
                Err(io::ErrorKind::StorageFull.into())
            }
            // Whoever cannot tell hears it from the disk.
            _ => Ok(()),
        }
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)
    }

    /// All of it is written.
    pub(crate) fn keep(mut self) -> io::Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_files_in_a_directory_count() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(bytes_in(dir.path()).unwrap(), 0);
        let inside = dir.path().join("1").join("2");
        fs::create_dir_all(&inside).unwrap();
        fs::write(dir.path().join("a"), [0; 10]).unwrap();
        fs::write(inside.join("b"), [0; 5]).unwrap();
        fs::write(inside.join("c"), []).unwrap();
        assert_eq!(bytes_in(dir.path()).unwrap(), 15);
        assert_eq!(bytes_in(&dir.path().join("missing")).unwrap(), 0);
        assert!(bytes_in(&dir.path().join("a")).is_err(), "that is a file");
    }

    #[test]
    fn a_file_that_was_not_written_whole_does_not_stay() {
        let dir = tempfile::tempdir().unwrap();
        let left = || fs::read_dir(dir.path()).unwrap().count();
        // No space left, whoever asks.
        #[cfg(target_os = "linux")]
        {
            let full = dir.path().join("full");
            std::os::unix::fs::symlink("/dev/full", &full).unwrap();
            // A link counts as a file that is there.
            let refused = NewFile::create(full.clone()).err().unwrap();
            assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(left(), 1);
            let mut file = NewFile {
                path: full.clone(),
                file: OpenOptions::new().write(true).open(&full).unwrap(),
                is_kept: false,
            };
            assert_eq!(file.write(b"x").unwrap_err().kind(), io::ErrorKind::StorageFull);
            drop(file);
        }
        drop(NewFile::create(dir.path().join("a.usir")).unwrap());
        assert_eq!(left(), 0);
        let missing = dir.path().join("missing").join("a.usir");
        let refused = NewFile::create(missing).err().unwrap();
        assert_eq!(refused.kind(), io::ErrorKind::NotFound);
    }
}
