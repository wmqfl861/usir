// SPDX-License-Identifier: AGPL-3.0-only

//! The apps that somebody else updates.

use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::watch;
use usir_types::{Clock, Result, UsirError};

use crate::{Installed, Update};

/// Updates that the app brings itself. Here there are none.
pub struct Updates(Infallible);

impl Updates {
    /// Fails with `USIR_CLIENT_UNSUPPORTED`.
    pub fn open(_data_dir: &Path, _cache_dir: &Path, _installed: Installed, _clock: Arc<dyn Clock>) -> Result<Self> {
        Err(UsirError::unsupported("updates: not in this app"))
    }

    /// See the feature `website`, like all that follows.
    pub fn newer(&self) -> watch::Receiver<Option<Update>> {
        match self.0 {}
    }

    /// See there.
    pub async fn look(&self) -> Result<()> {
        match self.0 {}
    }

    /// See there.
    pub async fn look_if_due(&self) -> Result<()> {
        match self.0 {}
    }

    /// See there.
    pub async fn download(&self, _progress: impl Fn(u64)) -> Result<()> {
        match self.0 {}
    }

    /// See there.
    pub async fn package(&self) -> Result<PathBuf> {
        match self.0 {}
    }
}
