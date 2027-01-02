// SPDX-License-Identifier: AGPL-3.0-only

//! The archive is damaged, and the user has what can still be read of it
//! saved ([`Account::repair_archive`]).

#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use usir_store::{Repaired, SqlArchive};
use usir_types::archive::Mutation;
use usir_types::{Archive, DeviceId, Result, UsirError};

use super::places::{Kind, Place};
use super::{Account, Inner, LOGIN_IDENTITY, Reason, State};

/// The setting that has the [`Note`]. It stays on this phone.
const NOTE: &str = "device.repair";

/// How long whoever uses the login or the archive has to let go of them.
/// Nothing goes on any more by then, so that takes no time.
pub(super) const LETS_GO: Duration = Duration::from_secs(10);

/// What an archive has lost, and nobody can bring back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Losses {
    /// How many messages, as far as anybody can tell.
    pub messages: u64,
    /// Settings can be lost. What the user has not set, the app decides.
    pub settings: bool,
}

/// What a repaired archive says about that. It is written together with the
/// archive, so that nobody has the one without the other.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Note {
    /// What the user has not seen yet.
    losses: Losses,
    /// The device that this phone was, when something is lost of what the app
    /// itself keeps in the archive. The server tells each device only once
    /// what happens, so only as another one the app gets that together again.
    ended: Option<DeviceId>,
}

impl Note {
    /// What there is to say when a phone that is logged in as `device`, if it
    /// is, has its archive back like this.
    fn of(repaired: &Repaired, device: Option<DeviceId>) -> Self {
        Self {
            losses: Losses {
                messages: repaired.lost.len() as u64,
                settings: repaired.are_settings_lost,
            },
            ended: device.filter(|_| repaired.is_state_lost),
        }
    }

    /// The one in `archive`.
    pub(super) async fn read(archive: &SqlArchive) -> Self {
        let written = archive.setting(NOTE).await.ok().flatten();
        written
            .and_then(|written| serde_json::from_value(written).ok())
            .unwrap_or_default()
    }

    /// It as a setting; `None` when there is nothing to say.
    fn to_json(&self) -> Option<Value> {
        (*self != Self::default()).then(|| serde_json::to_value(self).expect("JSON"))
    }

    pub(super) fn losses(&self) -> Option<Losses> {
        Some(self.losses.clone()).filter(|losses| *losses != Losses::default())
    }

    /// Whether the login as `device` cannot go on.
    pub(super) fn ends(&self, device: &DeviceId) -> bool {
        self.ended.as_ref() == Some(device)
    }
}

impl Account {
    /// Saves what can still be read of the archive: a new one takes its place
    /// ([`SqlArchive::repair`]). `progress` hears how much of it is done, and
    /// stops it with an error.
    ///
    /// Meanwhile the account stands as if its archive could not be opened, and
    /// whoever uses that or the login loses it: nothing is to go on
    /// ([`Online::repair_archive`](crate::Online::repair_archive) sees to
    /// that). Afterwards the phone is logged in as before. But when something
    /// is lost of what the app itself keeps there, the user has to log in
    /// again ([`Reason::LogInAgain`]). [`State::losses`] says what else is
    /// gone.
    ///
    /// Fails as [`SqlArchive::repair`] does, and without an account whose
    /// archive is known with `USIR_CLIENT_NO_SESSION`. Then, and when it is
    /// stopped, everything is as it was.
    pub(crate) async fn repair_archive(
        &self,
        progress: impl Fn(u64, u64) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        self.run(Arc::clone(&self.inner).repair_archive(progress)).await?
    }

    /// The user has seen what is lost ([`State::losses`]).
    pub async fn forget_losses(&self) -> Result<()> {
        self.run(Arc::clone(&self.inner).forget_losses()).await?
    }
}

impl Inner {
    /// Opens the archive in `place`, or makes one there. As soon as something
    /// of it cannot be read, the state says so.
    pub(super) async fn open_archive(self: &Arc<Self>, place: &Place) -> Result<Arc<SqlArchive>> {
        let archive = self.places.open_archive(place).await?;
        let (inner, damage, opened) = (Arc::downgrade(self), archive.damage(), Arc::downgrade(&archive));
        self.runtime.spawn(async move {
            let (true, Some(inner)) = (damage.await, inner.upgrade()) else {
                return;
            };
            // Whoever has opened it may not have said so yet.
            let Ok(_held) = inner.hold().await else { return };
            inner.state.send_if_modified(|now| {
                let is_it = |archive| Weak::ptr_eq(&Arc::downgrade(archive), &opened);
                let is_open = now.archive.as_ref().is_some_and(is_it);
                now.is_damaged |= is_open;
                is_open
            });
        });
        Ok(archive)
    }

    /// See [`Account::repair_archive`].
    async fn repair_archive(self: Arc<Self>, progress: impl Fn(u64, u64) -> Result<()> + Send + 'static) -> Result<()> {
        let mut held = self.hold().await?;
        let file = held.clone().unwrap_or_default();
        let Some(entry) = &file.account else {
            return Err(UsirError::no_session());
        };
        let mut now = self.state.borrow().clone();
        let (archive, login, was_damaged) = (now.archive.take(), now.login.take(), now.is_damaged);
        self.state.send_replace(State {
            before_repair: Some(Arc::new(now.clone())),
            ..State::unavailable(now.account, Reason::ArchiveDamaged)
        });
        self.let_go(archive, login, LETS_GO).await;

        let device = entry.device.as_ref().filter(|_| file.ended.is_none());
        let identity = match device {
            Some(device) => self.identity_of(device).await,
            None => None,
        };
        let settings = {
            let device = device.map(|device| device.id.clone());
            move |repaired: &Repaired| {
                let note = Note::of(repaired, device).to_json();
                let identity = identity.map(|identity| serde_json::to_value(identity).expect("JSON"));
                let settings = [(NOTE, note), (LOGIN_IDENTITY, identity)].into_iter();
                settings
                    .filter_map(|(key, value)| Some((key.to_owned(), value?)))
                    .collect()
            }
        };
        let config = self.places.archive(&Place::new(Kind::Archive, &entry.archive));
        let repaired = SqlArchive::repair(&config, &*self.secrets, progress, settings).await;

        // Its stores are opened anew: what the syncs have brought and nobody
        // has stored comes again only then.
        let mut state = match self.look_at(&file).await {
            Ok(state) => state,
            Err(e) => return Err(repaired.err().unwrap_or(e)),
        };
        state.is_damaged |= was_damaged && repaired.is_err();
        let ended = device.filter(|_| repaired.as_ref().is_ok_and(|repaired| repaired.is_state_lost));
        if let Some(device) = ended
            && let Ok(Some(login)) = self.open_device(&entry.server, device).await
        {
            self.log_out_at_server(login);
        }
        if ended.is_some_and(|device| device.takeover.is_some()) {
            self.end_takeover(&mut held, state).await;
        } else {
            self.state.send_replace(state);
        }
        drop(held);
        self.hold_takeover(false);
        repaired.map(drop)
    }

    /// See [`Account::forget_losses`].
    async fn forget_losses(self: Arc<Self>) -> Result<()> {
        let _held = self.hold().await?;
        let Some(archive) = self.state.borrow().archive.clone() else {
            return Ok(());
        };
        let seen = Note {
            losses: Losses::default(),
            ..Note::read(&archive).await
        };
        let setting = Mutation::SetSetting {
            key: NOTE.to_owned(),
            value: seen.to_json(),
        };
        archive.commit(vec![setting]).await?;
        self.state.send_if_modified(|now| now.losses.take().is_some());
        Ok(())
    }
}
