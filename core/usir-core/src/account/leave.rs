// SPDX-License-Identifier: AGPL-3.0-only

//! How a login ends: the user logs out or deletes the account, or the server
//! says so.

use std::sync::Arc;
use std::time::Duration;

use usir_security::stored_key;
use usir_types::clock::timeout;
use usir_types::crypto::ReauthCredential;
use usir_types::error_codes::USIR_AUTH_REAUTH_INVALID;
use usir_types::{DeviceId, ErrorKind, Result, UsirError};

use super::file::{AccountFile, KeyToForget};
use super::{Inner, Known, Login, Phase, Reason, State};

/// How long the server has for taking note that this phone has logged out.
const LOG_OUT_LIMIT: Duration = Duration::from_secs(30);

/// How long until the server is asked once more to delete the account, when
/// it may have done so and its answer got lost.
const ASK_AGAIN: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(4)];

impl Inner {
    /// See [`super::Account::log_out`].
    pub(super) async fn log_out(self: Arc<Self>, keep_messages: bool) -> Result<()> {
        let mut held = self.file.lock().await;
        let now = self.state.borrow().clone();
        let taking_over = now.phase == Phase::TakeoverPending;
        let keep = match now.phase {
            // Once more what an earlier one could not delete.
            Phase::SignedOut => return self.clean_up(&mut held).await,
            // There is nothing to read, and nothing is to be deleted.
            Phase::ArchiveUnavailable if keep_messages => return Ok(()),
            // What has come over so far stays only with what was here.
            Phase::TakeoverPending => keep_messages && had_messages(held.as_ref()),
            Phase::SignedIn | Phase::ReadOnly | Phase::ArchiveUnavailable => keep_messages,
        };

        let file = held.clone().unwrap_or_default();
        let login = match (now.login.clone(), &file.account) {
            // The server still has this phone.
            (None, Some(entry)) if now.reason == Some(Reason::LogInAgain) => match &entry.device {
                Some(device) => self.open_device(&entry.server, device).await,
                None => None,
            },
            (login, _) => login,
        };
        let ended = match (taking_over, keep) {
            (true, _) => Some(Reason::TakeoverEnded),
            // Logging out does not bring it back.
            (false, true) if now.reason == Some(Reason::AccountDeleted) => now.reason,
            (false, true) => Some(Reason::LoggedOut),
            (false, false) => None,
        };
        self.leave(&mut held, file, now, keep, ended).await?;
        if let Some(login) = login {
            self.log_out_at_server(login);
        }
        self.clean_up(&mut held).await
    }

    /// See [`super::Account::delete`].
    pub(super) async fn delete(self: Arc<Self>, credential: ReauthCredential, keep_messages: bool) -> Result<()> {
        // With this in hand: the server logs this phone out before it
        // answers, and whoever hears of that has to wait.
        let mut held = self.file.lock().await;
        let now = self.state.borrow().clone();
        let login = now.login.clone().filter(|_| now.phase == Phase::SignedIn);
        let login = login.ok_or_else(UsirError::no_session)?;
        self.delete_at_server(&login, &credential).await?;

        let mut file = held.clone().unwrap_or_default();
        file.forget(&login.device_id);
        let reason = Reason::AccountDeleted;
        let ended = keep_messages.then_some(reason);
        if let Err(e) = self.leave(&mut held, file, now.clone(), keep_messages, ended).await {
            // The account is gone all the same. The next start hears from the
            // server that this login is over.
            self.state.send_replace(now.read_only(reason));
            return Err(e);
        }
        self.clean_up(&mut held).await
    }

    async fn delete_at_server(&self, login: &Login, credential: &ReauthCredential) -> Result<()> {
        let mut may_be_done = false;
        let mut waits = ASK_AGAIN.iter();
        loop {
            let Err(refusal) = login.server.deactivate(credential).await else {
                return Ok(());
            };
            let is_used_up = refusal.code == USIR_AUTH_REAUTH_INVALID;
            if is_used_up && self.is_logged_out(login).await {
                // An earlier request has done it.
                return Ok(());
            }
            let is_unanswered = matches!(refusal.kind, ErrorKind::Network | ErrorKind::Unavailable);
            // The server may still be at it.
            may_be_done = is_unanswered || may_be_done && is_used_up;
            match waits.next() {
                Some(wait) if may_be_done => self.clock.sleep(*wait).await,
                _ => return Err(refusal),
            }
        }
    }

    /// Whether the server says that `login` is over.
    async fn is_logged_out(&self, login: &Login) -> bool {
        let answer = login.device.matrix.logged_in_devices().await;
        answer.is_err_and(|refusal| refusal.is_login_over())
    }

    /// The user leaves the account: it stays here to read when they `keep` it,
    /// and `ended` says why; else nothing of it does. The key of a key
    /// identity goes either way. What is to go is still to be deleted
    /// ([`Self::clean_up`]). On an error nothing has changed.
    async fn leave(
        &self,
        held: &mut Option<AccountFile>,
        mut file: AccountFile,
        now: State,
        keep: bool,
        ended: Option<Reason>,
    ) -> Result<()> {
        // Where nobody can tell any more which account it was, it may have
        // been one with a key.
        if now.account.as_ref().is_none_or(Known::is_key_identity) {
            let user_id = now.account.as_ref().map(|known| known.user_id.clone());
            file.forget_key = Some(KeyToForget { user_id });
        }
        file.ended = ended;
        let state = match (keep, &mut file.account, ended) {
            (true, Some(entry), Some(reason)) => {
                entry.device = None;
                now.read_only(reason)
            }
            _ => {
                file.account = None;
                State::signed_out(ended)
            }
        };
        self.commit(held, file).await?;
        self.state.send_replace(state);
        Ok(())
    }

    /// Deletes what the file does not name any more.
    async fn clean_up(&self, held: &mut Option<AccountFile>) -> Result<()> {
        let forgotten = self.forget_key(held).await;
        let Some(file) = &*held else { return forgotten };
        self.places.sweep(file).await.and(forgotten)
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
        if let (Phase::SignedIn | Phase::ReadOnly, Some(mut file)) = (now.phase, held.clone()) {
            file.ended = Some(Reason::AccountDeleted);
            if let Some(login) = &now.login {
                file.forget(&login.device_id);
            }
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
