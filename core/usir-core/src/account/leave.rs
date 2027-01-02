// SPDX-License-Identifier: AGPL-3.0-only

//! How a login ends: the user logs out or deletes the account, or the server
//! says so.

use std::sync::Arc;
use std::time::Duration;

use usir_security::stored_key;
use usir_types::clock::timeout;
use usir_types::crypto::ReauthCredential;
use usir_types::error_codes::USIR_AUTH_REAUTH_INVALID;
use usir_types::server_api::Suspension;
use usir_types::{DeviceId, ErrorKind, Result, Timestamp, UserId, UsirError};

use super::file::{AccountFile, KeyToForget, PendingDeletion};
use super::standing::last_known;
use super::{Inner, Known, Login, Phase, Reason, State};

/// How long the server has for taking note that this phone has logged out.
const LOG_OUT_LIMIT: Duration = Duration::from_secs(30);

/// How long until the server is asked once more to delete the account, when
/// it may have done so and its answer got lost.
const ASK_AGAIN: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(4)];

/// How long all of that may take. The user is waiting, and an answer that
/// does not come by then is found out later as well ([`PendingDeletion`]).
const ASK_AGAIN_LIMIT: Duration = Duration::from_secs(30);

/// How long a server may be at a deletion that it did not answer
/// (`SWEEP_AFTER_MS` in `auth/deactivate.py`). When it still knows this phone
/// after that, it has not done it and will not.
const DELETED_WITHIN: Duration = Duration::from_secs(300);

/// What came of asking the server to delete the account.
enum Asked {
    /// It has done it.
    Done,
    /// It has not, and says why.
    Refused(UsirError),
    /// It may have done it, or still be at it.
    Unanswered(UsirError),
}

impl Inner {
    /// See [`super::Account::log_out`].
    pub(super) async fn log_out(self: Arc<Self>, keep_messages: bool) -> Result<()> {
        let mut held = self.hold().await?;
        self.log_out_now(&mut held, keep_messages).await
    }

    async fn log_out_now(self: &Arc<Self>, held: &mut Option<AccountFile>, keep_messages: bool) -> Result<()> {
        let now = self.state.borrow().clone();
        let taking_over = now.phase == Phase::TakeoverPending;
        let keep = match now.phase {
            // Once more what an earlier one could not delete.
            Phase::SignedOut => return self.clean_up(held).await,
            // There is nothing to read, and nothing is to be deleted.
            Phase::ArchiveUnavailable if keep_messages => return Ok(()),
            // What has come over so far stays only with what was here.
            Phase::TakeoverPending => keep_messages && had_messages(held.as_ref()),
            Phase::SignedIn | Phase::ReadOnly | Phase::ArchiveUnavailable => keep_messages,
        };

        let file = held.clone().unwrap_or_default();
        let login = match (now.login.clone(), &file.account) {
            // The server still has this phone. When that cannot be told now,
            // the user leaves all the same.
            (None, Some(entry)) if now.reason == Some(Reason::LogInAgain) => match &entry.device {
                Some(device) => self.open_device(&entry.server, device).await.ok().flatten(),
                None => None,
            },
            (login, _) => login,
        };
        let ended = match (taking_over, keep) {
            (true, _) => Some(Reason::TakeoverEnded),
            // Logging out does not bring it back.
            (false, true) if now.reason.is_some_and(|r| r.is_gone() || r.may_be_the_operator()) => now.reason,
            (false, true) => Some(Reason::LoggedOut),
            (false, false) => None,
        };
        self.leave(held, file, now, keep, ended).await?;
        if let Some(login) = login {
            self.log_out_at_server(login);
        }
        self.clean_up(held).await
    }

