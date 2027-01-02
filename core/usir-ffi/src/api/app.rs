// SPDX-License-Identifier: AGPL-3.0-only

//! The entry object of C1. The app opens one [`UsirApp`] at start and gets
//! every other interface object from it.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_community::view::CommunityRef;
use usir_core::login::ServiceAnswer;
use usir_security::links::Site;
use usir_security::links::entry::{Entry, LinkKind as Kind, Step};
use usir_types::{MediaUri, RoomId, UsirError};

use crate::api::auth::AuthApi;
use crate::api::backup::BackupApi;
use crate::api::chats::ChatsApi;
use crate::api::communities::CommunitiesApi;
use crate::api::diagnostics::DiagnosticsApi;
use crate::api::directory::DirectoryApi;
use crate::api::push::PushApi;
use crate::api::reports::{ReportReason, ReportsApi};
use crate::api::security::{ContactRef, SecurityApi};
use crate::api::settings::SettingsApi;
use crate::api::updates::{InstalledApp, UpdatesApi};
use crate::core::Core;
use crate::frb_generated::StreamSink;
use crate::pictures::{Small, small};
use crate::{contacts, session};

/// How the app was built and how it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppConfig {
    /// The app's version, as shown to users.
    pub app_version: String,
    /// The language of the phone as far as the app speaks it, a BCP 47 tag:
    /// `zh-Hans` or `en`. The app is in this one unless the user has chosen
    /// another (`Settings::language`).
    pub locale: String,
}

/// What the platform gives the core library when it opens: the file paths,
/// and whether the app is in the foreground and on which network. Changes
/// come later through [`UsirApp::set_foreground`] and
/// [`UsirApp::set_network`]. The secure hardware is the native
/// `SecretStore` of C2, not part of this.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostServices {
    /// The app's private data directory: the archive and the SDK's stores.
    pub data_dir: String,
    /// The cache directory, which the system may clear.
    pub cache_dir: String,
    /// Whether the app opens in the foreground.
    pub foreground: bool,
    /// The network when the app opens.
    pub network: NetworkKind,
}

/// The kind of network the device uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkKind {
    /// No network.
    None,
    /// Wi-Fi or Ethernet.
    Wifi,
    /// Mobile data.
    Cellular,
    /// Connected, kind not known.
    Unknown,
}

/// Where the account stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionPhase {
    /// No account on this device.
    SignedOut,
    /// Logged in and usable.
    SignedIn,
    /// Logged in on this device, waiting for the takeover from the old one.
    TakeoverPending,
    /// The account is readable but cannot send, for example after it was
    /// logged in on another device. Nothing else of the account works either,
    /// unless the operator suspended it: then its login goes on
    /// ([`SessionReason::AccountSuspended`]).
    ReadOnly,
    /// There is an account on this device, and its archive cannot be opened;
    /// [`SessionState::reason`] says why. Nothing else works. The app shows
    /// that instead of the pages. When it is damaged, the app first offers to
    /// save what can still be read (`AuthApi::repair_archive`).
    ///
    /// Where nothing else helps it offers to start over, which deletes what is
    /// left (`AuthApi::log_out`). That deletes the key of a key identity, too,
    /// which is not in the archive and may be all the user has of the account:
    /// where it is still here (`AuthApi::login_identity`), the app offers to
    /// go on with it before that (`AuthApi::log_in_again_with_key`).
    ArchiveUnavailable,
}

