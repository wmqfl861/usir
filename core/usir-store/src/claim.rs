// SPDX-License-Identifier: AGPL-3.0-only

//! A process opens an archive once at a time.
//!
//! The locks by which SQLite tells processes apart belong to the process.
//! Whoever closes the file anywhere in it takes them from everybody there,
//! and opening an archive looks at the file, and closes it again, before
//! SQLite does. So a second opening would leave the first one without locks.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use usir_types::archive::codes;
use usir_types::{ErrorKind, Result, UsirError};

/// The directories of the archives that are open in this process.
static OPEN: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// The right to have the archive in a directory open, until this is dropped.
#[derive(Debug)]
pub(crate) struct Claim(PathBuf);

impl Claim {
    /// Fails with [`codes::BUSY`] while the archive in `dir` is open. `dir` is
    /// the canonical path, so that the archive has no other: whoever calls
    /// this has it from [`std::fs::canonicalize`], as
    /// [`SqlArchive::open`](crate::SqlArchive::open) does, the only one.
    pub(crate) fn take(dir: PathBuf) -> Result<Self> {
        if open().insert(dir.clone()) {
            Ok(Self(dir))
        } else {
            Err(UsirError::new(
                ErrorKind::Unavailable,
                codes::BUSY,
                "archive: it is open in this process already",
            ))
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        open().remove(&self.0);
    }
}

fn open() -> MutexGuard<'static, BTreeSet<PathBuf>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}
