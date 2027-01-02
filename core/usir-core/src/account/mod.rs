// SPDX-License-Identifier: AGPL-3.0-only

//! [`Account`]: the account on this phone. It keeps the account's data
//! together, says where the account stands ([`State`]), and is the only one
//! that changes that: when a login has succeeded, when a takeover ends, when
//! the user logs out, and when the server does not take this phone any more.
//!
//! A phone has one account at a time. `places` says where its data lies and
//! why the app can be stopped at any moment; `file` says which account it is.
//! `docs/adr/0026-account-on-the-phone.md` has the reasons.
//!
//! What the user does deletes data. What a server says deletes none: its word
//! only ends the login, and the messages stay, to read, until the user
//! decides. There are two exceptions: a phone that was taking an account over
//! which it did not have before, and one on which the user has just deleted
//! the account, when the server's answer to that got lost.

mod before;
mod close;
mod device;
mod enter;
mod file;
mod key;
mod leave;
mod mending;
mod places;
mod repair;
mod standing;
mod takeover;
#[cfg(test)]
mod tests;

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;
use tokio::sync::{Notify, watch};
use usir_security::account_id::{self, AccountKind};
use usir_security::stored_key;
use usir_store::SqlArchive;
use usir_types::archive::codes as archive_codes;
use usir_types::crypto::ReauthCredential;
use usir_types::matrix::{Device, Devices};
use usir_types::server_api::{LoginResult, ServerAddress, Suspension};
use usir_types::{
    Archive, Clock, DeviceId, ErrorKind, MatrixGateway, Result, Rng, SecretStore, ServerApi, ServerTime, Servers,
    Timestamp, UserId, UsirError,
};

use self::close::Closing;
pub use self::device::{KeptLogin, kept_login};
use self::enter::Pass;
use self::file::{AccountFile, Held};
use self::places::{Kind, Place, Places};
pub use self::repair::Losses;
use self::repair::Note;
use crate::disk::blocking;

/// The setting that has the [`LoginIdentity`]. It stays on this phone.
const LOGIN_IDENTITY: &str = "device.login_identity";

/// How long [`Account::open`] waits for whoever has the account open, and how
/// long until it looks again.
const OTHERS_LIMIT: Duration = Duration::from_secs(10);
const LOOK_AGAIN: Duration = Duration::from_millis(200);

/// What an [`Account`] is made of.
#[derive(Clone)]
pub struct Parts {
    /// The app's data directory, which exists.
    pub data_dir: PathBuf,
    /// Where servers are found.
    pub servers: Arc<dyn Servers>,
    /// Where devices come from.
    pub devices: Arc<dyn Devices>,
    /// The phone's secure storage.
    pub secrets: Arc<dyn SecretStore>,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// Random numbers.
    pub rng: Arc<dyn Rng>,
}

/// Where the account stands (C1 `SessionPhase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// There is none.
    SignedOut,
    /// Logged in.
    SignedIn,
    /// Logged in, and another phone has the account until the takeover is
    /// completed.
    TakeoverPending,
    /// Its messages are here to read, and the login is over.
    ReadOnly,
    /// It is here, and its archive cannot be opened.
    ArchiveUnavailable,
}

/// Why the account cannot be used, or not as it was (C1 `SessionReason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The user logged out and kept the messages.
    LoggedOut,
    /// The user has to log in once more, and goes on as the same phone: the
    /// server has everybody do that, or what this phone was logged in with is
    /// damaged, or something of the archive is lost that the login cannot go
    /// on without ([`Account::repair_archive`]).
    LogInAgain,
    /// The server does not know this phone any more.
    DeviceGone,
    /// The same, and most likely the operator of the server has stopped the
    /// account: they had suspended it, as far as this phone has heard, and the
    /// time to appeal was over.
    AccountStopped,
    /// The user has deleted the account from this phone. Also of
    /// [`Phase::SignedOut`], when they learn of that only now, and nothing of
    /// it was to stay.
    AccountDeleted,
    /// The server says that the account is no more: its owner has deleted it
    /// from another phone, or the operator has stopped it.
    AccountGone,
    /// This phone was taking the account over, and that came to nothing.
    TakeoverEnded,
    /// The archive is here, and its key is not.
    #[serde(skip)]
    ArchiveKeyMissing,
    /// The archive is damaged, or `account.json` is.
    #[serde(skip)]
    ArchiveDamaged,
    /// A newer version of the app wrote one of the two.
    #[serde(skip)]
    ArchiveTooNew,
}

