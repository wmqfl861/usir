// SPDX-License-Identifier: AGPL-3.0-only

//! [`AuthApi`]: Server information, the five ways to sign up and log in (third-party accounts with the web flow), logging out, deleting the account, the login protection passphrase, and the progress and completion of a takeover.
//!
//! Defined and implemented by WP3（密钥身份的部分由 WP4 提供）, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.
//!
//! # Signing up and logging in
//!
//! With an email address, a phone number, a Google or an Apple account the
//! two are one and the same: whoever has an account on the server gets into
//! it, and whoever has none gets a new one. Only the result says which it
//! was ([`LoginOutcome`]), and the app tells the user, since a new account
//! where they expected their own means another address or another server
//! than last time.
//!
//! 1. [`AuthApi::server_info`] for the server that the user chose, the
//!    official one at first. The other functions take the `server_name` of
//!    its answer as `server`.
//! 2. [`AuthApi::prepare_human_check`] once the user has chosen how, so that
//!    they wait less later.
//! 3. With an email address or a phone number [`AuthApi::send_login_code`]
//!    and [`AuthApi::log_in_with_code`]; with a Google or an Apple account
//!    [`AuthApi::start_service_login`] and
//!    [`AuthApi::log_in_with_service`]; with a key identity as below.
//! 4. From here on the app follows `UsirApp::session_state`. When the account
//!    is in use on another phone, this one takes it over
//!    (`SessionPhase::TakeoverPending`): the user brings the messages over in
//!    one of the ways of [`crate::api::backup`], or goes on without, and the
//!    app calls [`AuthApi::complete_takeover`].
//!
//! One login is under way at a time: starting another one drops the one
//! before. When the app was closed in the middle of step 3,
//! [`AuthApi::login_under_way`] says where the user was.
//!
//! All of this is for a phone without an account (`SessionPhase::SignedOut`),
//! and for one whose account has to log in again
//! (`SessionPhase::ReadOnly`): there the app offers to log in the way the
//! user did before ([`AuthApi::login_identity`]), and the messages on this
//! phone go on where they stopped. To use another account the user first
//! removes this one from the phone ([`AuthApi::log_out`]), after exporting a
//! backup, which the app can then open as a read-only archive.
//!
//! Error codes besides those of every module (`USIR_CLIENT_*`):
//!
//! - `USIR_LOGIN_SERVER_UNSUPPORTED` (`Unsupported`): something answers at
//!   that name, and it is not a server that this app can use.
//! - `USIR_LOGIN_SERVER_MISMATCH` (`Conflict`): the server calls itself by
//!   another name than the one the user chose. The core library goes no
//!   further and does not say which: its operator has made a mistake, or it
//!   wants to pass for another server.
//! - `USIR_LOGIN_ADDRESS_INVALID` (`InvalidInput`): this is not an email
//!   address, or not a phone number with its country code that can get an
//!   SMS (a landline cannot).
//! - `USIR_LOGIN_SERVICE_FAILED` (`Unavailable`): Google or Apple sent the
//!   user back without having logged them in, for example because they
//!   cancelled there. From `UsirApp::open_link`.
//! - `USIR_LOGIN_OTHER_ACCOUNT` (`Conflict`): the login was for another
//!   account than the one that is on this phone, and nothing changed here.
//!   When the user logged in the way they did before, their old account has
//!   been deleted since.
//!
//! The server's codes pass through:
//!
//! - `USIR_AUTH_METHOD_DISABLED` (`Forbidden`): the server does not take this
//!   way of logging in, or takes no new accounts with it.
//! - `USIR_AUTH_INVITE_CODE_REQUIRED` and `USIR_AUTH_INVITE_CODE_INVALID`
//!   (`Forbidden`): a new account needs an invite code; the one given does
//!   not exist, has expired or is used up.
//! - `USIR_AUTH_DELIVERY_LIMIT_EXCEEDED` (`RateLimited`): too many codes to
//!   this address, from this network or on this server; `retry_after_ms`
//!   says when the next one can go. `USIR_AUTH_DELIVERY_FAILED`
//!   (`Unavailable`): the code could not be sent.
//! - `USIR_AUTH_CODE_INVALID` (`InvalidInput`): the code is wrong, and there
//!   are more tries. `USIR_AUTH_CODE_EXPIRED` (`InvalidInput`): it is over 10
//!   minutes old or was wrong five times; the user needs a new one.
//! - `USIR_AUTH_LOGIN_GUARD_REQUIRED` (`Unauthorized`): the code is right,
//!   and the account has a login passphrase. The app asks for it and calls
//!   again with the same code, which is not used up.
//! - `USIR_AUTH_LOGIN_GUARD_INVALID` (`Unauthorized`): the passphrase is
//!   wrong, or cannot be tried again yet: `retry_after_ms` says when. Who
//!   forgot it changes it on a phone that is logged in
//!   ([`AuthApi::set_login_guard`]), or asks the operator of the server.
//! - `USIR_AUTH_OIDC_TOKEN_INVALID` and `USIR_AUTH_OIDC_NONCE_MISMATCH`
//!   (`Unauthorized`): the answer of Google or Apple is not for this login,
//!   or it took longer than 10 minutes. The user starts again.
//! - `M_USER_DEACTIVATED` (`Forbidden`): the account was deleted, or the
//!   operator of the server stopped it. The server does not say which, and
//!   the app names both.
//! - `M_LIMIT_EXCEEDED` (`RateLimited`): too many tries or too many new
//!   accounts from this network.
//!
//! # A damaged archive
//!
//! Storage wears out, and a part of the archive can become unreadable: the
//! messages, keys and settings of the account on this phone. It is encrypted
//! page by page, so that what stands on the others can still be saved. The app
//! offers that ([`AuthApi::repair_archive`]) whenever
//! [`AuthApi::archive_state`] says that the archive is damaged: in place of
//! the pages when it cannot be opened any more
//! (`SessionReason::ArchiveDamaged`), and on top of them when it goes on
//! being used, because only some messages or a search run into the damage.
//! Afterwards it says what was lost ([`ArchiveState::lost`]).
//!
//! # Key identities (WP4)
//!
//! A key identity is an account without an email address or a phone
//! number: a key that this phone makes is the account. Before the user
//! chooses it, the app says, and the user confirms, that
//!
//! - the server keeps nothing that could bring the account back;
//! - without the backup, a lost phone or a deleted app means that the
//!   account and its messages are lost;
//! - we cannot bring them back either.
//!
//! The page for the backup adds what [`NewKey`] says about whoever gets hold
//! of it.
//!
//! Signing up goes: [`AuthApi::create_key_identity`], the backup of the
//! [`NewKey`] it gives, and [`AuthApi::register_key_identity`], which fails
//! until that backup has been checked. When the app was closed in between,
//! [`AuthApi::unregistered_key_identity`] gives the same key again: it
//! waits on this phone until the user goes on with it or drops it. On
//! another phone the user logs in with the backup:
//! [`AuthApi::log_in_with_mnemonic`], or `BackupApi::open_backup` and
//! `BackupFile::log_in` for a key file.
//!
//! Neither registering nor logging in gives a result: the app follows
//! `UsirApp::session_state`, and `SecurityApi::security_state` for the rest.
//!
//! Their error codes besides those of every module (`USIR_CLIENT_*`), those
//! in [`crate::api::security`], and the server's that pass through, such as
//! `USIR_AUTH_METHOD_DISABLED`, `USIR_AUTH_INVITE_CODE_REQUIRED` and
//! `USIR_AUTH_INVITE_CODE_INVALID`:
//!
//! - `USIR_AUTH_KEY_NOT_REGISTERED` (`NotFound`): the words are a mnemonic,
//!   and no account of this server has their key. The app asks the user to
//!   check the server and the words; it never offers to register them, as
//!   the 12 words of a wallet pass for a mnemonic too.
//! - `USIR_AUTH_KEY_SUPERSEDED` (`Unauthorized`): the account has replaced
//!   this key. The app asks for the newer words or key file. It adds that
//!   when the user never replaced it, somebody else did, who has taken the
//!   account over, and that nobody can bring it back.
//! - `USIR_SECURITY_KEY_HISTORY_MISSING` (`NotFound`): the words are those of
//!   a key that has replaced an earlier one, as the server says, and what the
//!   account keeps there does not show it. The phone does not take the
//!   server's word for whose key it is, and logs out again. The app says that
//!   the words are right, that this server has nothing with which the phone
//!   could check the account, and that a key file or a backup file from
//!   after the replacement logs in without that.
//! - `USIR_SECURITY_CLOCK_WRONG` (`Conflict`): this phone's clock is more
//!   than ten minutes away from the server's, which would not take what the
//!   key signs. The app asks the user to have the phone set its time.
//! - `M_USER_DEACTIVATED` (`Forbidden`): as above. The key can never register
//!   again.

