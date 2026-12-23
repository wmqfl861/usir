// SPDX-License-Identifier: AGPL-3.0-only

//! The self-check of an app build (G0 item 6): SQLCipher, the SDK's stores
//! and WebRTC, each opened and used once on the device, and on request one
//! HTTPS request to a homeserver. Leaves nothing behind.

use std::fs;
use std::path::Path;

use usir_core::{OsRng, SystemClock, install_tls_provider};
use usir_types::{Clock, Result, Rng, Timestamp, UsirError};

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
    let server_ms = match server {
        Some(url) => {
            let start = clock.now();
            runtime.block_on(usir_matrix::selfcheck::ask_versions(url))?;
            Some(millis_since(&clock, start))
        }
        None => None,
    };

    Ok(SelfcheckReport {
        core_version: env!("CARGO_PKG_VERSION").to_owned(),
        sqlcipher_version: store.cipher_version,
        sqlcipher_provider: store.cipher_provider,
        matrix_device_key: matrix.device_ed25519,
        webrtc_offer_len: p2p.offer_len,
        sqlcipher_ms,
        matrix_ms,
        webrtc_ms,
        server_ms,
    })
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
    use super::*;

    #[test]
    fn selfcheck_passes_on_the_host() {
        let dir = tempfile::tempdir().unwrap();
        let report = run_selfcheck(dir.path(), None).unwrap();
        assert_eq!(report.core_version, env!("CARGO_PKG_VERSION"));
        assert!(!report.sqlcipher_version.is_empty());
        assert!(!report.matrix_device_key.is_empty());
        assert!(report.webrtc_offer_len > 0);
        assert_eq!(report.server_ms, None);
        assert!(!dir.path().join("usir-selfcheck").exists());
    }
}