impl Reason {
    /// Whether the account is gone for good, as the server says.
    fn is_gone(self) -> bool {
        matches!(self, Self::AccountDeleted | Self::AccountGone)
    }

    /// Whether the operator of the server may have ended the account.
    fn may_be_the_operator(self) -> bool {
        matches!(self, Self::AccountStopped | Self::AccountGone)
    }
}

/// The account as it is now, and what is open of it.
#[derive(Clone)]
pub struct State {
    /// Where it stands.
    pub phase: Phase,
    /// What there is to explain about that.
    pub reason: Option<Reason>,
    /// Which account it is. Also known when its archive cannot be opened,
    /// unless `account.json` itself is damaged.
    pub account: Option<Known>,
    /// Its archive, when it is open.
    pub archive: Option<Arc<SqlArchive>>,
    /// What this phone is logged in with, while it is.
    pub login: Option<Login>,
    /// The phone that is taking the account over from this one right now, in
    /// [`Phase::SignedIn`] only.
    pub new_phone: Option<NewPhone>,
    /// The operator of the server has suspended the account, as far as this
    /// phone has heard, while it is logged in. The user can still read, log
    /// out, delete the account and see to its keys; nothing is sent for them,
    /// also not from phone to phone.
    ///
    /// Without a login nobody knows whether that is still so, and this is
    /// `None`. Where the operator may have ended the account since
    /// ([`Reason::AccountStopped`], [`Reason::AccountGone`]), it is what they
    /// had said before, if this phone has heard of that.
    pub suspension: Option<Suspension>,
    /// When the operator of the server last decided about something that the
    /// user reported, as far as the server has said since the app has started,
    /// or since this phone has logged in. `None` without a login: nobody could
    /// look at what came of it.
    pub report_decided: Option<Timestamp>,
    /// Something of the open archive could not be read: it is damaged, and
    /// [`Online::repair_archive`](crate::Online::repair_archive) saves the
    /// rest. That shows only when somebody asks for what is damaged.
    pub is_damaged: bool,
    /// What the archive has lost since the user last looked
    /// ([`Account::forget_losses`]).
    pub losses: Option<Losses>,
    /// Only while what can still be read of the archive is being saved
    /// ([`Online::repair_archive`](crate::Online::repair_archive)), which has
    /// the account in [`Phase::ArchiveUnavailable`], and while the stores of
    /// the device are mended ([`Account::mend`]), in [`Phase::ReadOnly`]: how
    /// it stood before, without what was open.
    pub before_repair: Option<Arc<Self>>,
}

/// Another phone that has logged in to the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPhone {
    /// The device that it is.
    pub device_id: DeviceId,
    /// The name it gave itself, if any. It proves nothing.
    pub name: Option<String>,
}

/// An account and its server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    /// The server.
    pub server: ServerAddress,
    /// The account.
    pub user_id: UserId,
}

impl Known {
    /// Whether the account is a key identity, as its ID says.
    pub fn is_key_identity(&self) -> bool {
        is_key_identity(&self.user_id)
    }
}

/// Whether the account `user_id` is a key identity, as its ID says.
pub(crate) fn is_key_identity(user_id: &UserId) -> bool {
    account_id::parse(user_id.as_str()).is_ok_and(|id| id.kind == AccountKind::Key)
}

/// A login of this phone: it holds as long as [`State::login`] has it.
#[derive(Clone)]
pub struct Login {
    /// The device that this phone is.
    pub device_id: DeviceId,
    /// That device.
    pub device: Device,
    /// The modules of the account's server, for this device.
    pub server: Arc<dyn ServerApi>,
}

