// SPDX-License-Identifier: AGPL-3.0-only

//! Where the data of an account lies.
//!
//! In the app's data directory `account.json` says which account is here
//! (`file`), and beside it every archive and every device has a directory of
//! its own, with a secret of its own in the phone's secure storage:
//!
//! | Directory | Secret | What |
//! | --- | --- | --- |
//! | `archive/<slot>/` | `archive.<slot>` | the archive, and its key |
//! | `matrix/<slot>/` | `matrix.<slot>` | the stores of a device, their key and its tokens |
//!
//! A new login gets new places, and only when all is in them `account.json`
//! names them, in one step. So the app can be stopped at any moment: what the
//! file names is complete, and what it does not name is left over and goes
//! with the next [`Places::sweep`]. A secret is made after its directory and
//! goes before it, so that none is left that nothing leads to.
//!
//! The data directory itself is never deleted: on an iPhone that would count
//! as a new installation, which starts by deleting every secret
//! (docs/adr/0018).

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use usir_store::{ArchiveConfig, SqlArchive};
use usir_types::archive::codes;
use usir_types::{ErrorKind, Result, Rng, SecretStore, UsirError};

use super::Reason;
use super::file::AccountFile;

/// The file that says which account is here.
const FILE: &str = "account.json";

/// The name of a place: made up on this phone. Nothing that a server says ever
/// becomes the name of a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(super) struct Slot(String);

impl Slot {
    /// How many letters it has.
    const LEN: usize = 16;

    fn new(rng: &dyn Rng) -> Self {
        Self(format!("{:016x}", rng.next_u64()))
    }

    /// `None` when `name` is not one of ours.
    pub(super) fn parse(name: &str) -> Option<Self> {
        let ours = name.len() == Self::LEN && name.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        ours.then(|| Self(name.to_owned()))
    }
}

impl TryFrom<String> for Slot {
    type Error = &'static str;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::parse(&name).ok_or("not the name of a place")
    }
}

impl From<Slot> for String {
    fn from(slot: Slot) -> Self {
        slot.0
    }
}

/// What is in a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// An archive.
    Archive,
    /// A device.
    Device,
}

impl Kind {
    const ALL: [Self; 2] = [Self::Archive, Self::Device];

    /// The directory of all places of this kind, and the beginning of the
    /// names of their secrets.
    fn name(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Device => "matrix",
        }
    }
}

/// A place: a directory and a secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    kind: Kind,
    slot: Slot,
}

impl Place {
    pub(super) fn new(kind: Kind, slot: &Slot) -> Self {
        Self {
            kind,
            slot: slot.clone(),
        }
    }

    pub(super) fn slot(&self) -> &Slot {
        &self.slot
    }

    /// The name of its secret.
    pub(super) fn secret(&self) -> String {
        format!("{}.{}", self.kind.name(), self.slot.0)
    }
}

/// The data directory and the secure storage.
pub(super) struct Places {
    data_dir: PathBuf,
    secrets: Arc<dyn SecretStore>,
    rng: Arc<dyn Rng>,
}

impl Places {
    pub(super) fn new(data_dir: &Path, secrets: &Arc<dyn SecretStore>, rng: &Arc<dyn Rng>) -> Self {
        Self {
            data_dir: data_dir.to_owned(),
            secrets: Arc::clone(secrets),
            rng: Arc::clone(rng),
        }
    }

    /// The directory of `place`.
    pub(super) fn dir(&self, place: &Place) -> PathBuf {
        self.data_dir.join(place.kind.name()).join(&place.slot.0)
    }

    /// A new place, whose directory is empty.
    pub(super) async fn create(&self, kind: Kind) -> Result<Place> {
        let place = Place {
            kind,
            slot: Slot::new(&*self.rng),
        };
        let dir = self.dir(&place);
        blocking("make a directory", move || fs::create_dir_all(dir)).await?;
        Ok(place)
    }