/// Why the account cannot be used on this phone, or not as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionReason {
    /// The user logged out here and kept the messages.
    /// [`SessionPhase::ReadOnly`].
    LoggedOut,
    /// The user has to log in once more: the operator of the server made
    /// every phone do that, for example after a break-in, or what this phone
    /// was logged in with is damaged or was lost in a repair of the archive
    /// (`AuthApi::repair_archive`), though its messages are here. The app
    /// names all of these. It asks the user to log in the way they did before
    /// (`AuthApi::login_identity`), and not to delete the app: the messages
    /// stay here and go on afterwards. [`SessionPhase::ReadOnly`].
    LogInAgain,
    /// The server does not know this phone any more. It does not say why:
    /// another phone took the account over, which is the usual reason, or
    /// somebody removed this phone, replaced the key on another one or
    /// deleted the account, or the operator of the server stopped it. The app
    /// names all of these. The user can log in again.
    /// [`SessionPhase::ReadOnly`].
    DeviceGone,
    /// The server does not know this phone any more, and most likely because
    /// its operator stopped the account for good: they had suspended it
    /// ([`Self::AccountSuspended`]), and the time to appeal was over when the
    /// phone heard of this. The app says so, as something that is likely:
    /// the account may be on another phone after all, and logging in again
    /// shows which it is. [`SessionPhase::ReadOnly`].
    AccountStopped,
    /// The server said, when the user logged in again, that the account is no
    /// more. It does not say why: the user deleted it on another phone, or
    /// the operator of the server stopped it. The app names both.
    /// [`SessionPhase::ReadOnly`].
    AccountGone,
    /// The user deleted the account on this phone. [`SessionPhase::ReadOnly`].
    ///
    /// The app also gets this when the server's answer to
    /// `AuthApi::delete_account` got lost and the phone finds out later that
    /// it has worked. Then it can be [`SessionPhase::SignedOut`], too, when
    /// the user wanted no messages to stay here: until the next login.
    AccountDeleted,
    /// The operator of the server suspended the account:
    /// [`SessionState::suspension`]. It still gets messages, and can send
    /// nothing and join nothing. The app says how to appeal, for how long that
    /// is possible, and not to delete the account meanwhile. Logging in again
    /// does not help. [`SessionPhase::ReadOnly`].
    ///
    /// Unlike with all others the login goes on: the phone stays in touch
    /// with the server, and hears within a few minutes when the suspension is
    /// over. The user can log out, move to another phone, export a backup,
    /// see to the phones and to how they log in, replace the key of a key
    /// identity, delete the account, leave communities and private chats,
    /// block others, and take their messages back. Whatever reaches others
    /// fails with `M_USER_SUSPENDED`, and what waited to be sent goes by
    /// itself once the suspension is over. Setting up the encryption of a key
    /// identity again (`SecurityApi::reset_identity`) would stop half-way,
    /// because the server refuses its last step: the app does not offer that
    /// meanwhile, and it fails as well.
    AccountSuspended,
    /// The takeover ended before it was completed, because the app was
    /// closed for too long, or the user stopped the login on the old phone or
    /// gave it up here (`AuthApi::log_out`). The account still is on the old
    /// phone. Until the next login.
    ///
    /// A phone that had no messages of the account has none again: what had
    /// come over is deleted, [`SessionPhase::SignedOut`]. One that had them,
    /// where the user was logging in again, keeps them together with what
    /// had come over: [`SessionPhase::ReadOnly`].
    TakeoverEnded,
    /// The key of the archive is gone from this phone's secure storage, as
    /// after the system brought the app's files to another phone. Nobody
    /// can read the archive any more. [`SessionPhase::ArchiveUnavailable`].
    ArchiveKeyMissing,
    /// The archive is damaged. [`SessionPhase::ArchiveUnavailable`].
    ArchiveDamaged,
    /// A newer version of the app wrote the archive: the user updates it, and
    /// nothing is deleted. [`SessionPhase::ArchiveUnavailable`].
    ArchiveTooNew,
}

/// What the operator of the server says about an account that they suspended
/// ([`SessionReason::AccountSuspended`]).
#[derive(Clone, PartialEq, Eq)]
pub struct AccountSuspension {
    /// Since when, milliseconds since the Unix epoch.
    pub since_ms: i64,
    /// Until when the user can appeal, milliseconds since the Unix epoch.
    /// Until then the operator cannot delete the account.
    pub appeal_until_ms: i64,
    /// Which rule the account broke, as the operator says; `None` when they
    /// named none.
    pub reason: Option<ReportReason>,
    /// What the operator wrote to the user; `None` when they wrote nothing.
    /// Plain text with line breaks, of at most 1000 characters. The app says
    /// that these are the operator's words and not its own, and makes no
    /// links of what is in there.
    pub message: Option<String>,
}