use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_core::reauth;
use usir_security::mnemonic::{self, MnemonicError, Typed};
use usir_security::stored_key::StoredKey;
use usir_types::UsirError;
use zeroize::Zeroizing;

use crate::api::security::NewKey;
use crate::api::task::TaskHandle;
use crate::core::Core;
use crate::frb_generated::StreamSink;
use crate::session::{self, report_human_check};

/// A way of signing up and logging in. An account has the one it signed up
/// with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginMethod {
    /// A code sent to an email address.
    Email,
    /// A code sent to a phone number.
    Phone,
    /// A Google account.
    Google,
    /// An Apple account.
    Apple,
    /// A key identity.
    Key,
}

/// A login service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginService {
    /// Google.
    Google,
    /// Apple.
    Apple,
}

/// Where a login code goes.
#[derive(Clone, PartialEq, Eq)]
pub enum CodeAddress {
    /// An email address.
    Email {
        /// The address as the user typed it.
        address: String,
    },
    /// A phone number.
    Phone {
        /// The number with its country code, such as `+8613800138000`.
        /// Spaces, hyphens and brackets do not matter.
        number: String,
    },
}

/// How the account on this phone logs in. This phone remembers it from the
/// login, in its archive only: the server cannot tell, as it keeps no
/// address, only a keyed hash of it.
#[derive(Clone, PartialEq, Eq)]
pub enum LoginIdentity {
    /// With codes sent to this email address.
    Email {
        /// The address.
        address: String,
    },
    /// With codes sent to this phone number.
    Phone {
        /// The number with its country code, such as `+8613800138000`.
        number: String,
    },
    /// With a Google account.
    Google {
        /// Its email address, if Google gave it.
        email: Option<String>,
    },
    /// With an Apple account.
    Apple {
        /// The email address that Apple gave, if any: it can be one that
        /// Apple made up for this app.
        email: Option<String>,
    },
    /// With the key of a key identity.
    Key,
}

/// What a server says about itself, to choose it by and to look up later.
/// The numbers are the operator's settings; `None` where the server does
/// not say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerInfo {
    /// Its name: the one that the user chose, in lower case. The functions
    /// that log in take it as `server`, and the IDs of its accounts end with
    /// it. It is never the server's own word: when that is another name,
    /// there is no answer at all (`USIR_LOGIN_SERVER_MISMATCH`).
    pub server_name: String,
    /// The version of the server's software, to show.
    pub version: String,
    /// The ways to log in, those of [`Self::sign_up_methods`] included. The
    /// app offers no others.
    pub login_methods: Vec<LoginMethod>,
    /// The ways to sign up. One that is only in [`Self::login_methods`] is
    /// for those who have an account already, which the app says.
    pub sign_up_methods: Vec<LoginMethod>,
    /// A new account needs an invite code from the operator.
    pub invite_code_required: bool,
    /// How long it keeps the messages that went through it.
    pub retention: ServerRetention,
    /// How much an account and a community may have on it.
    pub limits: ServerLimits,
    /// Whether it has a relay, which "hide IP" needs, and which helps two
    /// phones that do not reach each other directly.
    pub relay_available: bool,
    /// The largest file that goes through the relay, in bytes.
    pub relay_max_file_bytes: Option<i64>,
    /// What its operator announces, the newest first, for example that the
    /// server will be shut down. The app shows them before the user signs
    /// up, too.
    pub announcements: Vec<Announcement>,
    /// How to reach its operator: for whoever was suspended there, cannot
    /// log in, or disagrees with what the operator did.
    pub contact: OperatorContact,
}