impl Login {
    /// Says what time it is on the account's server.
    pub fn server_time(&self) -> ServerTime {
        let server = Arc::clone(&self.server);
        Arc::new(move || server.server_time())
    }
}

impl State {
    pub(crate) fn signed_out(reason: Option<Reason>) -> Self {
        Self {
            phase: Phase::SignedOut,
            reason,
            account: None,
            archive: None,
            login: None,
            new_phone: None,
            suspension: None,
            report_decided: None,
            is_damaged: false,
            losses: None,
            before_repair: None,
        }
    }

    fn unavailable(account: Option<Known>, reason: Reason) -> Self {
        Self {
            phase: Phase::ArchiveUnavailable,
            reason: Some(reason),
            account,
            archive: None,
            login: None,
            new_phone: None,
            suspension: None,
            report_decided: None,
            is_damaged: false,
            losses: None,
            before_repair: None,
        }
    }

    /// The same account with its login over.
    fn read_only(self, reason: Reason) -> Self {
        Self {
            phase: Phase::ReadOnly,
            reason: Some(reason),
            login: None,
            new_phone: None,
            suspension: self.suspension.filter(|_| reason.may_be_the_operator()),
            report_decided: None,
            ..self
        }
    }

    /// How the account stands for the user, who need not hear what is away
    /// during a repair ([`Self::before_repair`]) until that ends.
    pub fn to_the_user(&self) -> &Self {
        self.before_repair.as_deref().unwrap_or(self)
    }

    /// Whether this phone is logged in as `device`.
    pub(crate) fn is_logged_in_as(&self, device: &DeviceId) -> bool {
        self.login.as_ref().is_some_and(|login| login.device_id == *device)
    }
}

/// How an account logs in (C1 `LoginIdentity`). Only this phone knows: the
/// server keeps no address, but a keyed hash of it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
pub enum LoginIdentity {
    /// With codes sent to an email address.
    Email {
        /// The address.
        address: String,
    },
    /// With codes sent to a phone number.
    Phone {
        /// The number, `+` and the digits.
        number: String,
    },
    /// With a Google account.
    Google {
        /// Its address, if Google gave one.
        email: Option<String>,
    },
    /// With an Apple account.
    Apple {
        /// The address that Apple gave for it, if any.
        email: Option<String>,
    },
    /// With the key of a key identity.
    Key,
}

impl fmt::Debug for LoginIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Email { .. } => "LoginIdentity::Email(<hidden>)",
            Self::Phone { .. } => "LoginIdentity::Phone(<hidden>)",
            Self::Google { .. } => "LoginIdentity::Google(<hidden>)",
            Self::Apple { .. } => "LoginIdentity::Apple(<hidden>)",
            Self::Key => "LoginIdentity::Key",
        })
    }
}

/// See the module documentation. A clone is the same account.
#[derive(Clone)]
pub struct Account {
    inner: Arc<Inner>,
}

struct Inner {
    places: Places,
    servers: Arc<dyn Servers>,
    devices: Arc<dyn Devices>,
    secrets: Arc<dyn SecretStore>,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    /// Where the changes run, and what goes on in the background.
    runtime: Handle,
    /// What is in `account.json`.
    file: Arc<Held>,
    /// Only whoever holds `file` changes it, after the file is written.
    state: watch::Sender<State>,
    /// The phone is back: what waits for its time does not wait any longer.
    awake: Arc<Notify>,
    /// See [`Account::doubts`].
    doubts: watch::Sender<u64>,
    closing: watch::Sender<Closing>,
    /// The client of a login that the state had last ([`Inner::let_go`]).
    let_go_of: Mutex<Option<Weak<dyn MatrixGateway>>>,
    /// When the stores of the device were last mended, by
    /// [`Clock::uptime`].
    mended: Mutex<Option<Duration>>,
}

