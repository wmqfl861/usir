// SPDX-License-Identifier: AGPL-3.0-only

//! Moving everything from the old phone to the new one, face to face (WP4).
//! What the two say to each other is up to [`NewPhone`] and [`OldPhone`].
//!
//! Everything else rests on both of them meanwhile. On the old one it goes on
//! resting once the new one has everything, until that one has the account or
//! does not want it any more ([`Handover`]).

use std::sync::{Arc, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use futures::stream::BoxStream;
use tokio::sync::{Mutex, OwnedMutexGuard};
use tokio::task::JoinSet;
use usir_dm::engine::BackupImport;
use usir_security::links::{MigrationCode, Site};
use usir_security::migration::{Migration, NewPhone, OldPhone, Rest, State, codes};
use usir_types::clock::timeout;
use usir_types::transport::LocalConnector;
use usir_types::{Clock, DeviceId, ErrorKind, Result, ServerApi, UsirError};

use super::Online;
use super::rest::{Resting, Rests};
use super::restoring::connected;
use super::signals::{Session, Signals, Stand};
use crate::account::{Account, Phase};

/// How long the server has to tell the old phone about the takeover.
const ASK_LIMIT: Duration = Duration::from_secs(10);

/// How long until the old phone asks for that again.
const ASK_EVERY: Duration = Duration::from_secs(10);

impl Online {
    /// On the new phone, which is taking the account over: waits for the old
    /// one through `connector`, and takes in everything that it sends
    /// ([`NewPhone::receive`]). Answers after the first sync of this phone:
    /// only then the server can tell the old one which phone this is.
    ///
    /// Fails with `InvalidInput` when this phone is not taking the account
    /// over, with `Network` when it does not reach the server, and with
    /// `USIR_CLIENT_CLOSED` when the login ends or the app closes meanwhile.
    pub async fn receive_from_old_phone(&self, connector: Arc<dyn LocalConnector>) -> Result<Migration> {
        let state = self.account.state();
        let session = Session::of(&state).filter(|_| state.phase == Phase::TakeoverPending);
        let session = session.ok_or_else(|| UsirError::invalid_input("this phone is not taking the account over"))?;
        let mut signals = self.signals();
        tokio::select! {
            biased;
            () = signals.over(&session.login.device_id) => return Err(is_over()),
            connected = connected(self.connection()) => connected?,
        }
        let new_phone = NewPhone {
            connector,
            identity: self.identity_of(&session),
            direct_chats: Arc::new(BackupImport::new(session.archive.clone(), self.clock.clone())),
            rest: Arc::new(self.others(&session, true)),
            site: Site::OFFICIAL,
        };
        Ok(new_phone.receive())
    }

    /// On the old phone: whether `code` is of the phone that is taking the
    /// account over right now. That is for the server to say.
    ///
    /// Fails with `Conflict` [`OTHER_PHONE`](codes::OTHER_PHONE) when it is of
    /// another one, with `USIR_CLIENT_NO_SESSION` when nobody is logged in,
    /// and as [`ServerApi::takeover`].
    pub async fn check_new_phone(&self, code: &MigrationCode) -> Result<()> {
        let state = self.account.state();
        let session = Session::of(&state).ok_or_else(UsirError::no_session)?;
        let other_phone = || {
            let why = "the code is not of the phone that is taking this account over";
            UsirError::new(ErrorKind::Conflict, codes::OTHER_PHONE, why)
        };
        // The phone that takes the account over is no old one.
        if state.phase != Phase::SignedIn || code.user_id() != session.user_id.as_str() {
            return Err(other_phone());
        }
        let login = &session.login;
        match login.server.takeover().await {
            Ok(Some(takeover)) if takeover.new_device.as_str() == code.device_id() => Ok(()),
            Ok(_) => Err(other_phone()),
            Err(error) => {
                self.account.refused(&login.device_id, &error).await;
                Err(error)
            }
        }
    }

    /// On the old phone: sends everything to the new one, which shows `code`,
    /// through `connector` ([`OldPhone::send`]), once the server has said that
    /// it is the right one ([`Self::check_new_phone`], as which this fails).
    /// The user has agreed to that.
    ///
    /// Once the new phone has everything, this one takes part in nothing any
    /// more for as long as the account is on its way ([`Handover`]), whether
    /// anybody keeps the [`Migration`] or not. The next one ends that as well.
    pub async fn send_to_new_phone(
        &self,
        connector: Arc<dyn LocalConnector>,
        code: MigrationCode,
    ) -> Result<Migration> {
        self.check_new_phone(&code).await?;
        let session = Session::of(&self.account.state()).ok_or_else(UsirError::no_session)?;
        let others = Arc::new(self.others(&session, false));
        let handover = Handover {
            others: others.clone(),
            new_phone: DeviceId::new(code.device_id()),
            server: session.login.server.clone(),
            account: self.account.clone(),
            clock: self.clock.clone(),
        };
        let old_phone = OldPhone {
            connector,
            identity: self.identity_of(&session),
            rest: others,
        };
        let mut handovers = self.handover.lock().unwrap_or_else(PoisonError::into_inner);
        // The one before lets go: this one has to have everything rest too.
        *handovers = JoinSet::new();
        let migration = old_phone.send(code);
        handovers.spawn(handover.run(migration.states()));
        Ok(migration)
    }

    pub(super) fn others(&self, session: &Session, takes_in: bool) -> Others {
        Others {
            resting: self.resting.clone(),
            takes_in,
            held: Mutex::default(),
            device: session.login.device_id.clone(),
            signals: self.signals(),
        }
    }
}

fn is_over() -> UsirError {
    UsirError::closed("the login is over, or the app closes")
}

/// Everything on this phone that has nothing to do with the migration.
pub(super) struct Others {
    resting: Arc<Resting>,
    /// Whether what comes is written down here.
    takes_in: bool,
    held: Mutex<Option<Held>>,
    /// The login that the migration is for.
    device: DeviceId,
    signals: Signals,
}

/// Everything rests for as long as this is here.
struct Held {
    /// The import does not say when it writes, so it may all the time. The
    /// system does not wait for that: the migration ends then.
    _writing: Option<OwnedMutexGuard<()>>,
    _rests: Rests,
}

#[async_trait]
impl Rest for Others {
    async fn stop(&self) -> Result<()> {
        let mut held = self.held.lock().await;
        if held.is_none() {
            let rests = self.resting.rest().await?;
            let writing = match self.takes_in {
                true => Some(rests.may_write().await),
                false => None,
            };
            *held = Some(Held {
                _writing: writing,
                _rests: rests,
            });
        }
        Ok(())
    }

    async fn go_on(&self) {
        *self.held.lock().await = None;
    }

    async fn over(&self) -> UsirError {
        let mut signals = self.signals.clone();
        loop {
            match signals.stand(&self.device) {
                Stand::Over => return is_over(),
                Stand::Suspended => {
                    let why = "the system suspends the app";
                    return UsirError::new(ErrorKind::Network, codes::INTERRUPTED, why);
                }
                _ => signals.change(&self.device).await,
            }
        }
    }
}

/// What the old phone does once the new one has everything: nothing, until the
/// new one has the account as well, which logs this one out. What reached only
/// this one after the last message went across would never get to the new one,
/// and that sends what is still waiting to be sent.
///
/// This phone does not sync meanwhile, so it asks for itself how it stands.
/// When the new phone does not take the account over any more, everything goes
/// on here.
struct Handover {
    others: Arc<Others>,
    new_phone: DeviceId,
    server: Arc<dyn ServerApi>,
    account: Account,
    clock: Arc<dyn Clock>,
}

impl Handover {
    /// Follows a migration, and has everything go on when this is over or
    /// dropped. A migration that fails does so itself.
    async fn run(self, states: BoxStream<'static, State>) {
        let is_done = async |state| matches!(state, State::Done { .. });
        if !states.any(is_done).await {
            return;
        }
        let mut signals = self.others.signals.clone();
        tokio::select! {
            biased;
            () = signals.over(&self.others.device) => {}
            () = self.given_up() => {}
        }
    }

    /// Completes once the new phone does not take the account over any more.
    async fn given_up(&self) {
        let (mut signals, device) = (self.others.signals.clone(), &self.others.device);
        let mut is_gone = false;
        while signals.stand(device) != Stand::Over {
            if !signals.is_in_front() || !signals.has_network() {
                signals.change(device).await;
                continue;
            }
            match timeout(&*self.clock, ASK_LIMIT, self.server.takeover()).await {
                Ok(Ok(Some(takeover))) if takeover.new_device == self.new_phone => is_gone = false,
                // Or it has just got the account: then the server logs this
                // phone out in a moment.
                Ok(Ok(None)) if !is_gone => is_gone = true,
                Ok(Ok(_)) => return,
                Ok(Err(error)) => self.account.refused(device, &error).await,
                Err(_) => {}
            }
            self.clock.sleep(ASK_EVERY).await;
        }
    }
}
