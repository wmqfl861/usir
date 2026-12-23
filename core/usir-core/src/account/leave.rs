// SPDX-License-Identifier: AGPL-3.0-only

//! How a login ends: the user logs out, or the server says so.

use std::sync::Arc;
use std::time::Duration;

use usir_security::stored_key;
use usir_types::clock::timeout;
use usir_types::{DeviceId, Result, UsirError};

use super::file::{AccountFile, KeyToForget};
use super::{Inner, Known, Login, Phase, Reason, State};

/// How long the server has for taking note that this phone has logged out.
const LOG_OUT_LIMIT: Duration = Duration::from_secs(30);

impl Inner {
    /// See [`super::Account::log_out`].
    pub(super) async fn log_out(self: Arc<Self>, keep_messages: bool) -> Result<()> {
        let mut held = self.file.lock().await;
        let now = self.state.borrow().clone();
        let taking_over = now.phase == Phase::TakeoverPending;
        let keep = match now.phase {
            // Once more what an earlier one could not delete.
            Phase::SignedOut => {
                let forgotten = self.forget_key(&mut held).await;
                let Some(file) = &*held else { return forgotten };
                return self.places.sweep(file).await.and(forgotten);
            }
            // There is nothing to read, and nothing is to be deleted.
            Phase::ArchiveUnavailable if keep_messages => return Ok(()),
            // What has come over so far stays only with what was here.
            Phase::TakeoverPending => keep_messages && had_messages(held.as_ref()),
            Phase::SignedIn | Phase::ReadOnly | Phase::ArchiveUnavailable => keep_messages,
        };

        let mut file = held.clone().unwrap_or_default();
        // Where nobody can tell any more which account it was, it may have
        // been one with a key.
        if now.account.as_ref().is_none_or(Known::is_key_identity) {
            let user_id = now.account.as_ref().map(|known| known.user_id.clone());
            file.forget_key = Some(KeyToForget { user_id });
        }
        let login = match (now.login.clone(), &file.account) {
            // The server still has this phone.
            (None, Some(entry)) if now.reason == Some(Reason::LogInAgain) => match &entry.device {
                Some(device) => self.open_device(&entry.server, device).await,
                None => None,
            },
            (login, _) => login,
        };
        file.ended = match (taking_over, keep) {
            (true, _) => Some(Reason::TakeoverEnded),
            // Logging out does not bring it back.
            (false, true) if now.reason == Some(Reason::AccountDeleted) => now.reason,
            (false, true) => Some(Reason::LoggedOut),
            (false, false) => None,
        };
        let state = match (keep, &mut file.account, file.ended) {
            (true, Some(entry), Some(reason)) => {
                entry.device = None;
                now.read_only(reason)
            }
            _ => {
                file.account = None;
                State::signed_out(file.ended)
            }
        };
        self.commit(&mut held, file.clone()).await?;
        self.state.send_replace(state);
        if let Some(login) = login {
            self.log_out_at_server(login);
        }
        let forgotten = self.forget_key(&mut held).await;
        self.places.sweep(&file).await.and(forgotten)
    }

    /// Deletes the key that is to go, if there is one (`forget_key` in the
    /// file).
    pub(super) async fn forget_key(&self, held: &mut Option<AccountFile>) -> Result<()> {
        let Some(mut file) = held.clone() else { return Ok(()) };
        let Some(key) = file.forget_key.take() else {
            return Ok(());
        };
        stored_key::delete(&*self.secrets, key.user_id.as_ref()).await?;
        self.commit(held, file).await
    }

    /// See [`super::Account::refused`].
    pub(super) async fn login_is_over(self: Arc<Self>, device: DeviceId, refusal: UsirError) {
        let mut held = self.file.lock().await;
        let now = self.state.borrow().clone();
        if !now.is_logged_in_as(&device) {
            return;
        }
        if now.phase == Phase::TakeoverPending {
            return self.end_takeover(&mut held, now).await;
        }
        let stays_listed = refusal.params.is_some_and(|params| params.soft_logout == Some(true));
        let reason = if stays_listed {
            Reason::LogInAgain
        } else {
            Reason::DeviceGone
        };
        if let Some(mut file) = held.clone() {
            file.ended = Some(reason);
            if !stays_listed {
                file.forget(&device);
            }
            // When this fails, the next start hears the same from the server.
            let _ = self.commit(&mut held, file).await;
        }
        self.state.send_replace(now.read_only(reason));
    }

    /// See [`super::Account::deleted_at_server`].
    pub(super) async fn account_is_deleted(self: Arc<Self>) -> Result<()> {
        let mut held = self.file.lock().await;
        let now = self.state.borrow().clone();
        if let (Phase::ReadOnly, Some(mut file)) = (now.phase, held.clone()) {
            file.ended = Some(Reason::AccountDeleted);
            self.commit(&mut held, file).await?;
            self.state.send_replace(now.read_only(Reason::AccountDeleted));
        }
        Ok(())
    }

    /// The takeover that this phone was at has come to nothing: the account
    /// stays on the other phone.
    pub(super) async fn end_takeover(self: &Arc<Self>, held: &mut Option<AccountFile>, now: State) {
        let reason = Reason::TakeoverEnded;
        let keep = had_messages(held.as_ref());
        if let Some(mut file) = held.clone() {
            file.ended = Some(reason);
            if let Some(device) = file.device_mut() {
                device.takeover = None;
                let device = device.id.clone();
                file.forget(&device);
            }
            if !keep {
                file.account = None;
            }
            // As with any login that is over. What came over is deleted only
            // once that is written down.
            if self.commit(held, file).await.is_ok() {
                self.sweep_soon();
            }
        }
        self.state.send_replace(match keep {
            true => now.read_only(reason),
            false => State::signed_out(Some(reason)),
        });
    }

    /// Has the server log `login` out, in the background. When it cannot be
    /// reached, it counts on that device until the next login, which finds
    /// it among those of this phone.
    pub(super) fn log_out_at_server(self: &Arc<Self>, login: Login) {
        let (inner, clock) = (Arc::downgrade(self), Arc::clone(&self.clock));
        self.runtime.spawn(async move {
            let done = timeout(&*clock, LOG_OUT_LIMIT, login.device.matrix.log_out()).await;
            let (Ok(Ok(())), Some(inner)) = (done, inner.upgrade()) else {
                return;
            };
            let mut held = inner.file.lock().await;
            if let Some(mut file) = held.clone() {
                file.forget(&login.device_id);
                let _ = inner.commit(&mut held, file).await;
            }
        });
    }
}

/// Whether the phone had messages of the account before the takeover that it
/// is at.
fn had_messages(file: Option<&AccountFile>) -> bool {
    let takeover = file.and_then(AccountFile::takeover);
    takeover.is_none_or(|takeover| takeover.had_messages)
}