impl Account {
    /// Opens what is on this phone. Asks no server: whether the login still
    /// counts, the first request shows.
    ///
    /// An archive that cannot be opened is a state, not an error. Fails when
    /// nothing is wrong with the data and it cannot be read right now
    /// (`USIR_ARCHIVE_BUSY`, `USIR_ARCHIVE_STORAGE_FULL`, the phone's secure
    /// storage).
    ///
    /// Waits a while for an account that is open elsewhere: the app before
    /// this one, in the same process, may still have to finish something.
    ///
    /// To be called on the tokio runtime on which everything of the account
    /// is to run.
    pub async fn open(parts: Parts) -> Result<Self> {
        let clock = Arc::clone(&parts.clock);
        let give_up = clock.now().saturating_add(OTHERS_LIMIT);
        loop {
            match Self::try_open(parts.clone()).await {
                Err(e) if e.code == archive_codes::BUSY && clock.now() < give_up => clock.sleep(LOOK_AGAIN).await,
                opened => return opened,
            }
        }
    }

    async fn try_open(parts: Parts) -> Result<Self> {
        let data_dir = parts.data_dir.clone();
        let data_dir = blocking("find the data directory", move || data_dir.canonicalize()).await?;
        let inner = Arc::new(Inner {
            places: Places::new(&parts.data_dir, &parts.secrets, &parts.rng),
            servers: parts.servers,
            devices: parts.devices,
            secrets: parts.secrets,
            clock: parts.clock,
            rng: parts.rng,
            runtime: Handle::current(),
            file: file::held(data_dir),
            state: watch::Sender::new(State::signed_out(None)),
            awake: Arc::default(),
            doubts: watch::Sender::default(),
            closing: watch::Sender::default(),
            let_go_of: Mutex::default(),
            mended: Mutex::default(),
        });
        let mut held = inner.file.try_lock().map_err(|_| {
            let message = "the account is about to change in this process";
            UsirError::new(ErrorKind::Unavailable, archive_codes::BUSY, message)
        })?;
        let state = match inner.places.read().await? {
            Ok(file) => {
                let state = inner.look_at(&file).await?;
                *held = Some(file);
                // When this fails, the next start tries again.
                let _ = inner.forget_key(&mut held).await;
                state
            }
            Err(reason) => {
                *held = None;
                State::unavailable(None, reason)
            }
        };
        inner.state.send_replace(state);
        drop(held);
        inner.sweep_soon();
        inner.hold_takeover(false);
        Ok(Self { inner })
    }

    /// The account as it is now.
    pub fn state(&self) -> State {
        self.inner.state.borrow().clone()
    }

    /// The phone's secure storage.
    pub(crate) fn secrets(&self) -> Arc<dyn SecretStore> {
        self.inner.secrets.clone()
    }

    /// Where random numbers come from.
    pub(crate) fn rng(&self) -> &dyn Rng {
        &*self.inner.rng
    }

    /// How many bytes the stores of this phone's device take: its keys, and
    /// what it knows of its rooms. They go with the login.
    pub(crate) async fn device_bytes(&self) -> Result<u64> {
        self.inner.places.bytes(Kind::Device).await
    }

    /// Follows the account: the state now, and every later one.
    pub fn states(&self) -> watch::Receiver<State> {
        self.inner.state.subscribe()
    }

    /// The app is back in the foreground, or on another network: a takeover
    /// that is under way tells the server at once, since the phone may have
    /// slept for a while.
    pub fn wake(&self) {
        self.inner.awake.notify_waiters();
    }

    /// Tells whether all that was at work for this account has ended, and the
    /// archive that is open now is closed.
    #[cfg(test)]
    pub(crate) fn when_ended(&self) -> impl Fn() -> bool + use<> {
        let inner = Arc::downgrade(&self.inner);
        // Whoever follows the account still has its last state in hand, until
        // they find out that there will be no other.
        let archive = self.state().archive.as_ref().map(Arc::downgrade);
        move || inner.strong_count() == 0 && archive.as_ref().is_none_or(|archive| archive.strong_count() == 0)
    }