    /// See [`super::Account::delete`].
    pub(super) async fn delete(self: Arc<Self>, credential: ReauthCredential, keep_messages: bool) -> Result<()> {
        // With this in hand: the server logs this phone out before it
        // answers, and whoever hears of that has to wait.
        let mut held = self.hold().await?;
        let now = self.state.borrow().clone();
        if now.reason.is_some_and(Reason::is_gone) {
            // An earlier request has done it, which this phone has heard since,
            // or somebody else has.
            return self.log_out_now(&mut held, keep_messages).await;
        }
        let login = now.login.clone().filter(|_| now.phase == Phase::SignedIn);
        let login = login.ok_or_else(UsirError::no_session)?;

        let asked_before = held.as_ref().and_then(AccountFile::deletion).is_some();
        let deletion = PendingDeletion {
            keep_messages,
            asked_at: self.clock.now(),
        };
        // Written down before the server is asked: the app may be closed at
        // any moment. Where that does not work the account goes all the same.
        let _ = self.note_deletion(&mut held, Some(deletion)).await;
        match self.delete_at_server(&login, &credential, asked_before).await {
            Asked::Done => {
                let ended = keep_messages.then_some(Reason::AccountDeleted);
                self.end_deleted(&mut held, now, &login.device_id, keep_messages, ended)
                    .await
            }
            Asked::Unanswered(failure) => Err(failure),
            Asked::Refused(refusal) => {
                let _ = self.note_deletion(&mut held, None).await;
                Err(refusal)
            }
        }
    }

    /// See [`super::Account::was_deleted`].
    pub(super) async fn was_deleted(self: Arc<Self>, keep_messages: bool) -> Result<bool> {
        let mut held = self.hold().await?;
        let now = self.state.borrow().clone();
        if now.reason.is_some_and(Reason::is_gone) {
            self.log_out_now(&mut held, keep_messages).await?;
            return Ok(true);
        }
        let (Some(login), Some(_)) = (&now.login, held.as_ref().and_then(AccountFile::deletion)) else {
            return Ok(false);
        };
        if !self.is_logged_out(login).await {
            return Ok(false);
        }
        let device = login.device_id.clone();
        let ended = keep_messages.then_some(Reason::AccountDeleted);
        self.end_deleted(&mut held, now, &device, keep_messages, ended).await?;
        Ok(true)
    }

    /// Has the server delete the account. `asked_before` tells that it may
    /// have done so already, for an earlier [`Self::delete`].
    async fn delete_at_server(&self, login: &Login, credential: &ReauthCredential, asked_before: bool) -> Asked {
        let mut asked = self.ask_to_delete(login, credential, asked_before).await;
        let ask_again = async {
            for wait in ASK_AGAIN {
                if !matches!(asked, Asked::Unanswered(_)) {
                    break;
                }
                self.clock.sleep(wait).await;
                asked = self.ask_to_delete(login, credential, true).await;
            }
        };
        let _ = timeout(&*self.clock, ASK_AGAIN_LIMIT, self.unless_closing(ask_again)).await;
        asked
    }

    /// One request for that. `may_be_done` tells that an earlier one got no
    /// answer.
    async fn ask_to_delete(&self, login: &Login, credential: &ReauthCredential, may_be_done: bool) -> Asked {
        let Err(refusal) = self.answer(login.server.deactivate(credential)).await else {
            return Asked::Done;
        };
        match refusal.kind {
            ErrorKind::Network | ErrorKind::Unavailable => Asked::Unanswered(refusal),
            // It says nothing about the one before.
            ErrorKind::RateLimited if may_be_done => Asked::Unanswered(refusal),
            // The one before has used the credential up. The server logs this
            // phone out when it does what that was for.
            _ if refusal.code == USIR_AUTH_REAUTH_INVALID && may_be_done => match self.is_logged_out(login).await {
                true => Asked::Done,
                false => Asked::Unanswered(refusal),
            },
            _ => Asked::Refused(refusal),
        }
    }

    /// Whether the server says that `login` is over for good.
    async fn is_logged_out(&self, login: &Login) -> bool {
        let answer = self.answer(login.device.matrix.logged_in_devices()).await;
        answer.is_err_and(|refusal| refusal.is_login_over() && !stays_listed(&refusal))
    }

    /// Writes down that the user has asked the server to delete the account,
    /// or that nothing came of it.
    async fn note_deletion(&self, held: &mut Option<AccountFile>, deletion: Option<PendingDeletion>) -> Result<()> {
        let Some(mut file) = held.clone() else { return Ok(()) };
        if let Some(device) = file.device_mut() {
            device.deletion = deletion;
        }
        self.commit(held, file).await
    }

