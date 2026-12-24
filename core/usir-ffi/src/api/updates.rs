// SPDX-License-Identifier: AGPL-3.0-only

//! [`UpdatesApi`]: New versions of the app itself, in the Android app from the website.
//!
//! Defined and implemented by WP9, with its mock in
//! `app/lib/core_api/mock/`.
//!
//! A store updates the apps that people got from it, and lets none bring its
//! own updates along. So only the Android app from the website has this; in
//! every other [`crate::api::app::UsirApp::updates`] fails with
//! `USIR_CLIENT_UNSUPPORTED`, and the code behind it is not there.
//!
//! The app asks the website for the list of versions, which the project has
//! signed, brings the package and hands it to the system. The system asks the
//! user, and takes only a package that is signed like the app that is there.
//! The website hears nothing about the account or the phone.
//!
//! The code for the phone's system (`app/lib/platform/updates.dart`) uses
//! these functions, and gives the pages what they show.
//!
//! # Error codes
//!
//! Besides those of every module (`USIR_CLIENT_*`):
//!
//! - `USIR_UPDATE_LIST_REFUSED` (`Unavailable`): what the website has is not
//!   by the project, or it is broken. The app goes on as if it had none.
//! - `USIR_UPDATE_PACKAGE_REFUSED` (`Unavailable`): what came is not the
//!   package of the list. It is gone again, and nothing is installed.
//! - `USIR_ARCHIVE_STORAGE_FULL` (`Conflict`): there is not enough space on
//!   the phone.
//! - `M_UNKNOWN` (`Unavailable`): the website has an error of its own.
//!
//! The functions with a stream never fail.

use std::collections::HashMap;
use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_types::UsirError;
use usir_update::{Installed, Update, Updates};

use crate::api::task::{TaskHandle, TaskProgress};
use crate::core::Core;
use crate::frb_generated::StreamSink;
use crate::session::follow;
use crate::task::cancelled_error;

/// The stage of [`UpdatesApi::download`].
const DOWNLOAD: &str = "download";

/// The app that is on this phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstalledApp {
    /// Its version code.
    pub version_code: u64,
    /// The API level of the phone's Android.
    pub sdk: u32,
}

/// A newer version of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppUpdate {
    /// The name of the version, such as `1.2.0`.
    pub version_name: String,
    /// What is new, by language: plain text, one item to a line. `zh-Hans`
    /// and `en` are always there; the app shows English to a user whose
    /// language is not.
    pub notes: HashMap<String, String>,
    /// How big the package is, in bytes.
    pub size: u64,
    /// When the project published it.
    pub published_at_ms: i64,
    /// The app that is there is too old to work. It asks for the update before
    /// anything else.
    pub mandatory: bool,
    /// The API level of Android that this version needs, when the phone's is
    /// lower: it cannot be installed here, and the app says so.
    pub needs_sdk: Option<u32>,
}

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct UpdatesApi {
    core: Arc<Core>,
    updates: Arc<Updates>,
}

impl UpdatesApi {
    pub(crate) async fn new(core: Arc<Core>, installed: InstalledApp) -> Result<Self, UsirError> {
        let InstalledApp { version_code, sdk } = installed;
        let updates = core.updates(Installed { version_code, sdk }).await?;
        Ok(Self { core, updates })
    }

    /// The newest version, if it is newer than the app that is there: what is
    /// known now first, also from before the app started, then every change.
    pub fn newer(&self, sink: StreamSink<Option<AppUpdate>>) -> Result<(), UsirError> {
        let listener = move |newer| sink.add(newer).is_ok();
        self.core
            .runtime
            .spawn(follow(self.updates.newer(), app_update, listener));
        Ok(())
    }

    /// Asks the website now, because the user wants to know, and answers like
    /// [`Self::newer`]. Fails with `USIR_UPDATE_LIST_REFUSED` and `M_UNKNOWN`.
    pub async fn look(&self) -> Result<Option<AppUpdate>, UsirError> {
        self.updates.look().await?;
        Ok(app_update(&self.updates.newer().borrow()))
    }

    /// Asks the website if it is time to: a day after its last answer, and an
    /// hour after a question that got none. The app calls it when it starts
    /// and whenever it comes to the front. Fails like [`Self::look`], which is
    /// nothing to show.
    pub async fn look_if_due(&self) -> Result<(), UsirError> {
        self.updates.look_if_due().await
    }

    /// Brings the package of the newest version. The progress is in bytes, in
    /// the stage `download`. What has come stays when the task is cancelled or
    /// fails, and the next one goes on from there; when all of it is there,
    /// the task ends at once. It ends with `USIR_CLIENT_NOT_FOUND` when there
    /// is no newer version that can be installed, and with
    /// `USIR_UPDATE_PACKAGE_REFUSED`, `USIR_ARCHIVE_STORAGE_FULL` and
    /// `M_UNKNOWN`.
    pub async fn download(&self) -> Result<TaskHandle, UsirError> {
        let (task, reporter) = TaskHandle::start();
        let updates = self.updates.clone();
        let total = updates.newer().borrow().as_ref().map(|newer| newer.size);
        self.core.runtime.spawn(async move {
            let progress = |done| {
                reporter.progress(TaskProgress {
                    done,
                    total,
                    stage: DOWNLOAD.to_owned(),
                });
            };
            let outcome = tokio::select! {
                () = reporter.cancelled() => Err(cancelled_error()),
                outcome = updates.download(progress) => outcome,
            };
            reporter.finish(outcome);
        });
        Ok(task)
    }

    /// The path of the package, for the system to install: it has just been
    /// checked. Fails with `USIR_CLIENT_NOT_FOUND` when it has not come yet, or
    /// is gone, because the system may clear the cache at any time: the app
    /// brings it again.
    pub async fn package(&self) -> Result<String, UsirError> {
        let path = self.updates.package().await?;
        let path = path.into_os_string().into_string();
        path.map_err(|_| UsirError::internal("updates: a path without a text"))
    }
}

fn app_update(newer: &Option<Update>) -> Option<AppUpdate> {
    newer.as_ref().map(|update| AppUpdate {
        version_name: update.version_name.clone(),
        notes: update.notes.clone().into_iter().collect(),
        size: update.size,
        published_at_ms: update.published_at.as_millis(),
        mandatory: update.mandatory,
        needs_sdk: update.needs_sdk,
    })
}
