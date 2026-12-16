// SPDX-License-Identifier: AGPL-3.0-only

//! The self-check of an app build (G0 item 6): SQLCipher, the SDK's stores
//! and WebRTC, each opened and used once on the device. Runs without a
//! network and leaves nothing behind.

use std::fs;
use std::path::Path;

use usir_core::{OsRng, install_tls_provider};
use usir_types::{Result, Rng, UsirError};

/// What the self-check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelfcheckReport {
    /// SQLCipher's version.
    pub sqlcipher_version: String,
    /// SQLCipher's crypto provider: `openssl` on Android and Linux,
    /// `commoncrypto` on iOS.
    pub sqlcipher_provider: String,
    /// The public Ed25519 key of the made-up device in the SDK's stores.
    pub matrix_device_key: String,
    /// Length of the WebRTC offer in bytes.
    pub webrtc_offer_len: usize,
}

/// Runs all three checks in a scratch directory under `dir`, with fresh
/// random keys. Blocks the calling thread; call it off the UI thread.
pub fn run_selfcheck(dir: &Path) -> Result<SelfcheckReport> {
    install_tls_provider();
    let scratch = dir.join("usir-selfcheck");
    reset(&scratch)?;
    let report = run(&scratch);
    let cleaned = fs::remove_dir_all(&scratch).map_err(|e| io("clean up", e));
    let report = report?;
    cleaned?;
    Ok(report)
}

fn run(scratch: &Path) -> Result<SelfcheckReport> {
    let mut store_key = [0u8; 32];
    let mut matrix_key = [0u8; 32];
    OsRng.fill_bytes(&mut store_key);
    OsRng.fill_bytes(&mut matrix_key);

    let store = usir_store::selfcheck::selfcheck(scratch, &store_key)?;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| io("start runtime", e))?;
    let matrix_dir = scratch.join("matrix");
    let (matrix, p2p) = runtime.block_on(async {
        let matrix = usir_matrix::selfcheck::selfcheck(&matrix_dir, &matrix_key).await;
        let p2p = usir_p2p::selfcheck::selfcheck().await;
        (matrix, p2p)
    });
    let (matrix, p2p) = (matrix?, p2p?);

    Ok(SelfcheckReport {
        sqlcipher_version: store.cipher_version,
        sqlcipher_provider: store.cipher_provider,
        matrix_device_key: matrix.device_ed25519,
        webrtc_offer_len: p2p.offer_len,
    })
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
        let report = run_selfcheck(dir.path()).unwrap();
        assert!(!report.sqlcipher_version.is_empty());
        assert!(!report.matrix_device_key.is_empty());
        assert!(report.webrtc_offer_len > 0);
        assert!(!dir.path().join("usir-selfcheck").exists());
    }
}
