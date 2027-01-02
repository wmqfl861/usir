// SPDX-License-Identifier: AGPL-3.0-only

//! [`Online`]: what goes on for the account on this phone while the app is
//! open. It syncs for whoever is logged in, gets the connection back when
//! that breaks, pauses while the app is in the background or the phone has
//! no network, and says how it stands ([`Connection`]). On the way it notices
//! when another phone is taking the account over, and when the operator of
//! the server has suspended it. Before a system suspends the app everything
//! comes to rest ([`Online::rest_in_background`]).
//!
//! For each login it makes the modules that work for it ([`Modules`]): who
//! the account is, the direct chats, the communities and the messages in
//! their channels. They get what the syncs bring.
//!
//! `docs/adr/0028-sync-loop.md` has the reasons.

mod announced;
mod backups;
mod channels;
mod communities;
mod contacts;
mod decisions;
mod devices;
mod importing;
mod key_backup;
mod modules;
mod moving;
mod new_phone;
mod notices;
mod own_data;
mod own_server;
mod pace;
mod present;
mod profile;
mod quiet;
mod repairing;
mod replacement;
mod reset;
mod rest;
mod restoring;
mod security;
mod set_up;
mod settings;
mod signals;
mod standing;
mod storage;
mod syncing;
#[cfg(test)]
mod tests;
mod unstored;
mod verifying;

use std::sync::{Arc, OnceLock};

use tokio::runtime::Handle;
use tokio::sync::{Mutex, watch};
use tokio::task::JoinSet;
use usir_security::provider::DeviceIdentity;
use usir_store::SqlArchive;
use usir_types::{Clock, Rng};

use self::announced::Told;
pub use self::announced::{Announced, Announcement};
pub use self::backups::ForBackup;
pub use self::communities::{Communities, InUse, Updates};
pub use self::contacts::{ContactsListed, ContactsWords};
pub use self::devices::AccountDevice;
pub use self::importing::ForImport;
use self::modules::AtWork;
pub use self::modules::Modules;
pub use self::notices::Place;
pub use self::own_data::OwnDataCopy;
pub use self::own_server::OwnServer;
use self::pace::Rounds;
pub use self::present::{Kept, Present, changes_only, together};
pub use self::profile::OwnProfile;
pub use self::quiet::{Quiet, QuietRooms};
pub use self::replacement::KeyReplacing;
use self::rest::{Resting, Writing};
pub use self::restoring::RoomKeys;
use self::security::Found;
pub use self::security::{Encryption, Security};
pub use self::settings::{AccountSetting, AccountSettings, NotificationContent, Settings};
use self::signals::{Session, Signals, Stand};
pub use self::storage::{ConversationUse, MakingRoom, StorageUse};
use self::syncing::Course;
use crate::account::Account;
use crate::host::Host;
use crate::key_backup::KeyBackup;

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
    /// The same, because the certificate of the server is not good at the time
    /// that this phone has
    /// ([`CERTIFICATE_DATE`](usir_types::error::codes::CERTIFICATE_DATE)).
    WrongDate,
    /// The phone has too little space left for what comes
    /// ([`STORAGE_FULL`](usir_types::archive::codes::STORAGE_FULL)). This goes
    /// on by itself once it has more.
    StorageFull,
}

