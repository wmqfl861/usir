// SPDX-License-Identifier: AGPL-3.0-only

//! Small files that have to survive a power cut.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::Path;

use usir_types::archive::codes;
use usir_types::{ErrorKind, Result, UsirError};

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
