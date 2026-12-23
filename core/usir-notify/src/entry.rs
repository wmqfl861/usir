// SPDX-License-Identifier: AGPL-3.0-only

//! What Swift and Kotlin call: [`notice`] with what the app keeps on this
//! phone, the real clock and a runtime of its own.

use std::panic::catch_unwind;
use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use tokio::runtime::Builder;
use usir_core::{SystemClock, install_tls_provider};
use usir_types::{Result, RoomId, UsirError};

use crate::{AppData, Notice, Outcome, RoomAccess, notice};

/// The [`Notice`] for `event` of `room` as JSON. Blocks the calling thread
/// for `limit_ms` at most.
pub(crate) fn notice_json(data_dir: &str, room: &str, event: &str, limit_ms: u32) -> String {
    // A panic would end the process, on Android the app with it.
    let outcome = catch_unwind(|| run(Path::new(data_dir), room, event, limit_ms))
        .unwrap_or_else(|_| Err(UsirError::internal("panicked")));
    let notice = outcome.unwrap_or_else(|error| Notice {
        outcome: Outcome::from(&error),
    });
    serde_json::to_string(&notice).unwrap_or_default()
}

fn run(data_dir: &Path, room: &str, event: &str, limit_ms: u32) -> Result<Notice> {
    usir_platform::check_ready()?;
    install_tls_provider();
    // Ends with this function, and waits for the threads that close the app's
    // database: iOS ends a process that it suspends while it has a file of
    // the app group locked.
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| UsirError::internal(format!("start a runtime: {e}")))?;
    Ok(runtime.block_on(notice(
        &DataDir(data_dir),
        &SystemClock,
        &room.into(),
        &event.into(),
        Duration::from_millis(limit_ms.into()),
    )))
}

/// The app's data directory.
struct DataDir<'a>(&'a Path);

#[async_trait]
impl AppData for DataDir<'_> {
    async fn access(&self, _room: &RoomId) -> Result<Option<RoomAccess>> {
        if !self.0.is_dir() {
            return Err(UsirError::internal("this process does not see the app's data"));
        }
        // The app keeps no login yet. Once it does (WP3), a
        // `usir_matrix::MatrixReader` with that login comes here, and the
        // rule of the room from the archive (WP5, WP6).
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_logged_in_yet() {
        let dir = tempfile::tempdir().unwrap();
        let ask = |dir: &Path| notice_json(dir.to_str().unwrap(), "!room:a.usir.test", "$event", 1_000);
        assert_eq!(ask(dir.path()), r#"{"outcome":"not_set_up"}"#);
        assert_eq!(ask(&dir.path().join("missing")), r#"{"outcome":"failed"}"#);
    }
}
