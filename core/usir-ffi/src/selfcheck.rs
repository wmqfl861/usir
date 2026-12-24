// SPDX-License-Identifier: AGPL-3.0-only

//! The self-check of an app build (G0 item 6): SQLCipher, the SDK's stores,
//! WebRTC and the phone's secret store, each used once on the device, and on
//! request one HTTPS request to a homeserver. Leaves nothing behind but two
//! secrets, for the next self-check.

use std::fs;
use std::path::Path;

use usir_core::{OsRng, SystemClock, install_tls_provider};
use usir_types::secret_store::codes;
use usir_types::{Clock, Result, Rng, SecretAccess, SecretBytes, SecretStore, Timestamp, UsirError};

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
    let secrets_ms = match secret_store() {
        Some(store) => {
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
        core_version: env!("CARGO_PKG_VERSION").to_owned(),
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

/// Two secrets that stay in the store from one self-check to the next, one
/// for each [`SecretAccess`]. What is in them everybody may know.
const KEPT: [(&str, SecretAccess); 2] = [
    ("selfcheck.after_first_unlock", SecretAccess::AfterFirstUnlock),
    ("selfcheck.while_unlocked", SecretAccess::WhileUnlocked),
];

/// Checks the phone's secret store. On the way it finds out whether the
/// secrets of the last self-check are still there, however the user has
/// updated the phone or changed its screen lock since then.
async fn check_secrets(store: &dyn SecretStore) -> Result<()> {
    let kept = SecretBytes::new((0..48).collect());
    for (name, access) in KEPT {
        match store.get(name).await {
            Ok(Some(secret)) if secret == kept => {}
            // The first self-check since the app was installed.
            Ok(None) => store.put_with_access(name, kept.clone(), access).await?,
            // The next one finds it in order again.
            Ok(Some(_)) => {
                store.delete(name).await?;
                return Err(wrong(name));
            }
            Err(e) => {
                if e.code == codes::LOST {
                    store.delete(name).await?;
                }
                return Err(e);
            }
        }
    }
    check_changes(store).await
}

/// Stores a secret as long as the archive's key, replaces it by others with
/// one access and the other, and deletes it, and reads what is there after
/// each step. A step that fails leaves no secret either.
async fn check_changes(store: &dyn SecretStore) -> Result<()> {
    const NAME: &str = "selfcheck";
    let expect = async |step: &str, secret: Option<&SecretBytes>| {
        if store.get(NAME).await?.as_ref() == secret {
            return Ok(());
        }
        Err(wrong(step))
    };
    let stored: Result<()> = async {
        let mut bytes = [0u8; 48];
        for (step, access) in [
            ("storing", SecretAccess::AfterFirstUnlock),
            ("replacing", SecretAccess::AfterFirstUnlock),
            ("a stricter access", SecretAccess::WhileUnlocked),
            ("replacing a strict one", SecretAccess::WhileUnlocked),
            ("the usual access again", SecretAccess::AfterFirstUnlock),
        ] {
            OsRng.fill_bytes(&mut bytes);
            let secret = SecretBytes::new(bytes.to_vec());
            store.put_with_access(NAME, secret.clone(), access).await?;
            expect(step, Some(&secret)).await?;
        }
        Ok(())
    }
    .await;
    let deleted = store.delete(NAME).await;
    stored?;
    deleted?;
    expect("deleting", None).await?;
    store.delete(NAME).await
}

fn wrong(what: &str) -> UsirError {
    UsirError::internal(format!("selfcheck secrets: wrong after {what}"))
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
    use async_trait::async_trait;
    use futures::executor::block_on;
    use usir_testkit::platform::MemorySecretStore;

    use super::*;

    /// Takes secrets and cannot read them again.
    #[derive(Default)]
    struct Unreadable(MemorySecretStore);

    #[async_trait]
    impl SecretStore for Unreadable {
        async fn get(&self, _name: &str) -> Result<Option<SecretBytes>> {
            Err(UsirError::internal("cannot be read"))
        }

        async fn put_with_access(&self, name: &str, secret: SecretBytes, access: SecretAccess) -> Result<()> {
            self.0.put_with_access(name, secret, access).await
        }

        async fn delete(&self, name: &str) -> Result<()> {
            self.0.delete(name).await
        }
    }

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
    fn a_secret_that_cannot_be_read_does_not_stay() {
        let store = Unreadable::default();
        let err = block_on(check_changes(&store)).unwrap_err();
        assert!(err.to_string().contains("cannot be read"));
        assert!(store.0.names().is_empty());
    }

    #[test]
    fn the_next_check_finds_the_secrets_of_the_last_one() {
        let store = MemorySecretStore::new();
        let check = || block_on(check_secrets(&store));
        for _ in 0..2 {
            check().unwrap();
            assert_eq!(store.names(), KEPT.map(|(name, _)| name));
        }
        for (name, access) in KEPT {
            assert_eq!(store.access(name), Some(access));

            // It says so once, and starts anew.
            store.lose(name);
            assert_eq!(check().unwrap_err().code, codes::LOST);
            check().unwrap();
            block_on(store.put_with_access(name, SecretBytes::new(vec![1]), access)).unwrap();
            assert!(check().unwrap_err().to_string().contains(name));
            check().unwrap();
        }

        store.set_locked(true);
        assert_eq!(check().unwrap_err().code, codes::LOCKED);
        store.set_locked(false);
        check().unwrap();
    }
}