// By hand, so that no log shows the message.
impl fmt::Debug for AccountSuspension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountSuspension").finish_non_exhaustive()
    }
}

/// Another phone of the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPhone {
    /// Its identifier, which it shows as well (`MigrationQrCode::device_id`)
    /// and with which `SecurityApi::remove_device` logs it out.
    pub device_id: String,
    /// The name it gave itself, such as its model, if any. It proves
    /// nothing.
    pub name: Option<String>,
}

/// The session as the app shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionState {
    /// Where the account stands.
    pub phase: SessionPhase,
    /// The account, once logged in.
    pub user_id: Option<String>,
    /// What the app explains to the user about [`Self::phase`]; `None` while
    /// there is nothing to explain.
    pub reason: Option<SessionReason>,
    /// What the operator of the server says about the suspension: always with
    /// [`SessionReason::AccountSuspended`], where they can still change their
    /// words. With [`SessionReason::AccountStopped`], and as far as this phone
    /// knew of a suspension with [`SessionReason::AccountGone`], what they had
    /// said last. Never with anything else.
    pub suspension: Option<AccountSuspension>,
    /// The phone that is taking the account over from this one right now,
    /// only while this one is logged in: with [`SessionPhase::SignedIn`], and
    /// while the account is suspended. The app says on every page that
    /// another phone is logging in. If that is the user, they go on there
    /// and scan its QR code here; if not, they stop it here: with a login
    /// passphrase (`AuthApi::set_login_guard`), a new key
    /// (`SecurityApi::prepare_key_replacement`), or by logging the phone out
    /// (`SecurityApi::remove_device`).
    pub new_phone: Option<NewPhone>,
}

/// Whether this phone reaches the account's server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    /// It need not: there is no account on this phone, or its login has
    /// ended.
    Idle,
    /// It is at it: at the start, when the app comes back, or on another
    /// network. What came in meanwhile is not all here yet.
    Connecting,
    /// Connected, and everything up to now is here.
    Connected,
    /// The phone has no network.
    NoNetwork,
    /// The phone has a network, and the server does not answer. The core
    /// library keeps trying.
    ServerUnreachable,
    /// The same, because the certificate of the server is not good at the time
    /// that this phone has: the date of the phone is wrong, or the certificate
    /// has expired. Other calls fail with `USIR_CLIENT_CERTIFICATE_DATE` then.
    WrongDate,
    /// The phone has too little space left, and nothing that came in since
    /// then is here. The core library asks the server for nothing that it
    /// could not keep. It looks every few seconds whether there is more space,
    /// and goes on by itself.
    StorageFull,
}

/// What a notice is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    /// Someone asks to start a private chat (`ChatState::Incoming`). The
    /// notice goes when the user has answered or has blocked them.
    DmRequest,
    /// Someone asks to join a community the account manages.
    JoinRequest,
    /// A report in a community the account manages.
    Report,
    /// A report of the user's to the owner and admins of a community, which
    /// no app of theirs confirmed for a week
    /// (`SentReportState::Unanswered`). The notice goes with the report
    /// (`Community::dismiss_report`).
    ReportUnanswered,
    /// The identity of the peer of a private chat changed, and nothing is
    /// sent there before the user has confirmed it
    /// (`ChatAlert::IdentityChanged`). The other alerts of a chat give no
    /// notice: the list of chats has them.
    IdentityChanged,
    /// The operator of the account's server has decided about something that
    /// the user reported to them (`ReportsApi::handed_in`). The notice goes
    /// once the user has seen what came of it there, however many there are.
    /// What the operator announces to everybody gives no notice
    /// (`Announcement::unread`).
    ReportDecided,
}