    /// The server has deleted the account, as the user of this phone wanted:
    /// its login as `device` ends as when they log out, and `ended` says why.
    async fn end_deleted(
        &self,
        held: &mut Option<AccountFile>,
        now: State,
        device: &DeviceId,
        keep: bool,
        ended: Option<Reason>,
    ) -> Result<()> {
        let mut file = held.clone().unwrap_or_default();
        file.forget(device);
        if let Err(e) = self.leave(held, file, now.clone(), keep, ended).await {
            // The account is gone all the same. The next start hears from the
            // server that this login is over.
            self.state.send_replace(now.read_only(Reason::AccountDeleted));
            return Err(e);
        }
        self.clean_up(held).await
    }

    /// See [`super::Account::is_served`].
    pub(super) async fn login_still_counts(self: Arc<Self>, device: DeviceId, sent_at: Timestamp) {
        let Ok(mut held) = self.hold().await else { return };
        let Some(deletion) = held.as_ref().and_then(AccountFile::deletion) else {
            return;
        };
        let is_over = match sent_at.checked_duration_since(deletion.asked_at) {
            Some(waited) => waited >= DELETED_WITHIN,
            // The request was on its way before, or the phone's clock was set
            // back since: then nobody can tell how long ago the deletion is.
            None => self.clock.now() < deletion.asked_at,
        };
        if is_over && self.state.borrow().is_logged_in_as(&device) {
            let _ = self.note_deletion(&mut held, None).await;
        }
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
                // Whoever gives a takeover up leaves everything as it was.
                if reason != Reason::TakeoverEnded {
                    entry.before.clear();
                }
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
        let Ok(mut held) = self.hold().await else { return };
        let now = self.state.borrow().clone();
        if !now.is_logged_in_as(&device) {
            return;
        }
        if now.phase == Phase::TakeoverPending {
            return self.end_takeover(&mut held, now).await;
        }
        let stays_listed = stays_listed(&refusal);
        // The user has had the account deleted, and the answer never came. A
        // phone that was taking the account over may as well have it now.
        let deletion = held.as_ref().and_then(AccountFile::deletion);
        if let Some(deletion) = deletion.filter(|_| !stays_listed && now.new_phone.is_none()) {
            let (keep, ended) = (deletion.keep_messages, Some(Reason::AccountDeleted));
            let _ = self.end_deleted(&mut held, now, &device, keep, ended).await;
            return;
        }
        let reason = if stays_listed {
            Reason::LogInAgain
        } else if self.is_stopped(&now) {
            Reason::AccountStopped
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

    /// Whether the operator of the server has most likely stopped the account
    /// that `now` was logged in to: they had suspended it, and the time to
    /// appeal, before which they cannot, is over. While another phone was
    /// taking the account over, that is the likelier reason.
    fn is_stopped(&self, now: &State) -> bool {
        let is_open = |said: &Suspension| self.clock.now() < said.appeal_until;
        now.new_phone.is_none() && now.suspension.as_ref().is_some_and(|said| !is_open(said))
    }

    /// See [`super::Account::deleted_at_server`].
    pub(super) async fn account_is_deleted(self: Arc<Self>, user_id: UserId) -> Result<()> {
        let mut held = self.hold().await?;
        let now = self.state.borrow().clone();
        let is_here = now.account.as_ref().is_some_and(|known| known.user_id == user_id);
        if let (true, Phase::SignedIn | Phase::ReadOnly, Some(mut file)) = (is_here, now.phase, held.clone()) {
            // The answer to that may never have come.
            let from_here = now.reason == Some(Reason::AccountDeleted) || file.deletion().is_some();
            let reason = if from_here {
                Reason::AccountDeleted
            } else {
                Reason::AccountGone
            };
            file.ended = Some(reason);
            if let Some(login) = &now.login {
                file.forget(&login.device_id);
            }
            self.commit(&mut held, file).await?;
            // The login may have been over for long.
            let suspension = match &now.archive {
                Some(archive) => last_known(archive).await,
                None => None,
            };
            self.state.send_replace(State { suspension, ..now }.read_only(reason));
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

/// Whether the server that refuses a login still lists the device: the user
/// logs in again, and is the same phone.
fn stays_listed(refusal: &UsirError) -> bool {
    let params = refusal.params.as_ref();
    params.is_some_and(|params| params.soft_logout == Some(true))
}

/// Whether the phone had messages of the account before the takeover that it
/// is at.
fn had_messages(file: Option<&AccountFile>) -> bool {
    let takeover = file.and_then(AccountFile::takeover);
    takeover.is_none_or(|takeover| takeover.had_messages)
}