/// How long a server keeps messages, in days. It says nothing about the
/// phones, which keep what they have, nor about the other server in a chat
/// or a community across two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerRetention {
    /// Private messages that went through it.
    pub private_days: Option<u32>,
    /// Chat channels of a new community, unless its owner chooses another
    /// value.
    pub community_days_default: Option<u32>,
    /// The least that the owner of a community can choose.
    pub community_days_min: Option<u32>,
    /// The most that the owner of a community can choose.
    pub community_days_max: Option<u32>,
}

/// How much an account and a community may have on a server. A new key
/// identity may have less for its first days.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerLimits {
    /// Communities that one account may own.
    pub owned_communities: Option<u32>,
    /// Communities that one account may be in, those of other servers
    /// included.
    pub joined_communities: Option<u32>,
    /// Members of one community, its owner included.
    pub members: Option<u32>,
    /// Channels of one community, announcements and group files included.
    pub channels: Option<u32>,
    /// The size of one file that goes through the server, in bytes.
    pub file_bytes: Option<i64>,
}

/// How to reach the operator of a server, as the operator wrote it; both
/// are `None` while they have written nothing. Nobody has checked whose these
/// are, so the app shows them as the operator's words: text to copy, and
/// nothing to tap that opens something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorContact {
    /// An email address, in ASCII.
    pub email: Option<String>,
    /// A web page: an `https://` address, in ASCII.
    pub page: Option<String>,
}

/// An announcement of a server's operator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announcement {
    /// Opaque, stable identifier; stays the same when the operator changes
    /// the announcement.
    pub id: String,
    /// The title, if it has one.
    pub title: Option<String>,
    /// The text: plain, with line breaks, at most 10000 characters. The app
    /// shows it as it is.
    pub body: String,
    /// Its language, a BCP 47 tag, if the operator gave it.
    pub language: Option<String>,
    /// When it was published or last changed, milliseconds since the Unix
    /// epoch.
    pub updated_at_ms: i64,
    /// The user has not seen it as it is now
    /// (`SettingsApi::mark_announcement_read`). Always `false` where the
    /// server is not that of the account on this phone.
    pub unread: bool,
}

/// A code is on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeSent {
    /// For how long it can be used, from now on.
    pub valid_ms: u32,
    /// How long the user has to wait before asking for another one.
    pub resend_after_ms: u32,
}

/// What the user gets a login service's answer with.
#[derive(Clone, PartialEq, Eq)]
pub struct ServicePrompt {
    /// For the system's own component, on phones that have one for this
    /// service: the app hands it this nonce and gets an identity token.
    pub nonce: String,
    /// For all others: the page of the login service. The app opens it in
    /// the browser, and hands the link that comes back to
    /// `UsirApp::open_link`, which answers `LinkTarget::LoginCallback`.
    /// `None` when there is no such page for this service; the app then
    /// asks the user to log in another way.
    pub url: Option<String>,
}

/// A login that is under way ([`AuthApi::login_under_way`]).
#[derive(Clone, PartialEq, Eq)]
pub enum LoginUnderWay {
    /// The user has been sent a code ([`AuthApi::send_login_code`]).
    Code {
        /// `server_name` of the server.
        server: String,
        /// Where the code went.
        to: CodeAddress,
        /// The invite code that the user gave for it, to send another one
        /// with.
        invite_code: Option<String>,
        /// What there is to say about the latest code now.
        sent: CodeSent,
    },
    /// The user is logging in to Google or Apple
    /// ([`AuthApi::start_service_login`]).
    Service {
        /// `server_name` of the server.
        server: String,
        /// Which of the two.
        service: LoginService,
        /// The page of the login service, as in [`ServicePrompt`].
        url: String,
    },
}

/// What logging in ended with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginOutcome {
    /// There was no account, and this is a new one. The app says so.
    NewAccount,
    /// The user got into their account.
    ExistingAccount,
}

/// The login passphrase of an account that logs in with codes. Whoever gets
/// hold of the phone number or the mailbox, for example because the
/// operator gave the number to somebody else, still cannot log in without
/// it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginGuard {
    /// Whether the account can have one: only one that logs in with an email
    /// address or a phone number. The app shows nothing of it to the others.
    pub available: bool,
    /// Whether it has one.
    pub enabled: bool,
    /// When it was set or last changed, milliseconds since the Unix epoch.
    pub set_at_ms: Option<i64>,
    /// How often somebody has given a right code and a wrong passphrase
    /// since the last right one. Above 0 the app warns the user, unless that
    /// was them: somebody reads the codes that are meant for them.
    pub wrong_attempts: u32,
    /// The last of those times, milliseconds since the Unix epoch.
    pub last_wrong_at_ms: Option<i64>,
}

/// The second verification: before something that cannot be taken back, the
/// user shows once more that the account is theirs, the way they log in.
/// The function that starts such an operation gives this object, such as
/// `SecurityApi::remove_device`; once the user is verified, the core
/// library goes on with that operation. Nothing happens when the app drops
/// the object before that.
///
/// The page says what the user is about to confirm; so does the message
/// with the code. Key identities have none of this: their key signs, and
/// the app asks before it calls the function that starts the operation.
#[frb(opaque)]
pub struct Reauth {
    inner: reauth::Reauth,
}

