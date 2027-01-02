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
//! The data directory itself is never deleted: what reads messages while the
//! app is not open may look into it at any time (docs/adr/0018).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use usir_store::{ArchiveConfig, SqlArchive};
use usir_types::{Result, Rng, SecretStore};

use super::Reason;
use super::file::AccountFile;
use crate::disk::{blocking, bytes_in, replace};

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

    /// The archive in `place`.
    pub(super) fn archive(&self, place: &Place) -> ArchiveConfig {
        ArchiveConfig {
            dir: self.dir(place),
            key_name: place.secret(),
        }
    }

    /// Opens the archive in `place`, or makes one there.
    pub(super) async fn open_archive(&self, place: &Place) -> Result<Arc<SqlArchive>> {
        let archive = SqlArchive::open(&self.archive(place), &*self.secrets, Arc::clone(&self.rng)).await?;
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

    /// Replaces `account.json`, in one step.
    pub(super) async fn write(&self, file: &AccountFile) -> Result<()> {
        let (path, bytes) = (self.data_dir.join(FILE), file.to_json());
        blocking("write the account down", move || replace(&path, &bytes)).await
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
            let is_named = file.account.as_ref().is_some_and(|entry| match place.kind {
                Kind::Archive => entry.archive == place.slot,
                Kind::Device => {
                    let mut devices = entry.device.iter().chain(&entry.before);
                    devices.any(|device| device.stores == place.slot)
                }
            });
            if !is_named {
                result = result.and(self.remove(&place).await);
            }
        }
        result
    }

    /// How many bytes all places of this kind take.
    pub(super) async fn bytes(&self, kind: Kind) -> Result<u64> {
        let dir = self.data_dir.join(kind.name());
        blocking("count the bytes", move || bytes_in(&dir)).await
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