    /// How the account logs in; `None` when there is none. When its archive
    /// cannot be opened, this is [`LoginIdentity::Key`] as long as the phone
    /// still has the key of its key identity, and `None` otherwise.
    pub async fn login_identity(&self) -> Result<Option<LoginIdentity>> {
        let State {
            phase,
            account,
            archive,
            ..
        } = self.state();
        if phase == Phase::ArchiveUnavailable {
            let is_its_key = match stored_key::account(&*self.inner.secrets).await {
                Ok(Some(owner)) => account.is_none_or(|known| known.user_id == owner),
                Ok(None) => false,
                // It is here, and logging in with it says what is wrong.
                Err(_) => account.is_none_or(|known| known.is_key_identity()),
            };
            return Ok(is_its_key.then_some(LoginIdentity::Key));
        }
        let Some(archive) = archive else { return Ok(None) };
        let written = archive.setting(LOGIN_IDENTITY).await?;
        let written = written.and_then(|written| serde_json::from_value(written).ok());
        let is_key = || account.is_some_and(|known| known.is_key_identity());
        Ok(written.or_else(|| is_key().then_some(LoginIdentity::Key)))
    }

    /// Whether [`Self::enter`] is open to an account on `server` with
    /// `identity`, as far as that can be told before the login; fails as it
    /// does. `user_id` is the account, where that is known already. To be
    /// asked before something that counts only once is used, such as a code.
    pub fn may_enter(&self, server: &ServerAddress, user_id: Option<&UserId>, identity: &LoginIdentity) -> Result<()> {
        self.inner.state.borrow().may_enter(&server.name, user_id, identity)
    }

    /// Logs this phone in with what `server` gave for it, and makes the
    /// account the one on this phone. `identity` is how the user got it.
    ///
    /// For a phone without an account ([`Phase::SignedOut`]); for one whose
    /// account logs in again ([`Phase::ReadOnly`]), whose messages go on where
    /// they stopped; and with [`LoginIdentity::Key`] for one that lost its
    /// archive ([`Phase::ArchiveUnavailable`]), which is deleted once the new
    /// login is complete. Fails with `InvalidInput` in any other state, and
    /// with [`OTHER_ACCOUNT`](crate::login::codes::OTHER_ACCOUNT) when
    /// `granted` is for another account than the one here: the login token is
    /// not used then, and that account does not hear of it.
    ///
    /// Ends in [`Phase::SignedIn`], or in [`Phase::TakeoverPending`] when
    /// another phone has the account. When all that the server still counts on
    /// are earlier logins of this phone, nobody is there to take over from,
    /// and the takeover is completed here.
    ///
    /// An error changes nothing on this phone. After one of the network it is
    /// not known whether the server took the login token.
    ///
    /// Does nothing about the key of a key identity, which
    /// [`Self::enter_with_key`] keeps as well.
    pub async fn enter(&self, server: &ServerAddress, granted: &LoginResult, identity: &LoginIdentity) -> Result<()> {
        let pass = Pass {
            granted: granted.clone(),
            identity: identity.clone(),
            key: None,
        };
        self.run(Arc::clone(&self.inner).enter(server.clone(), pass)).await?
    }

    /// The account is on this phone now, and every other one is logged out.
    /// Nothing happens when that is so already.
    ///
    /// Fails with `USIR_AUTH_TAKEOVER_NOT_FOUND` when this phone is not
    /// taking an account over, or not any more; the state says what became of
    /// it.
    pub async fn complete_takeover(&self) -> Result<()> {
        self.run(Arc::clone(&self.inner).complete_takeover()).await?
    }

    /// Logs out (C1 `AuthApi::log_out`, which says what `keep_messages` does
    /// in each state). Does not wait for the server.
    ///
    /// An error after the state has changed is about what could not be
    /// deleted yet; that is tried again when this is called once more, and
    /// when the app starts.
    pub async fn log_out(&self, keep_messages: bool) -> Result<()> {
        self.run(Arc::clone(&self.inner).log_out(keep_messages)).await?
    }