impl Reauth {
    pub(crate) fn new(inner: reauth::Reauth) -> Self {
        Self { inner }
    }

    /// How the user verifies, never [`LoginIdentity::Key`]: with a code to
    /// this address ([`Self::send_code`], [`Self::verify_code`]), or with
    /// this Google or Apple account ([`Self::start_service`],
    /// [`Self::verify_with_service`]).
    #[frb(sync)]
    pub fn identity(&self) -> LoginIdentity {
        self.inner.identity().clone().into()
    }

    /// Sends a code to the address the account logs in with, as
    /// [`AuthApi::send_login_code`] does, with the same errors.
    pub async fn send_code(&self) -> Result<CodeSent, UsirError> {
        Ok(self.inner.send_code().await?.into())
    }

    /// The user typed `code`: verifies it and does what the verification is
    /// for. `login_guard` is the login passphrase once it has been asked for
    /// (`USIR_AUTH_LOGIN_GUARD_REQUIRED`), which only deleting the account
    /// does.
    ///
    /// Fails like [`AuthApi::log_in_with_code`], and with what the operation
    /// itself can fail with. In the latter case the user stays verified for
    /// 10 minutes: called again, this only tries the operation again.
    pub async fn verify_code(&self, code: String, login_guard: Option<String>) -> Result<(), UsirError> {
        let login_guard = login_guard.map(Zeroizing::new);
        let guard = login_guard.as_ref().map(|guard| guard.as_str());
        self.inner.verify_code(&code, guard).await
    }

    /// What the user logs in to the Google or Apple account with, as
    /// [`AuthApi::start_service_login`] gives it.
    pub async fn start_service(&self) -> Result<ServicePrompt, UsirError> {
        Ok(self.inner.start_service().await?.into())
    }

    /// The user logged in to the Google or Apple account: verifies that it is
    /// the one of this account and does what the verification is for.
    /// `id_token` as in [`AuthApi::log_in_with_service`].
    ///
    /// Fails with `USIR_AUTH_REAUTH_WRONG_ACCOUNT` (`Forbidden`) for another
    /// Google or Apple account, after which the user starts again with the
    /// right one, with the other errors of
    /// [`AuthApi::log_in_with_service`], and with what the operation
    /// itself can fail with, as [`Self::verify_code`].
    pub async fn verify_with_service(&self, id_token: Option<String>) -> Result<(), UsirError> {
        let id_token = id_token.map(Zeroizing::new);
        let id_token = id_token.as_ref().map(|token| token.as_str());
        self.inner.verify_with_service(id_token).await
    }
}

/// The word list of the 12 words of a key identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MnemonicLanguage {
    /// English words.
    English,
    /// Simplified Chinese characters, one for each word.
    ChineseSimplified,
}

/// What a text that the user typed amounts to as the 12 words.
#[derive(Clone, PartialEq, Eq)]
pub struct MnemonicCheck {
    /// The words in order, as they were read: separated by any white space,
    /// Chinese ones also without. While the user is typing, the last one may
    /// be the beginning of a word.
    pub words: Vec<MnemonicWord>,
    /// Why the words cannot be used yet; `None` when they can.
    pub problem: Option<MnemonicProblem>,
}

/// A word of a [`MnemonicCheck`].
#[derive(Clone, PartialEq, Eq)]
pub struct MnemonicWord {
    /// The word as it was read, in lower case.
    pub text: String,
    /// Whether it is in the word list of the others. The app marks one that
    /// is not.
    pub known: bool,
}

/// Why a text is not the 12 words of a key identity, the first that
/// applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MnemonicProblem {
    /// There are not 12 of them.
    WordCount,
    /// A word is in neither list, or they come from both.
    UnknownWord,
    /// The words are all in the list, and they do not belong together: one
    /// of them is wrong, or their order is.
    Checksum,
}

/// How whole the archive of the account on this phone is. Without an account
/// there is nothing to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveState {
    /// Some of it cannot be read: [`AuthApi::repair_archive`] saves the rest.
    /// Only what somebody has looked at can show that.
    pub damaged: bool,
    /// What a repair could not save; `None` once the user has seen it
    /// ([`AuthApi::mark_losses_seen`]), and when it has saved everything.
    pub lost: Option<ArchiveLosses>,
}

/// What an archive has lost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveLosses {
    /// Messages that were there and are not any more, as far as anybody can
    /// still tell.
    pub messages: u32,
    /// Settings may be back at what they were at first, such as who is
    /// blocked and how the app tells the user of messages.
    pub settings: bool,
}

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct AuthApi {
    core: Arc<Core>,
}