/// Something that waits for the user. A community gives one notice of a
/// kind, however many people or reports wait there: it stays until the last
/// of them is dealt with. A private chat gives one at most. There are none
/// while the account can only be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// Opaque, stable identifier.
    pub id: String,
    /// What it is about.
    pub kind: NoticeKind,
    /// The private chat (`ChatSummary::chat_id`) or the community it
    /// concerns; opaque. Empty for `NoticeKind::ReportDecided`.
    pub subject_id: String,
    /// When the last thing arrived that it is about, milliseconds since the
    /// Unix epoch.
    pub created_at_ms: i64,
}

/// Where a link or QR code came into the app. The same one may do different
/// things (C7 `links.md`, "入口"): only a code that the user scanned from
/// the contact's own phone, on the page for that, says who the contact is,
/// because a server that lies can send a link too.
///
/// It can send a picture of a QR code as well. So the pages of
/// [`Self::InPersonScan`] and [`Self::MigrationScan`] read codes with the
/// camera only, never from a picture, and a code that the app finds in one,
/// from the gallery or from a chat, comes in as [`Self::Scan`]. A camera
/// cannot tell a picture on a screen from the page of the other app, so
/// both pages say that the code has to be opened on the other phone right
/// now, in front of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkEntry {
    /// Scanned with the camera on the page for verifying a contact in
    /// person.
    InPersonScan {
        /// The contact whose page or chat the user came from to that page;
        /// `None` when they did not come from anybody's.
        contact: Option<ContactRef>,
    },
    /// Scanned with the camera on the old phone's page for moving to a new
    /// one.
    MigrationScan,
    /// Scanned anywhere else, or found in a picture.
    Scan,
    /// Opened: a link that the system handed to the app, the answer of a
    /// login service among them, or one the user tapped in a chat or a
    /// profile.
    Opened,
    /// Pasted into a field.
    Paste,
}

/// The kinds of links and QR codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    /// A user.
    User,
    /// A community.
    Community,
    /// The new phone's QR code for moving to it.
    Migration,
    /// The answer of a login service.
    LoginCallback,
    /// None of ours.
    Other,
}

/// What a link or QR code points to, and so what the app opens next.
#[derive(Clone, PartialEq, Eq)]
pub enum LinkTarget {
    /// A user's link or QR code: the app opens the profile. It passes the
    /// link along to `SecurityApi::contact_identity`, which compares what it
    /// names.
    User {
        /// The account; opaque.
        user_id: String,
        /// The server it is on, to show.
        server_name: String,
        /// The server is not the user's own. Asking it for the profile tells
        /// it that someone opened this very link and on which server they
        /// are, so the app first shows `server_name` and the account and
        /// asks.
        ask_first: bool,
    },
    /// A community's link: the app shows its preview.
    Community {
        /// The community; opaque.
        community_id: String,
        /// The server it is on, to show.
        server_name: String,
        /// As with [`Self::User`]: the app asks before it fetches the
        /// preview.
        ask_first: bool,
    },
    /// [`LinkEntry::InPersonScan`] only: the user has verified this contact
    /// in person. The app says whom, by the name the user knows them by, and
    /// shows the account ID as well unless the user came from the contact's
    /// page: contacts choose their names themselves.
    VerifiedInPerson {
        /// The account; opaque.
        user_id: String,
    },
    /// [`LinkEntry::InPersonScan`] with a `contact` only: the code is of
    /// another account than that contact, and nobody was verified. The app
    /// says that the person in front of the user has another account than
    /// the one they came from, shows the IDs of both (of the contact where
    /// it knows it), and has the user ask on the spot whether that one is
    /// theirs too: a person can have two accounts, or have moved to another
    /// server. If they say no, somebody is posing as them there.
    AnotherAccount {
        /// The account in the code; opaque.
        user_id: String,
    },
    /// [`LinkEntry::MigrationScan`] only: the new phone that is taking this
    /// account over. The app shows the phone, says what goes to it, asks,
    /// and passes the link to `BackupApi::send_to_new_phone`.
    Migration {
        /// The identifier that the new phone shows as well.
        device_id: String,
    },
    /// [`LinkEntry::Opened`] only: the answer of the login service that the
    /// user is logging in or verifying with right now. The core library
    /// keeps it. The app returns to the page that waits for it, which shows
    /// whose answer it is and goes on when the user agrees
    /// (`AuthApi::log_in_with_service`, `Reauth::verify_with_service`).
    LoginCallback {
        /// The email address of the Google or Apple account it is for, if it
        /// has one: Apple gives none this way.
        email: Option<String>,
    },
    /// The address of a page that is not ours, `http` or `https`. The app
    /// shows the whole of it, with `host` standing out, and opens it in the
    /// browser when the user says so.
    Web {
        /// The address as the browser reads it, in ASCII: what the app shows
        /// is what opens.
        url: String,
        /// The host in it. A name in letters that ASCII does not have begins
        /// with `xn--`, so one that only looks like another does not.
        host: String,
    },
    /// It does nothing here; the app never opens it. For a
    /// [`LinkKind::Migration`] it says to scan the code on the old phone's
    /// page for moving, and where something else was to be scanned, what
    /// belongs there. With [`LinkEntry::InPersonScan`] a [`LinkKind::User`]
    /// is the user's own code. A [`LinkKind::LoginCallback`] that no login
    /// waits for the app ignores.
    NotHere {
        /// What it is.
        kind: LinkKind,
    },
}

