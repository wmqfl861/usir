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
use crate::api::security::SecurityApi;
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

/// What a link or QR code points to, and so what the app opens next. A
/// link that is not one of these fails with `ErrorKind::InvalidInput`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// A user's link or QR code: the app opens the profile.
    User {
        /// The account; opaque.
        user_id: String,
    },
    /// A community's link: the app shows its preview.
    Community {
        /// The community; opaque.
        community_id: String,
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

    /// Where a link or QR code points to; the single entry for both.
    pub async fn open_link(&self, link: String) -> Result<LinkTarget, UsirError> {
        let _ = link;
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