impl AuthApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    /// What `server` says about itself, for the page on which the user
    /// chooses it. `server` is its name as they typed it, such as
    /// `chat.example.org`: capitals and white space around it do not matter.
    /// The address of a web page is no server name.
    ///
    /// Fails with `USIR_CLIENT_INVALID_INPUT` when this is not a server
    /// name, with `USIR_CLIENT_NETWORK` when nothing answers there, and with
    /// `USIR_LOGIN_SERVER_UNSUPPORTED` and `USIR_LOGIN_SERVER_MISMATCH`.
    pub async fn server_info(&self, server: String) -> Result<ServerInfo, UsirError> {
        Ok(self.core.logins.server_info(&server).await?.into())
    }

    /// Solves a puzzle of `server` ahead of time, with which it keeps
    /// programs from signing up in masses: about a second of computing on a
    /// mid-range phone, more for a key identity or when the operator has
    /// raised it. The app starts it when the user has chosen `method`. The
    /// solution waits in the core library for the function that needs it:
    /// [`Self::send_login_code`], [`Self::log_in_with_service`] or
    /// [`Self::register_key_identity`]. They wait for one that is being
    /// solved, and solve one themselves when there is none, so the app needs
    /// this only for a shorter wait and for the progress.
    ///
    /// The progress counts tries: `total` is how many it takes on average,
    /// and `done` can go past it; `stage` is `human_check`. While a puzzle
    /// for the same `server` and `method` is being solved, or its solution
    /// waits, this gives a handle on that one. Dropping the handle does not
    /// stop it. Fails with `USIR_AUTH_METHOD_DISABLED`.
    pub async fn prepare_human_check(&self, server: String, method: LoginMethod) -> Result<TaskHandle, UsirError> {
        let check = self.core.logins.prepare_human_check(&server, method.into()).await?;
        let (task, reporter) = TaskHandle::start();
        let clock = self.core.clock.clone();
        self.core.runtime.spawn(report_human_check(check, reporter, clock));
        Ok(task)
    }

    /// Sends a code of six digits to an email address or a phone number, to
    /// log in to its account on `server` or to sign up with it. The server
    /// answers the same for every address, so that nobody can ask it who
    /// has an account. `invite_code` where new accounts need one
    /// ([`ServerInfo::invite_code_required`]): the app asks for it together
    /// with the address and says that whoever has an account can leave it
    /// out, because without it a new user would need another code.
    ///
    /// Called again for the same address this sends another code, and those
    /// before it can still be used until they expire. Takes a second or more
    /// unless [`Self::prepare_human_check`] has done its part.
    ///
    /// Fails with `USIR_LOGIN_ADDRESS_INVALID`, `USIR_AUTH_METHOD_DISABLED`,
    /// `USIR_AUTH_INVITE_CODE_INVALID`,
    /// `USIR_AUTH_DELIVERY_LIMIT_EXCEEDED` and `USIR_AUTH_DELIVERY_FAILED`.
    pub async fn send_login_code(
        &self,
        server: String,
        to: CodeAddress,
        invite_code: Option<String>,
    ) -> Result<CodeSent, UsirError> {
        let (to, invite_code) = (to.into(), invite_code.as_deref());
        Ok(self.core.logins.send_code(&server, &to, invite_code).await?.into())
    }

    /// Logs in with the code that [`Self::send_login_code`] sent, or signs
    /// up. `login_guard` is the account's login passphrase, as the user
    /// typed it, once this has failed with `USIR_AUTH_LOGIN_GUARD_REQUIRED`.
    ///
    /// Fails with `USIR_AUTH_CODE_INVALID`, `USIR_AUTH_CODE_EXPIRED`,
    /// `USIR_AUTH_LOGIN_GUARD_REQUIRED` and `USIR_AUTH_LOGIN_GUARD_INVALID`;
    /// for a new account with `USIR_AUTH_METHOD_DISABLED`,
    /// `USIR_AUTH_INVITE_CODE_REQUIRED` and `USIR_AUTH_INVITE_CODE_INVALID`,
    /// after which the user needs another code; with `M_USER_DEACTIVATED`,
    /// `M_LIMIT_EXCEEDED` and `USIR_LOGIN_OTHER_ACCOUNT`; and with
    /// `USIR_CLIENT_INVALID_INPUT` when no code was sent.
    pub async fn log_in_with_code(&self, code: String, login_guard: Option<String>) -> Result<LoginOutcome, UsirError> {
        let login_guard = login_guard.map(Zeroizing::new);
        let guard = login_guard.as_ref().map(|guard| guard.as_str());
        Ok(self.core.logins.log_in_with_code(&code, guard).await?.into())
    }

    /// Starts logging in to `server` with a Google or an Apple account: gives
    /// what the user logs in there with, for which they have 10 minutes.
    /// Fails with `USIR_AUTH_METHOD_DISABLED`.
    pub async fn start_service_login(&self, server: String, service: LoginService) -> Result<ServicePrompt, UsirError> {
        let prompt = self.core.logins.start_service_login(&server, service.into()).await?;
        Ok(prompt.into())
    }

    /// Logs in with the Google or Apple account that the user has logged in
    /// to there, or signs up. `id_token` is the identity token that the
    /// system's component gave; `None` for the answer that came with a link
    /// (`LinkTarget::LoginCallback`). Before that one the app shows which
    /// account it is for, and asks: a link can bring somebody else's.
    /// `invite_code` as in [`Self::send_login_code`].
    ///
    /// Fails with `USIR_AUTH_OIDC_TOKEN_INVALID` and
    /// `USIR_AUTH_OIDC_NONCE_MISMATCH`; for a new account with
    /// `USIR_AUTH_METHOD_DISABLED`, `USIR_AUTH_INVITE_CODE_REQUIRED` and
    /// `USIR_AUTH_INVITE_CODE_INVALID`, after which the app can call it again
    /// with the right code; with `M_USER_DEACTIVATED`, `M_LIMIT_EXCEEDED` and
    /// `USIR_LOGIN_OTHER_ACCOUNT`; and with `USIR_CLIENT_INVALID_INPUT` when
    /// no such login is under way or no answer has come.
    pub async fn log_in_with_service(
        &self,
        id_token: Option<String>,
        invite_code: Option<String>,
    ) -> Result<LoginOutcome, UsirError> {
        let id_token = id_token.map(Zeroizing::new);
        let id_token = id_token.as_ref().map(|token| token.as_str());
        let logins = &self.core.logins;
        Ok(logins
            .log_in_with_service(id_token, invite_code.as_deref())
            .await?
            .into())
    }

    /// The login that is under way, for when the app starts: on a phone with
    /// little memory the system ends it while the user reads the code in
    /// another app, or logs in to Google or Apple in the browser. The app
    /// asks once, before its first page is there, in `SessionPhase::SignedOut`
    /// and `SessionPhase::ReadOnly`, and opens the page where the user was.
    /// From there the login goes on as if the app had never been closed; with
    /// a service, the link that brings the answer may be what has started it.
    ///
    /// `None` when there is none, or it cannot go on: the code has expired,
    /// Google or Apple had answered already, the user has logged out since, or
    /// this phone could not keep it.
    pub async fn login_under_way(&self) -> Option<LoginUnderWay> {
        self.core.logins.under_way().await.map(Into::into)
    }

    /// How the account on this phone logs in, for the user to look up, and
    /// for logging in again; `None` without an account. When the archive
    /// cannot be opened (`SessionPhase::ArchiveUnavailable`), this is
    /// [`LoginIdentity::Key`] as long as the phone still has the key of a
    /// key identity, which is not in the archive, and `None` otherwise.
    pub async fn login_identity(&self) -> Result<Option<LoginIdentity>, UsirError> {
        Ok(self.core.account.login_identity().await?.map(Into::into))
    }

    /// Ends the takeover on the new phone (`SessionPhase::TakeoverPending`):
    /// from now on the account is on this phone, and the old one is logged
    /// out, whether it can be reached or not. The app calls it as soon as
    /// the messages are here, or when the user goes on without them, and
    /// says before that what the old phone still has: nothing more can come
    /// from there afterwards.
    ///
    /// Until then the core library keeps the takeover from timing out as
    /// long as the app is open. When it was closed for 10 minutes, or the
    /// user stopped the login on the old phone, the takeover is over
    /// (`SessionReason::TakeoverEnded`), which this fails with, too:
    /// `USIR_AUTH_TAKEOVER_NOT_FOUND`.
    pub async fn complete_takeover(&self) -> Result<(), UsirError> {
        self.core.account.complete_takeover().await
    }

    /// Logs out. With `keep_messages` they stay on this phone, to read and
    /// to export (`SessionPhase::ReadOnly`), until the user logs in again or
    /// calls this without it; else everything of the account is deleted
    /// from this phone, messages, keys and settings
    /// (`SessionPhase::SignedOut`). The key of a key identity leaves the
    /// phone either way. Only while the messages cannot be opened
    /// (`SessionPhase::ArchiveUnavailable`) does keeping them change
    /// nothing: the key stays as well.
    ///
    /// The app says first what the user could lose: without the 12 words or
    /// the key file a key identity is gone, so it offers to check them now
    /// (`SecurityApi::check_mnemonic_backup`, `SecurityApi::check_key_file`);
    /// without a recovery key and a backup file nobody can read what the
    /// server keeps of a regular account; and private messages that went
    /// from phone to phone are nowhere else. The user of a key identity who
    /// wants a backup file exports it before: with the key gone, a file
    /// written from the messages that stayed can only be read, and never be
    /// imported.
    ///
    /// While a takeover is pending (`SessionPhase::TakeoverPending`), this
    /// gives it up, and the account stays on the old phone. A phone that had
    /// no messages of the account before has none again, whatever
    /// `keep_messages` says; one that had them keeps them with it, and what
    /// has come over (`SessionReason::TakeoverEnded`).
    ///
    /// Also for an account that cannot be used any more, to delete what is
    /// left of it on this phone. Does not wait for the server: when it
    /// cannot be reached, it still lists this phone until the user logs in
    /// somewhere.
    pub async fn log_out(&self, keep_messages: bool) -> Result<(), UsirError> {
        self.core.logins.log_out(keep_messages).await
    }

    /// Deletes the account on its server for good. `keep_messages` is about
    /// this phone, as in [`Self::log_out`]. Before that the app
    ///
    /// - shows the communities that the account owns: they have to be handed
    ///   over or dissolved first;
    /// - says that the account ID can never be used again, by nobody, and
    ///   that messages on other servers and phones stay there;
    /// - for a key identity, which gets `None`, asks for the app lock, or
    ///   for what unlocks the phone, as [`crate::api::security`] says under
    ///   "The app lock": there is no second verification that would stop
    ///   whoever has the unlocked phone in their hands. Then it asks once
    ///   more, since after this it is done.
    ///
    /// Gives the second verification that the user has to pass first, after
    /// which the core library does the rest. That, or this function for a
    /// key identity, fails with `USIR_AUTH_OWNS_COMMUNITIES` (`Conflict`)
    /// while the account owns a community.
    ///
    /// When the server does not answer, it may have deleted the account all
    /// the same. The user can try again, on the same page or from the start:
    /// this then gives `None` for any account that is gone already. The phone
    /// finds out by itself as well, once it reaches the server, and the
    /// session ends as `keep_messages` said
    /// (`SessionReason::AccountDeleted`).
    pub async fn delete_account(&self, keep_messages: bool) -> Result<Option<Reauth>, UsirError> {
        let reauth = self.core.logins.delete_account(keep_messages).await?;
        Ok(reauth.map(Reauth::new))
    }

    /// Writes what the server keeps about the account to the new file `path`,
    /// for the user to have: no operator has to do anything for it, or hears
    /// of it. One JSON object with the sections of `OwnData`
    /// (`contracts/http/client-governance.yaml`), which may be more than this
    /// version knows of. The app says first what is in it, and that the file
    /// is not encrypted. Also for a suspended account.
    ///
    /// Returns at once with the task. That takes a second or two, and minutes
    /// for an account with tens of thousands of messages that the server can
    /// read; only then it has a progress, in bytes of the file, in the stage
    /// `pages`. Nobody knows how many there will be. It breaks off when the
    /// phone falls asleep, and an account can begin only a few times an hour,
    /// so the app keeps the user on the page.
    ///
    /// There is no file when it is cancelled or fails. It ends with
    /// `USIR_CLIENT_UNSUPPORTED` when the server is too old for this: the app
    /// says that the user can ask its operator. With `M_LIMIT_EXCEEDED`
    /// (`RateLimited`) after several within an hour.
    pub async fn export_own_data(&self, path: String) -> Result<TaskHandle, UsirError> {
        Ok(session::export_own_data(&self.core, path.into()))
    }

    /// How whole the archive of the account on this phone is: how it is now
    /// first, then every change.
    pub fn archive_state(&self, sink: StreamSink<ArchiveState>) -> Result<(), UsirError> {
        self.core
            .watch(self.core.account.states(), session::archive_state, sink);
        Ok(())
    }

    /// Saves what can still be read of a damaged archive
    /// ([`ArchiveState::damaged`]): a new one is made of it, and takes its
    /// place. The app says first that
    ///
    /// - what cannot be read now is lost for good;
    /// - nothing else works until it is over, mostly for some seconds;
    /// - the user may have to log in again afterwards
    ///   (`SessionReason::LogInAgain`), when something is lost of what the
    ///   core library itself keeps there. All that was saved goes on then. A
    ///   regular account needs once more what opens its encryption on a new
    ///   phone (`EncryptionState::NotHeld`): without that its private chats
    ///   can only be read.
    ///
    /// Returns at once with the task. It first waits until all that is under
    /// way has stopped. Until it ends, whatever else the app asks for waits or
    /// fails, and nothing comes: the app keeps the page that has started it in
    /// front. `UsirApp::session_state` says nothing of that, only how the
    /// account stands afterwards. The progress, in the stage `pages`, says how
    /// much of the archive it has been through, in a unit that means nothing to
    /// the user.
    ///
    /// When it fails or is cancelled nothing has changed, and the user can
    /// try again. It ends with
    ///
    /// - `USIR_CLIENT_TIMEOUT` (`Unavailable`) when the system suspends the
    ///   app: the user keeps it in front the next time;
    /// - `USIR_ARCHIVE_STORAGE_FULL` (`Conflict`) when the phone has no space
    ///   for the new archive, which takes as much as the messages do now;
    /// - `USIR_ARCHIVE_UNREADABLE` (`Internal`) and `USIR_CLIENT_NOT_FOUND`
    ///   (`NotFound`) when nothing of it can be read, or it is gone: what is
    ///   left is to start over ([`Self::log_out`]).
    pub async fn repair_archive(&self) -> Result<TaskHandle, UsirError> {
        Ok(session::repair_archive(&self.core))
    }

    /// The user has seen what was lost ([`ArchiveState::lost`]).
    pub async fn mark_losses_seen(&self) -> Result<(), UsirError> {
        self.core.account.forget_losses().await
    }

    /// The account's login passphrase, as the server has it now.
    pub async fn login_guard(&self) -> Result<LoginGuard, UsirError> {
        Ok(self.core.logins.login_guard().await?.into())
    }

    /// Sets or changes the login passphrase. With the app lock on, the app
    /// asks for it first: else whoever has the unlocked phone in their hands
    /// could set one that the user does not know. Another phone that is
    /// taking the account over right now is logged out by it, which is how
    /// the user stops a login that is not theirs (`SessionState::new_phone`).
    ///
    /// `None`: it is set. Changing one needs the second verification, but
    /// not the old passphrase, so this is also the way back for whoever
    /// forgot it. Fails with `M_WEAK_PASSWORD` (`InvalidInput`) when it has
    /// fewer than 8 characters or fewer than three different ones, or is one
    /// that everybody tries first, such as `12345678` or the account's own
    /// address; and with `M_FORBIDDEN` for an account that cannot have one.
    pub async fn set_login_guard(&self, passphrase: String) -> Result<Option<Reauth>, UsirError> {
        let passphrase = Zeroizing::new(passphrase);
        Ok(self.core.logins.set_login_guard(passphrase).await?.map(Reauth::new))
    }

    /// Takes the login passphrase away, after the second verification;
    /// `None` when there was none.
    pub async fn remove_login_guard(&self) -> Result<Option<Reauth>, UsirError> {
        Ok(self.core.logins.remove_login_guard().await?.map(Reauth::new))
    }
}