/// The core library. A process has one open on a data directory: the next one
/// that it opens there takes the place of this one.
#[frb(opaque)]
pub struct UsirApp {
    pub(crate) core: Arc<Core>,
}

impl UsirApp {
    /// Opens the core library. Fails if the data directory does not exist,
    /// and on Android if the library was loaded without its Kotlin side.
    ///
    /// When this process has opened it on the same data before, that one is
    /// closed first, whoever still has it: the system can take the app's pages
    /// and leave its process. What was still going on there fails with
    /// `USIR_CLIENT_CLOSED`. That takes a moment, and some seconds in the
    /// middle of a login.
    ///
    /// Also fails with `USIR_ARCHIVE_BUSY` (`Unavailable`) while another
    /// process holds the archive for ten seconds, with
    /// `USIR_ARCHIVE_STORAGE_FULL` (`Conflict`) when the phone has no space
    /// left, and with `USIR_SECRET_STORE_LOCKED` (`Unavailable`) as long as
    /// nobody has unlocked the phone since it was started. Nothing is wrong
    /// with the archive or the login then: the app says why, tries again when
    /// the user asks, and never offers to start over. An archive that cannot
    /// be opened at all is no failure of this
    /// ([`SessionPhase::ArchiveUnavailable`]).
    pub async fn open(config: AppConfig, host: HostServices) -> Result<UsirApp, UsirError> {
        usir_platform::check_ready()?;
        if !Path::new(&host.data_dir).is_dir() {
            return Err(UsirError::invalid_input("the data directory does not exist"));
        }
        let data_dir = PathBuf::from(&host.data_dir);
        Ok(Self {
            core: Core::open_anew(&data_dir, Core::open(config, host)).await?,
        })
    }

    /// The version of the core library.
    #[frb(sync)]
    pub fn core_version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    /// The session state: the current one first, then every change.
    pub fn session_state(&self, sink: StreamSink<SessionState>) -> Result<(), UsirError> {
        self.core
            .watch(self.core.account.states(), session::session_state, sink);
        Ok(())
    }

    /// Whether this phone reaches the account's server: how it is now
    /// first, then every change.
    pub fn connection(&self, sink: StreamSink<Connection>) -> Result<(), UsirError> {
        self.core
            .watch(self.core.online.connection(), |now| (*now).into(), sink);
        Ok(())
    }

    /// The notices waiting for the user, the latest first: the whole list
    /// first and on every change.
    pub fn notices(&self, sink: StreamSink<Vec<Notice>>) -> Result<(), UsirError> {
        self.core.subscribe_notices(sink);
        Ok(())
    }

