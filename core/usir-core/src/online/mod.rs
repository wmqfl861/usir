// SPDX-License-Identifier: AGPL-3.0-only

//! [`Online`]: keeps the account on this phone in touch with its server while
//! the app is open. It syncs for whoever is logged in, gets the connection
//! back when that breaks, rests while the app is in the background or the
//! phone has no network, and says how it stands ([`Connection`]). On the way
//! it notices when another phone is taking the account over.
//!
//! `docs/adr/0028-sync-loop.md` has the reasons.

mod new_phone;
mod signals;
mod syncing;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use tokio::runtime::Handle;
use tokio::sync::watch;
use usir_types::{Clock, Rng};

use self::signals::Signals;
use crate::account::Account;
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
        let open = watch::Sender::new(true);
        let work = Work {
            account: account.clone(),
            signals: Signals::new(account, host, &open),
            clock,
            rng,
            shown,
        };
        Handle::current().spawn(work.run());
        Self { connection, open }
    }

    /// Follows how it stands: now, and every change.
    pub fn connection(&self) -> watch::Receiver<Connection> {
        self.connection.clone()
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
    signals: Signals,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    shown: watch::Sender<Connection>,
}

impl Work {
    /// Goes from one login to the next until the app closes. Each is over
    /// before the next begins.
    async fn run(mut self) {
        while let Some(login) = self.signals.login().await {
            self.sync_for(&login).await;
            self.show(Connection::Idle);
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
