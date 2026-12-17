// SPDX-License-Identifier: AGPL-3.0-only

//! The entry object of C1. The app opens one [`UsirApp`] at start and gets
//! every other interface object from it.
//!
//! Minimal for now: 0B adds the host services, the session state and the
//! notices with the data models and streams; the defining work packages add
//! the interface objects.

use std::path::PathBuf;

use flutter_rust_bridge::frb;
use usir_types::{ErrorKind, UsirError};

/// What the app tells the core library when opening it.
pub struct AppConfig {
    /// The app's private data directory, for the archive and the SDK's stores.
    pub data_dir: String,
}

/// The core library, opened once per app process.
#[frb(opaque)]
pub struct UsirApp {
    data_dir: PathBuf,
}

impl UsirApp {
    /// Opens the core library. Fails if the data directory does not exist.
    pub async fn open(config: AppConfig) -> Result<UsirApp, UsirError> {
        let data_dir = PathBuf::from(config.data_dir);
        if !data_dir.is_dir() {
            return Err(UsirError::new(
                ErrorKind::InvalidInput,
                usir_types::error::codes::INVALID_INPUT,
                "the data directory does not exist",
            ));
        }
        Ok(Self { data_dir })
    }

    /// The version of the core library.
    #[frb(sync)]
    pub fn core_version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    /// The data directory the app was opened with.
    #[frb(sync)]
    pub fn data_dir(&self) -> String {
        self.data_dir.to_string_lossy().into_owned()
    }
}