    /// The picture behind `uri`, an `mxc://` URI such as
    /// `CommunitySummary::avatar` or `OwnProfile::avatar`: the bytes of an
    /// image file that does not move, at least `size` pixels wide and high
    /// where the original is, but no side longer than 512. From this phone
    /// where it is here already, else from the account's server. While that
    /// cannot be reached this waits. Fails with `USIR_CLIENT_NOT_FOUND` when
    /// there is none (any more), or none that the app can show: it shows what
    /// it shows without a picture. Fails with `USIR_CLIENT_CANCELLED` when it
    /// has asked for many others since, and may ask again when it shows this
    /// one again.
    pub async fn picture(&self, uri: String, size: u32) -> Result<Vec<u8>, UsirError> {
        // What this phone keeps of each is enough for any size.
        let _ = size;
        let uri = MediaUri::parse(&uri).ok_or_else(|| UsirError::not_found("not the address of a picture"))?;
        small(&self.core, Small::Avatar(uri)).await
    }

    /// Where a link or QR code points to; the single entry for both. The app
    /// passes the text as it is, white space around it included, and never
    /// takes it apart itself.
    ///
    /// Asks no server, except on two pages. With
    /// [`LinkEntry::InPersonScan`] it compares what the code names with the
    /// contact that the user came from and with what the servers show, and
    /// marks the contact as verified in person when all agree;
    /// [`LinkTarget::AnotherAccount`] when it is somebody else's code, and
    /// `USIR_SECURITY_IN_PERSON_MISMATCH` when the servers show something
    /// else, and the app warns. With [`LinkEntry::MigrationScan`] it asks this
    /// account's server which phone is taking the account over;
    /// `USIR_BACKUP_MIGRATION_OTHER_PHONE` when it is not that one.
    ///
    /// Fails with `USIR_LINK_MALFORMED` (`InvalidInput`) for a link of ours
    /// that is not complete or not right, with `USIR_LINK_NEWER_VERSION`
    /// (`Unsupported`) for the QR code of a new phone whose app is newer or
    /// older: the app asks the user to update both. The same code comes with
    /// [`LinkEntry::InPersonScan`] when the account does use the identity in
    /// the code and only what it has published about it is in a format that
    /// this app does not know (`WarningReason::UpdateNeeded`): the app asks
    /// the user to update it and to scan again. With another identity it
    /// stays the mismatch. Fails with `USIR_CLIENT_NOT_FOUND` when the chat or
    /// member that the user came from is gone, and with
    /// `USIR_LOGIN_SERVICE_FAILED` (`Unavailable`) when the login service
    /// that the user is logging in with right now sent them back without an
    /// answer.
    pub async fn open_link(&self, link: String, entry: LinkEntry) -> Result<LinkTarget, UsirError> {
        let came_in = match &entry {
            LinkEntry::InPersonScan { .. } => Entry::InPersonScan,
            LinkEntry::MigrationScan => Entry::MigrationScan,
            LinkEntry::Scan => Entry::Scan,
            LinkEntry::Opened => Entry::Opened,
            LinkEntry::Paste => Entry::Paste,
        };
        let own = self.core.user_id();
        match Site::OFFICIAL.step(&link, came_in, own.as_deref())? {
            Step::Profile {
                user_id,
                server_name,
                ask_first,
            } => Ok(LinkTarget::User {
                user_id,
                server_name,
                ask_first,
            }),
            Step::Preview {
                server_name,
                space_id,
                ask_first,
            } => Ok(LinkTarget::Community {
                community_id: CommunityRef {
                    server_name: server_name.clone(),
                    space_id: RoomId::new(space_id),
                }
                .id(),
                server_name,
                ask_first,
            }),
            Step::VerifyInPerson { user_id, scanned } => {
                let contact = match entry {
                    LinkEntry::InPersonScan { contact } => contact,
                    _ => None,
                };
                let online = &self.core.online;
                let verify = |modules| contacts::verify_in_person(modules, contact, user_id, scanned);
                online.with(verify).await
            }
            Step::Migrate(code) => {
                self.core.online.check_new_phone(&code).await?;
                Ok(LinkTarget::Migration {
                    device_id: code.device_id().to_owned(),
                })
            }
            Step::LoginCallback(callback) => Ok(match self.core.logins.service_answered(callback).await? {
                Some(ServiceAnswer { email }) => LinkTarget::LoginCallback { email },
                None => LinkTarget::NotHere {
                    kind: LinkKind::LoginCallback,
                },
            }),
            Step::Web { url, host } => Ok(LinkTarget::Web { url, host }),
            Step::NotHere(kind) => Ok(LinkTarget::NotHere {
                kind: match kind {
                    Kind::User => LinkKind::User,
                    Kind::Community => LinkKind::Community,
                    Kind::Migration => LinkKind::Migration,
                    Kind::LoginCallback => LinkKind::LoginCallback,
                    Kind::Other => LinkKind::Other,
                },
            }),
        }
    }