// Key identities (WP4).
impl AuthApi {
    /// Reads `text` as 12 words, on every change of the field they are typed
    /// or pasted into. Asks no server: whether an account has them only
    /// logging in shows.
    #[frb(sync)]
    pub fn check_mnemonic(&self, text: String) -> MnemonicCheck {
        let typed = Typed::new(&Zeroizing::new(text));
        let word = |word: &String| MnemonicWord {
            text: word.clone(),
            known: typed.is_known(word),
        };
        MnemonicCheck {
            words: typed.words.iter().map(word).collect(),
            problem: typed.problem.map(|problem| match problem {
                MnemonicError::WrongWordCount => MnemonicProblem::WordCount,
                MnemonicError::UnknownWord => MnemonicProblem::UnknownWord,
                MnemonicError::BadChecksum => MnemonicProblem::Checksum,
            }),
        }
    }

    /// The words of the lists that begin with `prefix`, to complete a word
    /// that is being typed: at most eight, in the order of the list, none
    /// for an empty `prefix`. Four letters are enough to tell the English
    /// words apart.
    #[frb(sync)]
    pub fn complete_mnemonic_word(&self, prefix: String) -> Vec<String> {
        let words = mnemonic::complete(&Zeroizing::new(prefix));
        words.into_iter().map(str::to_owned).collect()
    }