    /// Whether anything is in the directory of `place`, which the file names:
    /// opening an empty one would make something new there. A directory that
    /// is missing is put back, or nothing would lead to its secret any more.
    pub(super) async fn is_filled(&self, place: &Place) -> Result<bool> {
        let dir = self.dir(place);
        blocking("look into a directory", move || {
            fs::create_dir_all(&dir)?;
            Ok(fs::read_dir(dir)?.next().is_some())
        })
        .await
    }

    /// Opens the archive in `place`, or makes one there.
    pub(super) async fn open_archive(&self, place: &Place) -> Result<Arc<SqlArchive>> {
        let config = ArchiveConfig {
            dir: self.dir(place),
            key_name: place.secret(),
        };
        let archive = SqlArchive::open(&config, &*self.secrets, &*self.rng).await?;
        Ok(Arc::new(archive))
    }

    /// Reads `account.json`; an empty one where nobody has logged in yet.
    /// The inner result says why it cannot be used.
    ///
    /// It is written before the first archive is made. So where an archive is
    /// and it is not, it was lost, and that archive may be all that somebody
    /// has of their messages.
    pub(super) async fn read(&self) -> Result<Result<AccountFile, Reason>> {
        let path = self.data_dir.join(FILE);
        let read = blocking("read the account", move || match fs::read(path) {
            Ok(bytes) => Ok(Some(AccountFile::from_json(&bytes))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        });
        match read.await? {
            Some(read) => Ok(read),
            None if self.all().await?.iter().any(|place| place.kind == Kind::Archive) => {
                Ok(Err(Reason::ArchiveDamaged))
            }
            None => Ok(Ok(AccountFile::default())),
        }
    }

    /// Replaces `account.json`. After a power cut there is the old one or the
    /// new one, and after this has succeeded always the new one.
    pub(super) async fn write(&self, file: &AccountFile) -> Result<()> {
        let (path, bytes) = (self.data_dir.join(FILE), file.to_json());
        blocking("write the account down", move || replace(&path, &bytes, File::create)).await
    }

    /// Removes `place` and all that is in it.
    pub(super) async fn remove(&self, place: &Place) -> Result<()> {
        self.secrets.delete(&place.secret()).await?;
        let dir = self.dir(place);
        blocking("delete a directory", move || match fs::remove_dir_all(dir) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        })
        .await
    }

    /// Removes every place that `file`, which is in effect, does not name.
    /// What cannot be removed stays for the next time; fails with the first
    /// of those errors.
    pub(super) async fn sweep(&self, file: &AccountFile) -> Result<()> {
        let mut result = Ok(());
        for place in self.all().await? {
            let named = file.account.as_ref().and_then(|entry| match place.kind {
                Kind::Archive => Some(&entry.archive),
                Kind::Device => entry.device.as_ref().map(|device| &device.stores),
            });
            if named != Some(&place.slot) {
                result = result.and(self.remove(&place).await);
            }
        }
        result
    }

    /// Every place there is.
    async fn all(&self) -> Result<Vec<Place>> {
        let data_dir = self.data_dir.clone();
        blocking("list the directories", move || {
            let mut places = Vec::new();
            for kind in Kind::ALL {
                let entries = match fs::read_dir(data_dir.join(kind.name())) {
                    Ok(entries) => entries,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e),
                };
                for entry in entries {
                    // What has another name is none of ours.
                    if let Some(slot) = entry?.file_name().to_str().and_then(Slot::parse) {
                        places.push(Place { kind, slot });
                    }
                }
            }
            Ok(places)
        })
        .await
    }
}

/// Runs what waits for the disk where that holds nothing up.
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

/// Puts `bytes` in the place of the file at `path`, in one step: first a new
/// file beside it, which `create` makes, and once that is on the disk it gets
/// the name.
pub(crate) fn replace(path: &Path, bytes: &[u8], create: fn(PathBuf) -> io::Result<File>) -> io::Result<()> {
    let new = path.with_extension("new");
    let mut file = create(new.clone())?;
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
