// SPDX-License-Identifier: AGPL-3.0-only

//! Taking a backup file into the account that is logged in (WP4). How that is
//! read, and what of it is taken, is up to [`Import`]. Everything else rests
//! meanwhile: what comes in is what the modules go by, and some of it says
//! whom messages go to. They read it when they begin again.

use std::sync::Arc;

use usir_dm::engine::BackupImport;
use usir_security::backup::codes;
use usir_security::backup::import::{Import, Imported};
use usir_security::backup::origin::Origin;
use usir_security::provider::DeviceIdentity;
use usir_types::archive::ImportSource;
use usir_types::{Clock, DeviceId, ErrorKind, Result, Rng, SecretStore, UsirError};

use super::Online;
use super::rest::Resting;
use super::signals::{Session, Signals};
use crate::account::Login;
use crate::backup_files::{BackupFile, Progress, Stage};

/// What takes a backup file into the account ([`Online::for_import`]).
pub struct ForImport {
    file: Arc<BackupFile>,
    origin: Origin,
    accept_damaged: bool,
    session: Session,
    signals: Signals,
    resting: Arc<Resting>,
    secrets: Arc<dyn SecretStore>,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
}

impl Online {
    /// What takes `file` into the account that is logged in. `agreed` is what
    /// [`Self::backup_origin`] said when the user was asked: with another login
    /// it no longer counts. Without `accept_damaged` nothing is taken of a file
    /// that is not whole, and otherwise what comes before the damage.
    ///
    /// Fails with `Forbidden` [`NOT_OWN`](codes::NOT_OWN) when nobody has told
    /// with this login whose the file is, or it is not one to be imported.
    pub fn for_import(
        &self,
        file: Arc<BackupFile>,
        agreed: Option<(DeviceId, Origin)>,
        accept_damaged: bool,
    ) -> Result<ForImport> {
        let not_own = || {
            let why = "the file cannot be imported here";
            UsirError::new(ErrorKind::Forbidden, codes::NOT_OWN, why)
        };
        let session = Session::of(&self.account.state()).ok_or_else(not_own)?;
        let origin = match agreed {
            Some((device, origin)) if device == session.login.device_id && origin != Origin::Unknown => origin,
            _ => return Err(not_own()),
        };
        Ok(ForImport {
            file,
            origin,
            accept_damaged,
            session,
            signals: self.signals(),
            resting: self.resting.clone(),
            secrets: self.account.secrets(),
            clock: self.clock.clone(),
            rng: self.rng.clone(),
        })
    }
}

impl Session {
    /// What takes direct chats from another phone, or from a file, into the
    /// archive of this login.
    pub(super) fn direct_chats(&self, clock: Arc<dyn Clock>) -> Arc<BackupImport> {
        let archive = self.archive.clone();
        Arc::new(BackupImport::new(archive, clock, self.login.server_time()))
    }
}

impl ForImport {
    /// Does it, after any other one is done. `step` hears how far it is, each
    /// time a megabyte has been read, and stops it with an error. It can also
    /// be dropped: what it has taken in stays, and the next time takes the
    /// rest.
    ///
    /// Everything rests from when it begins to take something in until it is
    /// over. When the system suspends the app it goes on afterwards.
    ///
    /// Fails as [`BackupFile::check`] and [`Import`] do, with
    /// `USIR_CLIENT_CLOSED` when the login ends or the app closes, and with
    /// `Network` when only the server can tell whose the file is, and does not
    /// answer. When it fails at [`Stage::Files`], every message is there.
    pub async fn run(self, step: impl Fn(Progress) -> Result<()>) -> Result<Imported> {
        let Self {
            file,
            origin,
            accept_damaged,
            session,
            mut signals,
            resting,
            secrets,
            clock,
            rng,
        } = self;
        let direct_chats = session.direct_chats(clock.clone());
        let Session { login, archive, .. } = session;
        let Login { device_id, device, .. } = login;
        let import = async {
            if !accept_damaged {
                file.check(&step).await?;
            }
            let mut pieces = file.pieces().await?;
            step(pieces.progress(Stage::Keys))?;
            let rests = resting.rest().await?;
            // One of its own: the modules have ended with theirs.
            let (matrix, crypto) = (device.matrix, device.crypto);
            let identity = DeviceIdentity::new(matrix, crypto, secrets, archive, clock, rng);
            let mut import = Import::into_account(
                file.reader(),
                Arc::new(identity),
                direct_chats,
                ImportSource::File,
                origin,
                accept_damaged,
            );
            loop {
                let piece = pieces.next().await?;
                let _writing = rests.may_write().await;
                let is_needed = match piece {
                    Some(piece) => import.push(&piece).await?,
                    None => false,
                };
                let stage = if import.has_messages() {
                    Stage::Files
                } else if import.has_keys() {
                    Stage::Messages
                } else {
                    Stage::Keys
                };
                step(pieces.progress(stage))?;
                if !is_needed {
                    break import.end().await;
                }
            }
        };
        tokio::select! {
            biased;
            () = signals.over(&device_id) => Err(UsirError::closed("the login is over, or the app closes")),
            imported = import => imported,
        }
    }
}