    /// Deletes the account on its server, for good, and then ends the login
    /// here as [`Self::log_out`] does, for [`Reason::AccountDeleted`].
    /// `credential` is that of a second verification for
    /// [`ReauthScope::Deactivate`](usir_types::server_api::ReauthScope::Deactivate).
    ///
    /// As long as the server has not said that it is done, the state stays as
    /// it is. When its answer gets lost this asks again, for a few seconds and
    /// each time that it is called: what the credential was used up for shows
    /// then. The phone also remembers what the user wanted. When the server
    /// says within minutes, or as the first thing that the phone hears of it
    /// again, that this login is over ([`Self::refused`]), it has deleted the
    /// account, and the login ends here as if its answer had come, with
    /// [`Reason::AccountDeleted`] in any case.
    ///
    /// Only for a phone that has the account ([`Phase::SignedIn`]), else fails
    /// with `USIR_CLIENT_NO_SESSION`; where it is known that the account has
    /// been deleted, this is [`Self::log_out`]. Fails with
    /// `USIR_AUTH_OWNS_COMMUNITIES`, after which the same credential still
    /// counts, and with `USIR_AUTH_REAUTH_INVALID`. An error after the state
    /// has changed is as one of [`Self::log_out`].
    pub(crate) async fn delete(&self, credential: &ReauthCredential, keep_messages: bool) -> Result<()> {
        let inner = Arc::clone(&self.inner);
        self.run(inner.delete(credential.clone(), keep_messages)).await?
    }

    /// Whether the account has been deleted already: by an earlier
    /// [`Self::delete`] whose outcome nobody knew, which this then asks the
    /// server for. If so, the login ends here as there.
    pub(crate) async fn was_deleted(&self, keep_messages: bool) -> Result<bool> {
        self.run(Arc::clone(&self.inner).was_deleted(keep_messages)).await?
    }

    /// The server has answered a request that this phone sent it as `device`
    /// at `sent_at`, so that login still counts. When that is long after a
    /// [`Self::delete`] whose outcome nobody knew, nothing came of it: what
    /// ends the login later is something else.
    pub(crate) async fn is_served(&self, device: &DeviceId, sent_at: Timestamp) {
        let is_open = match self.inner.file.try_lock() {
            Ok(held) => held.as_ref().is_some_and(|file| file.deletion().is_some()),
            // The account is changing right now. The next answer will do.
            Err(_) => false,
        };
        if is_open {
            let inner = Arc::clone(&self.inner);
            let _ = self.run(inner.login_still_counts(device.clone(), sent_at)).await;
        }
    }

    /// A server refused a request of `device`. When it says that the login is
    /// over ([`UsirError::is_login_over`]), and that login is the one here,
    /// the account can only be read from now on, or it ends as the user wanted
    /// who was just deleting it ([`Self::delete`]). When it says that its
    /// operator has suspended the account, it is asked at once what they say
    /// about that ([`State::suspension`]). Anything else is not for this.
    pub async fn refused(&self, device: &DeviceId, refusal: &UsirError) {
        if refusal.is_suspended() {
            self.is_in_doubt(device);
        }
        if refusal.is_login_over() {
            let inner = Arc::clone(&self.inner);
            let _ = self.run(inner.login_is_over(device.clone(), refusal.clone())).await;
        }
    }

    /// The server says that `phone` is taking the account over from `device`,
    /// or that none is. Nothing happens unless this phone is that device.
    pub(crate) async fn set_new_phone(&self, device: &DeviceId, phone: Option<NewPhone>) {
        let Ok(_held) = self.inner.hold().await else { return };
        self.inner.state.send_if_modified(|now| {
            let is_news = now.phase == Phase::SignedIn && now.is_logged_in_as(device) && now.new_phone != phone;
            if is_news {
                now.new_phone = phone;
            }
            is_news
        });
    }