    /// The app went to the foreground (`true`) or the background.
    #[frb(sync)]
    pub fn set_foreground(&self, foreground: bool) {
        self.core.set_foreground(foreground);
    }

    /// The app is in the background, and the system is going to suspend it
    /// soon. What is under way goes on for some seconds, and then everything
    /// rests and nothing is written until the app is in the foreground again.
    /// Answers once the system may suspend it: iOS ends an app that it
    /// suspends in the middle of a write. In the foreground it answers at
    /// once. The other systems need no such call.
    pub async fn rest_in_background(&self) {
        self.core.online.rest_in_background().await;
    }

    /// The same as [`Self::rest_in_background`] without those seconds, for
    /// when the system says that the app's time is nearly up and that one has
    /// not answered yet. What is under way is cut short.
    pub async fn rest_at_once(&self) {
        self.core.online.rest_at_once().await;
    }

    /// The device's network changed.
    #[frb(sync)]
    pub fn set_network(&self, network: NetworkKind) {
        self.core.set_network(network);
    }

    /// Sign-up, login, logout and takeover.
    #[frb(sync)]
    pub fn auth(&self) -> AuthApi {
        AuthApi::new(self.core.clone())
    }

    /// Private chats.
    #[frb(sync)]
    pub fn chats(&self) -> ChatsApi {
        ChatsApi::new(self.core.clone())
    }

    /// The communities the account belongs to.
    #[frb(sync)]
    pub fn communities(&self) -> CommunitiesApi {
        CommunitiesApi::new(self.core.clone())
    }

    /// The community directory.
    #[frb(sync)]
    pub fn directory(&self) -> DirectoryApi {
        DirectoryApi::new(self.core.clone())
    }

    /// Profile and settings.
    #[frb(sync)]
    pub fn settings(&self) -> SettingsApi {
        SettingsApi::new(self.core.clone())
    }

    /// Devices, verification, recovery and identity changes.
    #[frb(sync)]
    pub fn security(&self) -> SecurityApi {
        SecurityApi::new(self.core.clone())
    }

    /// Backups, migration and restoring.
    #[frb(sync)]
    pub fn backup(&self) -> BackupApi {
        BackupApi::new(self.core.clone())
    }

    /// Reports to the operators of servers.
    #[frb(sync)]
    pub fn reports(&self) -> ReportsApi {
        ReportsApi::new(self.core.clone())
    }

    /// Push registration.
    #[frb(sync)]
    pub fn push(&self) -> PushApi {
        PushApi::new(self.core.clone())
    }

    /// Updates of the app `installed`, which the app from the website brings
    /// itself. Fails with `USIR_CLIENT_UNSUPPORTED` in every other.
    pub async fn updates(&self, installed: InstalledApp) -> Result<UpdatesApi, UsirError> {
        UpdatesApi::new(self.core.clone(), installed).await
    }

    /// Measurements for diagnostics, without any message content.
    #[frb(sync)]
    pub fn diagnostics(&self) -> DiagnosticsApi {
        DiagnosticsApi::new(self.core.clone())
    }
}

#[cfg(test)]
mod tests {
    use usir_types::constants::WEBSITE_DOMAIN;
    use usir_types::server_api::LoginService as Service;
    use usir_types::{ErrorKind, LifecycleState, NetworkState};