/// See the module documentation. Dropping it ends it, in the background: a
/// sync whose answer has come is still taken in. What the modules have not
/// stored by then comes again when the app is opened the next time.
pub struct Online {
    connection: watch::Receiver<Connection>,
    account: Account,
    host: Host,
    modules: watch::Receiver<Option<Modules>>,
    found: watch::Receiver<Found>,
    forgotten: watch::Receiver<u64>,
    resting: Arc<Resting>,
    /// Held by whoever writes down what the user has seen.
    marking: Mutex<()>,
    /// Waits, on an old phone, for the new one to have the account.
    handover: std::sync::Mutex<JoinSet<()>>,
    /// Knows what it has asked the user about their backup of a new key.
    new_key_backup: OnceLock<KeyBackup>,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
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
        let (says, found) = watch::channel(None);
        let (forgets, forgotten) = watch::channel(0);
        let (resting, at_rest) = Resting::new();
        let open = watch::Sender::new(true);
        let work = Work {
            account: account.clone(),
            host: host.clone(),
            signals: Signals::new(account, host, &open, &resting),
            clock: clock.clone(),
            rng: rng.clone(),
            shown,
            modules: at_work,
            found: says,
            forgotten: forgets,
            at_rest,
            writing: resting.writing(),
        };
        Handle::current().spawn(work.run());
        Self {
            connection,
            account: account.clone(),
            host: host.clone(),
            modules,
            found,
            forgotten,
            resting: Arc::new(resting),
            marking: Mutex::default(),
            handover: std::sync::Mutex::default(),
            new_key_backup: OnceLock::new(),
            clock,
            rng,
            open,
        }
    }

    /// Ends it as dropping it does, although others still have it, and waits
    /// until it has ended: nothing asks the server or writes anything for it
    /// any more.
    pub async fn close(&self) {
        self.open.send_replace(false);
        // It goes with the last of the work.
        let mut connection = self.connection.clone();
        while connection.changed().await.is_ok() {}
        // Whoever has had everything rest hears of it as well. What they are
        // just writing is written first.
        drop(self.resting.writing().lock().await);
    }

    /// Follows how it stands: now, and every change.
    pub fn connection(&self) -> watch::Receiver<Connection> {
        self.connection.clone()
    }

    fn signals(&self) -> Signals {
        Signals::new(&self.account, &self.host, &self.open, &self.resting)
    }

    /// Who the account of `session` is, for something during which the
    /// modules end, and theirs with them.
    fn identity_of(&self, session: &Session) -> Arc<DeviceIdentity> {
        let device = session.login.device.clone();
        Arc::new(DeviceIdentity::new(
            device.matrix,
            device.crypto,
            self.account.secrets(),
            session.archive.clone(),
            self.clock.clone(),
            self.rng.clone(),
        ))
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
    /// How safe the account is.
    found: watch::Sender<Found>,
    /// How many times what notifications told of was forgotten.
    forgotten: watch::Sender<u64>,
    /// Why nothing of this is going on, when that is so.
    at_rest: watch::Sender<Option<Stand>>,
    writing: Writing,
}

impl Work {
    /// Goes from one login to the next until the app closes. Each is over
    /// before the next begins.
    async fn run(mut self) {
        while let Some(session) = self.signals.login().await {
            self.work_for(&session).await;
            // What it does not have by now it does not get any more.
            if !self.account.state().is_logged_in_as(&session.login.device_id) {
                let told = self.told(&session.archive);
                told.forget(told.now().await).await;
            }
            self.show(Connection::Idle);
        }
    }

    /// Works for one login until that is over or the app closes. In between
    /// everything may rest, or be made anew.
    async fn work_for(&mut self, session: &Session) {
        let device = &session.login.device_id;
        let mut course = Course::new(session, self.told(&session.archive));
        loop {
            // Whoever wants everything to rest says so first and then looks
            // at this; here it is the other way round.
            self.at_rest.send_replace(None);
            let stand = self.signals.stand(device);
            if matches!(stand, Stand::Over | Stand::Suspended | Stand::Resting) {
                // Others write as well: what a backup brings, for one.
                let _paused = match stand {
                    Stand::Suspended => {
                        let writing = self.writing.clone().lock_owned().await;
                        Some((session.archive.pause().await.ok(), writing))
                    }
                    _ => None,
                };
                self.at_rest.send_replace(Some(stand));
                match stand {
                    Stand::Over => return,
                    // What comes in while everything rests can change any of it.
                    Stand::Resting => course.rounds = Rounds::default(),
                    _ => {}
                }
                while self.signals.stand(device) == stand {
                    self.signals.change(device).await;
                }
                continue;
            }
            match AtWork::begin(session, self, &course).await {
                Ok(mut at_work) => {
                    self.modules.send_replace(Some(at_work.modules().clone()));
                    self.sync_for(&session.login, &mut course, &mut at_work).await;
                    self.modules.send_replace(None);
                    course.unread = if at_work.chats_are_unread() {
                        course.unread + 1
                    } else {
                        0
                    };
                    // Neither the next login nor another phone could ask what
                    // has become of a message. This login can, once the app is
                    // open again.
                    let _stopped = match self.signals.stand(device) {
                        Stand::Over | Stand::Resting if self.signals.is_open() => at_work.stop_sending().await,
                        _ => None,
                    };
                    at_work.end().await;
                }
                // The device is logged out, and the account is about to say so.
                Err(_) => self.signals.over(device).await,
            }
        }
    }

    /// What notifications told of beside `archive`.
    fn told(&self, archive: &SqlArchive) -> Told {
        Told::beside(archive.dir(), &self.forgotten)
    }

    fn show(&self, connection: Connection) {
        self.shown.send_if_modified(|now| {
            let differs = *now != connection;
            *now = connection;
            differs
        });
    }
}
