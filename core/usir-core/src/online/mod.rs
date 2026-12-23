// SPDX-License-Identifier: AGPL-3.0-only

//! [`Online`]: what goes on for the account on this phone while the app is
//! open. It syncs for whoever is logged in, gets the connection back when
//! that breaks, pauses while the app is in the background or the phone has
//! no network, and says how it stands ([`Connection`]). On the way it notices
//! when another phone is taking the account over.
//!
//! For each login it makes the modules that work for it ([`Modules`]): who
//! the account is, the direct chats, the communities. They get what the syncs
//! bring.
//!
//! `docs/adr/0028-sync-loop.md` has the reasons.

mod communities;
mod modules;
mod new_phone;
mod own_server;
mod rest;
mod signals;
mod syncing;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use tokio::runtime::Handle;
use tokio::sync::watch;
use usir_security::migration::Rest;
use usir_types::{Clock, Result, Rng, UsirError};

pub use self::communities::{Communities, InUse};
use self::modules::AtWork;
pub use self::modules::Modules;
use self::rest::Resting;
use self::signals::{Session, Signals, Stand};
use self::syncing::Course;
use crate::account::{Account, Login, State};
use crate::host::Host;

/// Whether this phone reaches the account's server (C1 `Connection`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    /// It need not: nobody is logged in.
    Idle,
    /// It is at it. What came in meanwhile is not all here yet.
    Connecting,
    /// Connected, and everything up to now is here.
    Connected,
    /// The phone has no network.
    NoNetwork,
    /// The phone has a network, and the server does not answer. This goes on
    /// trying.
    ServerUnreachable,
}

/// See the module documentation. Dropping it ends it, in the background: a
/// sync whose answer has come is still taken in, or it would be lost.
pub struct Online {
    connection: watch::Receiver<Connection>,
    account: watch::Receiver<State>,
    modules: watch::Receiver<Option<Modules>>,
    resting: Arc<Resting>,
    open: watch::Sender<bool>,
}

impl Online {
    /// For `account`, which is the one on this phone, and `host`, the phone.
    /// To be called on the tokio runtime on which all of it is to run.
    pub fn start(account: &Account, host: &Host, clock: Arc<dyn Clock>, rng: Arc<dyn Rng>) -> Self {
        let now = match account.state().login {
            Some(_) => Connection::Connecting,
            None => Connection::Idle,
        };
        let (shown, connection) = watch::channel(now);
        let (at_work, modules) = watch::channel(None);
        let (resting, at_rest) = Resting::new();
        let open = watch::Sender::new(true);
        let work = Work {
            account: account.clone(),
            host: host.clone(),
            signals: Signals::new(account, host, &open, &resting),
            clock,
            rng,
            shown,
            modules: at_work,
            at_rest,
        };
        Handle::current().spawn(work.run());
        Self {
            connection,
            account: account.states(),
            modules,
            resting: Arc::new(resting),
            open,
        }
    }

    /// Follows how it stands: now, and every change.
    pub fn connection(&self) -> watch::Receiver<Connection> {
        self.connection.clone()
    }

    /// Follows what works for the account: `None` without a login, and while
    /// everything rests. Others take the place of these when they had to be
    /// made anew, and with the next login.
    pub fn modules(&self) -> watch::Receiver<Option<Modules>> {
        self.modules.clone()
    }

    /// Calls `work` with what works for the account. Waits when the login has
    /// only just begun. Fails with `USIR_CLIENT_NO_SESSION` without a login,
    /// and with `USIR_CLIENT_CLOSED` while everything rests, or when the
    /// modules end before `work` does; that stops where it is then.
    pub async fn with<T, F>(&self, work: impl FnOnce(Modules) -> F) -> Result<T>
    where
        F: Future<Output = Result<T>>,
    {
        let mut now = self.modules.clone();
        let modules = self.at_work(&mut now).await?;
        tokio::select! {
            biased;
            done = work(modules) => done,
            _ = now.changed() => Err(UsirError::closed("what works for the account has ended")),
        }
    }

    /// What works for the login that there is, seen in `now`.
    async fn at_work(&self, now: &mut watch::Receiver<Option<Modules>>) -> Result<Modules> {
        let (mut account, mut rests) = (self.account.clone(), self.resting.is_wanted());
        loop {
            let login = account.borrow_and_update().login.clone();
            let Some(Login { device_id, .. }) = login else {
                return Err(UsirError::no_session());
            };
            let modules = now.borrow_and_update().clone();
            if let Some(modules) = modules.filter(|modules| modules.login.device_id == device_id) {
                return Ok(modules);
            }
            if *rests.borrow_and_update() {
                return Err(UsirError::closed("everything rests"));
            }
            tokio::select! {
                Ok(()) = account.changed() => {}
                Ok(()) = now.changed() => {}
                Ok(()) = rests.changed() => {}
                else => return Err(UsirError::closed("the app is closing")),
            }
        }
    }

    /// For moving everything to another phone, and for taking in a backup:
    /// stops the syncs and the modules, and starts them again.
    pub fn rest(&self) -> Arc<dyn Rest> {
        self.resting.clone()
    }
}

impl Drop for Online {
    fn drop(&mut self) {
        self.open.send_replace(false);
    }
}

/// What does it.
struct Work {
    account: Account,
    host: Host,
    signals: Signals,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    shown: watch::Sender<Connection>,
    modules: watch::Sender<Option<Modules>>,
    /// Whether nothing of this is going on.
    at_rest: watch::Sender<bool>,
}

impl Work {
    /// Goes from one login to the next until the app closes. Each is over
    /// before the next begins.
    async fn run(mut self) {
        while let Some(session) = self.signals.login().await {
            self.work_for(&session).await;
            self.show(Connection::Idle);
        }
    }

    /// Works for one login until that is over or the app closes. In between
    /// everything may rest, or be made anew.
    async fn work_for(&mut self, session: &Session) {
        let device = &session.login.device_id;
        let mut course = Course::new(self.clock.now());
        loop {
            // Whoever wants everything to rest says so first and then looks
            // at this; here it is the other way round.
            self.at_rest.send_replace(false);
            let stand = self.signals.stand(device);
            if matches!(stand, Stand::Over | Stand::Resting) {
                self.at_rest.send_replace(true);
                if stand == Stand::Over {
                    return;
                }
                self.signals.change(device).await;
                continue;
            }
            match AtWork::begin(session, self).await {
                Ok(mut at_work) => {
                    self.modules.send_replace(Some(at_work.modules().clone()));
                    self.sync_for(&session.login, &mut course, &mut at_work).await;
                    self.modules.send_replace(None);
                    at_work.end().await;
                }
                // The device is logged out, and the account is about to say so.
                Err(_) => self.signals.over(device).await,
            }
        }
    }

    fn show(&self, connection: Connection) {
        self.shown.send_if_modified(|now| {
            let differs = *now != connection;
            *now = connection;
            differs
        });
    }
}
