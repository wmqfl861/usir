// SPDX-License-Identifier: AGPL-3.0-only

//! Self-check for the app builds (G0 item 6): open the SDK's stores with a
//! random key, restore a local session and write a record, without a network
//! request; and, for the check of HTTPS on a device, ask a homeserver for its
//! versions.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::time::Duration;

use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::{OwnedDeviceId, OwnedUserId};
use matrix_sdk::{Client, SessionMeta, SessionTokens, SqliteStoreConfig};
use usir_types::tls::is_about_the_date;
use usir_types::{Result, UsirError};

const KEY: &[u8] = b"org.usir.selfcheck";
const VALUE: &[u8] = b"usir-selfcheck";

/// What the self-check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatrixStoreReport {
    /// The Ed25519 key of the local device the SDK created in its crypto
    /// store; public.
    pub device_ed25519: String,
}

/// Builds an SDK client whose stores live in `dir`, encrypted with
/// `store_key`, restores a made-up session (which creates the crypto store
/// and the device keys), writes a custom value to the state store and reads
/// it back.
pub async fn selfcheck(dir: &Path, store_key: &[u8; 32]) -> Result<MatrixStoreReport> {
    let config = SqliteStoreConfig::new(dir).key(Some(store_key));
    let client = Client::builder()
        // Never contacted: building and restoring make no request.
        .homeserver_url("https://selfcheck.invalid")
        .sqlite_store_with_config_and_cache_path(config, None::<PathBuf>)
        .build()
        .await
        .map_err(|e| fail("build client", e))?;

    let user_id: OwnedUserId = "@selfcheck:selfcheck.invalid"
        .try_into()
        .map_err(|e| fail("user id", e))?;
    let device_id: OwnedDeviceId = "USIRSELFCHECK".into();
    let session = MatrixSession {
        meta: SessionMeta { user_id, device_id },
        tokens: SessionTokens {
            access_token: "selfcheck".to_owned(),
            refresh_token: None,
        },
    };
    client
        .restore_session(session)
        .await
        .map_err(|e| fail("restore session", e))?;

    let store = client.state_store();
    store
        .set_custom_value(KEY, VALUE.to_vec())
        .await
        .map_err(|e| fail("write", e))?;
    let back = store.get_custom_value(KEY).await.map_err(|e| fail("read back", e))?;
    if back.as_deref() != Some(VALUE) {
        return Err(UsirError::internal("selfcheck: read back a different value"));
    }

    let device_ed25519 = client
        .encryption()
        .ed25519_key()
        .await
        .ok_or_else(|| UsirError::internal("selfcheck: the crypto store has no device keys"))?;
    Ok(MatrixStoreReport { device_ed25519 })
}

/// Asks the homeserver at `url` for the versions of Matrix it speaks, the
/// first request of every login, with the HTTP client the SDK makes for
/// [`crate::MatrixClient`] too. The error names what lies underneath, such as
/// the fault of the server's certificate; errors of the app leave that out.
pub async fn ask_versions(url: &str) -> Result<()> {
    let client = Client::builder()
        .homeserver_url(url)
        .request_config(RequestConfig::new().disable_retry().timeout(Duration::from_secs(10)))
        .build()
        .await
        .map_err(|e| fail("build client", e))?;
    client.fetch_server_versions(None).await.map_err(|e| {
        let text = format!("selfcheck server: {}", root_cause(&e));
        match is_about_the_date(&e) {
            true => UsirError::certificate_date(text),
            false => UsirError::network(text),
        }
    })?;
    Ok(())
}

fn root_cause(err: &dyn Error) -> String {
    let mut cause = err;
    while let Some(source) = cause.source() {
        cause = source;
    }
    cause.to_string()
}

fn fail(step: &str, err: impl std::fmt::Display) -> UsirError {
    UsirError::internal(format!("selfcheck {step}: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sdk_stores_open_with_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let report = selfcheck(dir.path(), &[9; 32]).await.unwrap();
        assert!(!report.device_ed25519.is_empty());
        // Reopening with another key must fail: the stores are encrypted.
        assert!(selfcheck(dir.path(), &[8; 32]).await.is_err());
    }
}