    /// Makes a key identity on this phone for a new account on `server`: the
    /// name of the server that the user chose or typed, as `server_info`
    /// found it to be right. What the key signs is for the server of this
    /// name, so it must not be a name that only the server itself claims:
    /// that server could use the signature to log in on another one.
    ///
    /// Nothing is sent yet: the user first makes a backup of the key. Fails with
    /// `USIR_SECURITY_KEY_IDENTITY_EXISTS` while one waits
    /// ([`Self::unregistered_key_identity`]), and with
    /// `USIR_CLIENT_INVALID_INPUT` when `server` is not a server name in
    /// lower case or an account is logged in.
    pub async fn create_key_identity(&self, server: String, language: MnemonicLanguage) -> Result<NewKey, UsirError> {
        let key = self.core.account.create_key(&server, language.into()).await?;
        Ok(NewKey::of(&key, &self.core.key_backup))
    }

    /// The key identity that waits on this phone, after the app was closed;
    /// `None` when there is none, or an account is here. As a rule this
    /// phone made it and has not registered it. It can also be one whose
    /// account the server has ([`NewKey::registered`]): the login was cut
    /// off, or the account stayed on the user's other phone
    /// (`SessionReason::TakeoverEnded`). The app asks on its first page
    /// whether the user wants to go on with it.
    ///
    /// Fails with `USIR_SECURITY_KEY_IDENTITY_UNREADABLE` when the phone's
    /// secure storage holds a key that cannot be read. Nobody can use that
    /// one any more, and the app offers to drop it
    /// ([`Self::discard_key_identity`]): whoever has a backup of it logs in
    /// with that.
    pub async fn unregistered_key_identity(&self) -> Result<Option<NewKey>, UsirError> {
        let waiting = self.core.account.waiting_key().await?;
        Ok(waiting.map(|key| NewKey::of(&key, &self.core.key_backup)))
    }