    use super::*;
    use crate::api::auth::{LoginIdentity, LoginOutcome, LoginService, ServicePrompt};
    use crate::session::tests::{Phone, SERVER, World, state};

    const ALICE: &str = "alice@mail.test";

    fn config() -> AppConfig {
        AppConfig {
            app_version: "0.0.0".into(),
            locale: "zh-Hans".into(),
        }
    }

    fn host(dir: &Path) -> HostServices {
        HostServices {
            data_dir: dir.to_string_lossy().into_owned(),
            cache_dir: dir.to_string_lossy().into_owned(),
            foreground: true,
            network: NetworkKind::Wifi,
        }
    }

    #[tokio::test]
    async fn opens_only_on_an_existing_data_directory() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        let error = UsirApp::open(config(), host(&missing)).await;
        let error = error.err().expect("a missing directory fails");
        assert_eq!(error.kind, ErrorKind::InvalidInput);

        let app = UsirApp::open(config(), host(dir.path())).await.unwrap();
        assert_eq!(app.core_version(), env!("CARGO_PKG_VERSION"));
        assert_eq!(app.core.user_id(), None);
        assert_eq!(app.core.host_state(), (LifecycleState::Foreground, NetworkState::Wifi));
        app.set_foreground(false);
        app.set_network(NetworkKind::Cellular);
        let away = (LifecycleState::Background, NetworkState::Cellular);
        assert_eq!(app.core.host_state(), away);
    }

    /// Alice logs in to Google on the page of `prompt`, which sends her back
    /// with a link.
    fn link_from_google(world: &World, prompt: &ServicePrompt) -> String {
        let page = prompt.url.as_deref().unwrap();
        let state = page.split("&state=").nth(1).unwrap();
        let token = world.server.sign_in(Service::Google, ALICE, &prompt.nonce);
        format!("https://{WEBSITE_DOMAIN}/oidc#state={state}&id_token={token}&authuser=0")
    }

    #[tokio::test]
    async fn the_answer_of_a_login_service_comes_with_a_link() {
        let world = World::new();
        let phone: Phone = world.phone().await;
        let app = UsirApp {
            core: Arc::clone(&phone.core),
        };
        let email = Some(ALICE.to_owned());
        let hers = LinkTarget::LoginCallback { email: email.clone() };
        let nobodys = LinkTarget::NotHere {
            kind: LinkKind::LoginCallback,
        };

        let auth = app.auth();
        let prompt = auth.start_service_login(SERVER.to_owned(), LoginService::Google).await;
        let link = link_from_google(&world, &prompt.unwrap());
        // Nobody logs in with one that they scan or paste.
        let pasted = app.open_link(link.clone(), LinkEntry::Paste).await.unwrap();
        assert!(pasted == nobodys);
        let opened = app.open_link(link.clone(), LinkEntry::Opened).await.unwrap();
        assert!(opened == hers);
        phone.hears(state(SessionPhase::SignedOut, None, None)).await;
        let outcome = auth.log_in_with_service(None, None).await.unwrap();
        assert_eq!(outcome, LoginOutcome::NewAccount);
        let user = app.core.user_id();
        phone.hears(state(SessionPhase::SignedIn, user.as_deref(), None)).await;
        let identity = LoginIdentity::Google { email };
        assert!(auth.login_identity().await.unwrap() == Some(identity.clone()));
        let again = app.open_link(link, LinkEntry::Opened).await.unwrap();
        assert!(again == nobodys);

        // It verifies her as well before the account goes.
        let reauth = auth.delete_account(false).await.unwrap().unwrap();
        assert!(reauth.identity() == identity);
        let link = link_from_google(&world, &reauth.start_service().await.unwrap());
        let opened = app.open_link(link, LinkEntry::Opened).await.unwrap();
        assert!(opened == hers);
        reauth.verify_with_service(None).await.unwrap();
        phone.hears(state(SessionPhase::SignedOut, None, None)).await;
    }
}
