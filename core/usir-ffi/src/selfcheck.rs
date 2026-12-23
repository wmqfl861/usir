// SPDX-License-Identifier: AGPL-3.0-only

//! The self-check of an app build (G0 item 6): SQLCipher, the SDK's stores,
//! WebRTC and the phone's secret store, each used once on the device, and on
//! request one HTTPS request to a homeserver. Leaves nothing behind.

use std::fs;
use std::path::Path;

use usir_core::{OsRng, SystemClock, install_tls_provider};
use usir_types::{Clock, Result, Rng, SecretBytes, SecretStore, Timestamp, UsirError};

pub use crate::api::selfcheck::SelfcheckReport;

/// Runs the checks in a scratch directory under `dir`, with fresh random
/// keys, and asks `server` for its versions if one is given. Blocks the
/// calling thread; call it off the UI thread.
pub fn run_selfcheck(dir: &Path, server: Option<&str>) -> Result<SelfcheckReport> {
    usir_platform::check_ready()?;
    install_tls_provider();
    let scratch = dir.join("usir-selfcheck");
    reset(&scratch)?;
    let report = run(&scratch, server);
    let cleaned = fs::remove_dir_all(&scratch).map_err(|e| io("clean up", e));
    let report = report?;
    cleaned?;
    Ok(report)
}

fn run(scratch: &Path, server: Option<&str>) -> Result<SelfcheckReport> {
    let mut store_key = [0u8; 32];
    let mut matrix_key = [0u8; 32];
    OsRng.fill_bytes(&mut store_key);
    OsRng.fill_bytes(&mut matrix_key);

    let clock = SystemClock;
    let start = clock.now();
    let store = usir_store::selfcheck::selfcheck(scratch, &store_key)?;
    let sqlcipher_ms = millis_since(&clock, start);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| io("start runtime", e))?;
    let matrix_dir = scratch.join("matrix");
    let ((matrix, matrix_ms), (p2p, webrtc_ms)) = runtime.block_on(async {
        let start = clock.now();
        let matrix = usir_matrix::selfcheck::selfcheck(&matrix_dir, &matrix_key).await;
        let matrix_ms = millis_since(&clock, start);
        let start = clock.now();
        let p2p = usir_p2p::selfcheck::selfcheck().await;
        ((matrix, matrix_ms), (p2p, millis_since(&clock, start)))
    });
    let (matrix, p2p) = (matrix?, p2p?);
    let mut left = false;
    let secrets_ms = match secret_store() {
        Some(store) => {
            left = runtime.block_on(async {
                let left = store.get("left-behind").await?.is_some();
                store.put("left-behind", SecretBytes::new(vec![1; 48])).await?;
                Ok::<_, UsirError>(left)
            })?;
            let start = clock.now();
            runtime.block_on(check_secrets(&*store))?;
            Some(millis_since(&clock, start))
        }
        None => None,
    };
    let server_ms = match server {
        Some(url) => {
            let start = clock.now();
            runtime.block_on(usir_matrix::selfcheck::ask_versions(url))?;
            Some(millis_since(&clock, start))
        }
        None => None,
    };

    Ok(SelfcheckReport {
        core_version: format!("{}, a secret of an earlier installation: {left}", env!("CARGO_PKG_VERSION")),
        sqlcipher_version: store.cipher_version,
        sqlcipher_provider: store.cipher_provider,
        matrix_device_key: matrix.device_ed25519,
        webrtc_offer_len: p2p.offer_len,
        sqlcipher_ms,
        matrix_ms,
        webrtc_ms,
        secrets_ms,
        server_ms,
    })
}

/// The store the app keeps its keys in. A computer has none of its own.
fn secret_store() -> Option<std::sync::Arc<dyn SecretStore>> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return Some(usir_platform::secret_store());
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    None
}

/// Stores a secret as long as the archive's key, replaces it and deletes it,
/// and reads what is there after each step.
async fn check_secrets(store: &dyn SecretStore) -> Result<()> {
    const NAME: &str = "selfcheck";
    let expect = async |step: &str, secret: Option<&SecretBytes>| {
        if store.get(NAME).await?.as_ref() == secret {
            return Ok(());
        }
        Err(UsirError::internal(format!("selfcheck secrets: wrong after {step}")))
    };
    let mut bytes = [0u8; 48];
    for step in ["storing", "replacing"] {
        OsRng.fill_bytes(&mut bytes);
        let secret = SecretBytes::new(bytes.to_vec());
        store.put(NAME, secret.clone()).await?;
        expect(step, Some(&secret)).await?;
    }
    store.delete(NAME).await?;
    expect("deleting", None).await?;
    store.delete(NAME).await
}

fn millis_since(clock: &SystemClock, start: Timestamp) -> u64 {
    u64::try_from(clock.now().as_millis() - start.as_millis()).unwrap_or(0)
}

fn reset(scratch: &Path) -> Result<()> {
    match fs::remove_dir_all(scratch) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io("remove old scratch directory", e)),
        _ => {}
    }
    fs::create_dir_all(scratch).map_err(|e| io("create scratch directory", e))
}

fn io(step: &str, err: std::io::Error) -> UsirError {
    UsirError::internal(format!("selfcheck {step}: {err}"))
}

#[cfg(test)]
mod tests {
    use usir_testkit::platform::MemorySecretStore;

    use super::*;

    #[test]
    fn selfcheck_passes_on_the_host() {
        let dir = tempfile::tempdir().unwrap();
        let report = run_selfcheck(dir.path(), None).unwrap();
        assert_eq!(report.core_version, env!("CARGO_PKG_VERSION"));
        assert!(!report.sqlcipher_version.is_empty());
        assert!(!report.matrix_device_key.is_empty());
        assert!(report.webrtc_offer_len > 0);
        assert_eq!(report.secrets_ms, None);
        assert_eq!(report.server_ms, None);
        assert!(!dir.path().join("usir-selfcheck").exists());
    }

    #[test]
    fn the_check_of_the_secrets_leaves_none() {
        let store = MemorySecretStore::new();
        futures::executor::block_on(check_secrets(&store)).unwrap();
        assert!(store.names().is_empty());
    }
}
