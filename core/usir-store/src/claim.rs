// SPDX-License-Identifier: AGPL-3.0-only

//! Who has an archive open in this process: one at a time to write, and any
//! number beside it to look something up.
//!
//! The locks by which SQLite tells processes apart belong to the process.
//! Whoever closes the file anywhere in it takes them from everybody there,
//! except SQLite, which waits with that until nobody in the process needs the
//! file any more. Opening an archive looks at the file, and closes it again,
//! before SQLite does. So only the first one in a process does that.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use usir_types::archive::codes;
use usir_types::{ErrorKind, Result, UsirError};

use crate::connection::Access;

/// The archives that are open in this process, by their directories.
static OPEN: Mutex<BTreeMap<PathBuf, Holders>> = Mutex::new(BTreeMap::new());

/// Those who have an archive open.
#[derive(Default)]
struct Holders {
    all: usize,
    /// One of them writes.
    writes: bool,
}

/// The right to have the archive in a directory open, until this is dropped.
#[derive(Debug)]
pub(crate) struct Claim {
    dir: PathBuf,
    access: Access,
}

impl Claim {
    /// Has `look` look at the file first, unless somebody has it open and did
    /// that already, and fails if `look` does. Fails with [`codes::BUSY`] when
    /// the archive is to be written and somebody does that already.
    ///
    /// `dir` is the canonical path, so that the archive has no other: whoever
    /// calls this has it from [`std::fs::canonicalize`].
    pub(crate) fn take(dir: PathBuf, access: Access, look: impl FnOnce() -> Result<()>) -> Result<Self> {
        // Nobody else opens it before `look` is done.
        let mut open = open();
        if !open.contains_key(&dir) {
            look()?;
        }
        let holders = open.entry(dir.clone()).or_default();
        let writes = access == Access::Write;
        if writes && holders.writes {
            return Err(UsirError::new(
                ErrorKind::Unavailable,
                codes::BUSY,
                "archive: it is open in this process already",
            ));
        }
        holders.all += 1;
        holders.writes |= writes;
        Ok(Self { dir, access })
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut open = open();
        let Some(holders) = open.get_mut(&self.dir) else {
            return;
        };
        holders.all -= 1;
        if self.access == Access::Write {
            holders.writes = false;
        }
        if holders.all == 0 {
            open.remove(&self.dir);
        }
    }
}

fn open() -> MutexGuard<'static, BTreeMap<PathBuf, Holders>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}