    /// The server said that the account `user_id` is no more
    /// (`M_USER_DEACTIVATED`). When that is the one here, it can only be read
    /// from now on: for [`Reason::AccountDeleted`] when the user had it deleted
    /// from this phone, and else for [`Reason::AccountGone`].
    pub async fn deleted_at_server(&self, user_id: &UserId) -> Result<()> {
        let inner = Arc::clone(&self.inner);
        self.run(inner.account_is_deleted(user_id.clone())).await?
    }

    /// The account here, when `identity` says that it is this one. An
    /// account at Google or Apple without an address could be another one of
    /// the same person's.
    pub(crate) async fn known_as(&self, identity: &LoginIdentity) -> Result<Option<UserId>> {
        let says_whose = !matches!(
            identity,
            LoginIdentity::Google { email: None } | LoginIdentity::Apple { email: None } | LoginIdentity::Key
        );
        if !says_whose || self.login_identity().await?.as_ref() != Some(identity) {
            return Ok(None);
        }
        Ok(self.state().account.map(|known| known.user_id))
    }

    /// Runs `change` to its end, also when nobody waits for it any more: one
    /// that stopped halfway would leave the state behind the file.
    async fn run<T: Send + 'static>(&self, change: impl Future<Output = T> + Send + 'static) -> Result<T> {
        let change = self.inner.runtime.spawn(change).await;
        change.map_err(|_| UsirError::internal("a change of the account stopped"))
    }
}

impl Inner {
    /// Opens what `file` names.
    async fn look_at(self: &Arc<Self>, file: &AccountFile) -> Result<State> {
        let Some(entry) = &file.account else {
            return Ok(State::signed_out(file.ended));
        };
        let known = Known {
            server: entry.server.clone(),
            user_id: entry.user_id.clone(),
        };
        let place = Place::new(Kind::Archive, &entry.archive);
        // An empty one would open as well, as a new archive.
        if !self.places.is_filled(&place).await? {
            return Ok(State::unavailable(Some(known), Reason::ArchiveDamaged));
        }
        let archive = match self.open_archive(&place).await {
            Ok(archive) => archive,
            Err(e) => {
                let reason = match e.code.as_str() {
                    archive_codes::KEY_MISSING => Reason::ArchiveKeyMissing,
                    archive_codes::UNREADABLE => Reason::ArchiveDamaged,
                    archive_codes::TOO_NEW => Reason::ArchiveTooNew,
                    _ => return Err(e),
                };
                return Ok(State::unavailable(Some(known), reason));
            }
        };
        let note = Note::read(&archive).await;
        let state = State {
            phase: Phase::SignedIn,
            reason: None,
            account: Some(known),
            suspension: standing::last_known(&archive).await,
            report_decided: None,
            archive: Some(archive),
            login: None,
            new_phone: None,
            is_damaged: false,
            losses: note.losses(),
            before_repair: None,
        };
        if let Some(reason) = file.ended {
            return Ok(state.read_only(reason));
        }
        let login = match &entry.device {
            Some(device) if !note.ends(&device.id) => self.open_device(&entry.server, device).await?,
            _ => None,
        };
        // Without its device the account is still here to read. This is not
        // written down: the next start tries again.
        Ok(match login {
            None => state.read_only(Reason::LogInAgain),
            login if file.takeover().is_some() => State {
                phase: Phase::TakeoverPending,
                login,
                ..state
            },
            login => State { login, ..state },
        })
    }

    /// Writes `file` down: from then on it is in effect. On an error the one
    /// before still is.
    async fn commit(&self, held: &mut Option<AccountFile>, file: AccountFile) -> Result<()> {
        self.places.write(&file).await?;
        *held = Some(file);
        Ok(())
    }

    /// Removes in the background what the file does not name.
    fn sweep_soon(self: &Arc<Self>) {
        let inner = Arc::clone(self);
        self.runtime.spawn(async move {
            if let Some(file) = &*inner.file.lock().await {
                // What cannot be removed now stays until the next start.
                let _ = inner.places.sweep(file).await;
            }
        });
    }
}