    /// Drops the key identity that waits on this phone, or one that cannot
    /// be read. The app asks first: the words the user wrote down are
    /// worthless when the account was never registered, and they are all
    /// that is left of it when it was ([`NewKey::registered`]). Does nothing
    /// when there is none. Fails with `USIR_SECURITY_KEY_IDENTITY_NEWER` for the
    /// key of a newer version of the app, and with
    /// `USIR_SECURITY_KEY_IDENTITY_IN_USE` (`Conflict`) for the one of the
    /// account that is logged in.
    pub async fn discard_key_identity(&self) -> Result<(), UsirError> {
        self.core.account.discard_key().await
    }

    /// Registers the key identity that waits on this phone and logs in to
    /// it; only logs in when the server has the account already
    /// ([`NewKey::registered`]), which takes neither a puzzle nor an invite
    /// code. `invite_code` for a server that asks for one (`server_info`).
    /// Takes seconds, as the core library first solves the server's puzzle
    /// against mass registration; `prepare_human_check` can do that ahead of
    /// time.
    ///
    /// Can be called again after an error: when the server had registered
    /// the account before its answer was lost, this logs in to it. Fails
    /// with `USIR_SECURITY_BACKUP_UNCHECKED` until a backup of the key has
    /// been checked ([`NewKey::backed_up`]), and with
    /// `USIR_SECURITY_NO_KEY_IDENTITY` when none waits.
    pub async fn register_key_identity(&self, invite_code: Option<String>) -> Result<(), UsirError> {
        self.core.logins.register_key(invite_code.as_deref()).await
    }

    /// Logs in again to the key identity of this phone with the key that is
    /// still here, so that nobody has to look for their 12 words, or loses
    /// the account because this key is all they have of it. Only
    ///
    /// - when the user just has to log in once more
    ///   (`SessionReason::LogInAgain`): the messages are here and go on;
    /// - when nobody can read the archive any more
    ///   (`SessionReason::ArchiveDamaged`,
    ///   `SessionReason::ArchiveKeyMissing`): what is left of it is deleted
    ///   once the server has let the phone in, and the messages can be
    ///   brought back as on a new phone. The server may still count on the
    ///   phone as it was before; the login then ends in
    ///   `SessionPhase::TakeoverPending`, and that phone is this one.
    ///
    /// A phone that lost the account in another way does not get it back
    /// without the backup: fails with `USIR_SECURITY_NO_KEY_IDENTITY` then,
    /// and when the key is not here. Fails with `USIR_AUTH_KEY_SUPERSEDED`
    /// when the account has replaced this key; and with
    /// `USIR_SECURITY_KEY_IDENTITY_UNREADABLE` when what damaged the rest
    /// damaged the key as well: the app asks the user, calls
    /// [`Self::discard_key_identity`], and they log in with the backup. An
    /// error changes nothing on this phone.
    pub async fn log_in_again_with_key(&self) -> Result<(), UsirError> {
        self.core.logins.log_in_again_with_key().await
    }

    /// Logs in to a key identity on `server`, as with
    /// [`Self::create_key_identity`], with its 12 words, as the user typed
    /// them, in either language. This never registers an account. An account
    /// that is in use on another phone is taken over from it.
    ///
    /// The words of a key that has replaced an earlier one do not say whose
    /// they are. The server does, and the phone checks it with what the
    /// account keeps there. On a phone that still has the earlier key, they
    /// take its place.
    ///
    /// Then the core library fetches the account's keys on its own
    /// (`SecurityApi::security_state`), and the app offers what brings back
    /// the messages: the old phone, a backup file, or
    /// `BackupApi::restore_from_server`.
    ///
    /// Fails with `USIR_SECURITY_MNEMONIC_WORD_COUNT`,
    /// `USIR_SECURITY_MNEMONIC_UNKNOWN_WORD` or
    /// `USIR_SECURITY_MNEMONIC_CHECKSUM` when the text is not 12 words, with
    /// `USIR_AUTH_KEY_NOT_REGISTERED` when the server has no such account,
    /// with `USIR_AUTH_KEY_SUPERSEDED` when the account has replaced this
    /// key, with `USIR_SECURITY_KEY_HISTORY_MISSING` when nothing shows whose
    /// key it is, with `USIR_SECURITY_KEY_IDENTITY_NEWER` when only a newer
    /// version of the app can read that, with `USIR_LOGIN_OTHER_ACCOUNT` when
    /// the messages on this phone are of another account, and with
    /// `USIR_SECURITY_KEY_IDENTITY_EXISTS` while one that is not registered,
    /// or that of another account, waits on this phone
    /// ([`Self::unregistered_key_identity`]).
    pub async fn log_in_with_mnemonic(&self, server: String, mnemonic: String) -> Result<(), UsirError> {
        let key = StoredKey::from_mnemonic(&Zeroizing::new(mnemonic), &server)?;
        self.core.logins.log_in_with_key(key).await
    }
}
