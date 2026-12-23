// SPDX-License-Identifier: AGPL-3.0-only

//! The entry object of C1. The app opens one [`UsirApp`] at start and gets
//! every other interface object from it.

use std::path::Path;
use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_types::UsirError;

use crate::api::auth::AuthApi;
use crate::api::backup::BackupApi;
use crate::api::chats::ChatsApi;
use crate::api::communities::CommunitiesApi;
use crate::api::diagnostics::DiagnosticsApi;
use crate::api::directory::DirectoryApi;
use crate::api::push::PushApi;
use crate::api::security::{ContactRef, SecurityApi};
use crate::api::settings::SettingsApi;
use crate::core::Core;
use crate::frb_generated::StreamSink;

/// How the app was built and how it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppConfig {
    /// The app's version, as shown to users.
    pub app_version: String,
    /// The user interface language, a BCP 47 tag such as `zh-Hans` or `en`.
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
    /// logged in on another device.
    ReadOnly,
}

/// The session as the app shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionState {
    /// Where the account stands.
    pub phase: SessionPhase,
    /// The account, once logged in.
    pub user_id: Option<String>,
}

/// What a notice is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    /// Someone asks to start a private chat.
    DmRequest,
    /// Someone asks to join a community the account manages.
    JoinRequest,
    /// A report in a community the account manages.
    Report,
    /// The identity of a contact changed.
    IdentityChanged,
    /// An announcement of the server's operator.
    OperatorAnnouncement,
}

/// Something that waits for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// Opaque, stable identifier.
    pub id: String,
    /// What it is about.
    pub kind: NoticeKind,
    /// The account, community or room it concerns; opaque.
    pub subject_id: String,
    /// When it arrived, milliseconds since the Unix epoch.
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// the one they came from, and that somebody may be posing as them
    /// there.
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
    /// user is logging in with right now. The core library has it; the app
    /// returns to the login page, which goes on with it.
    LoginCallback,
    /// The address of a page that is not ours, `http` or `https`. The app
    /// shows the whole of it, with `host` standing out, and opens it in the
    /// browser when the user says so.
    Web {
        /// The address.
        url: String,
        /// The host in it.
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

/// The core library, opened once per app process.
#[frb(opaque)]
pub struct UsirApp {
    core: Arc<Core>,
}

impl UsirApp {
    /// Opens the core library. Fails if the data directory does not exist,
    /// and on Android if the library was loaded without its Kotlin side.
    pub async fn open(config: AppConfig, host: HostServices) -> Result<UsirApp, UsirError> {
        usir_platform::check_ready()?;
        if !Path::new(&host.data_dir).is_dir() {
            return Err(UsirError::invalid_input("the data directory does not exist"));
        }
        Ok(Self {
            core: Arc::new(Core::new(config, host)),
        })
    }

    /// The version of the core library.
    #[frb(sync)]
    pub fn core_version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    /// The session state: the current one first, then every change.
    pub fn session_state(&self, sink: StreamSink<SessionState>) -> Result<(), UsirError> {
        self.core.subscribe_session(sink);
        Ok(())
    }

    /// The notices waiting for the user: the whole list first and on
    /// every change.
    pub fn notices(&self, sink: StreamSink<Vec<Notice>>) -> Result<(), UsirError> {
        self.core.subscribe_notices(sink);
        Ok(())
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
    /// older: the app asks the user to update both; and with
    /// `USIR_CLIENT_NOT_FOUND` when the chat or member that the user came
    /// from is gone.
    pub async fn open_link(&self, link: String, entry: LinkEntry) -> Result<LinkTarget, UsirError> {
        let _ = (link, entry);
        Err(UsirError::unsupported("links are not supported yet"))
    }

    /// The app went to the foreground (`true`) or the background.
    #[frb(sync)]
    pub fn set_foreground(&self, foreground: bool) {
        self.core.set_foreground(foreground);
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

    /// Push registration.
    #[frb(sync)]
    pub fn push(&self) -> PushApi {
        PushApi::new(self.core.clone())
    }

    /// Measurements for diagnostics, without any message content.
    #[frb(sync)]
    pub fn diagnostics(&self) -> DiagnosticsApi {
        DiagnosticsApi::new(self.core.clone())
    }
}

#[cfg(test)]
mod tests {
    use usir_types::ErrorKind;

    use super::*;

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

    #[test]
    fn opens_only_on_an_existing_data_directory() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        let error = futures::executor::block_on(UsirApp::open(config(), host(&missing)))
            .err()
            .expect("a missing directory fails");
        assert_eq!(error.kind, ErrorKind::InvalidInput);

        let app = futures::executor::block_on(UsirApp::open(config(), host(dir.path()))).unwrap();
        assert_eq!(app.core_version(), env!("CARGO_PKG_VERSION"));
        assert_eq!(app.core.host_state(), (true, NetworkKind::Wifi));
        app.set_foreground(false);
        app.set_network(NetworkKind::Cellular);
        assert_eq!(app.core.host_state(), (false, NetworkKind::Cellular));
    }
}
