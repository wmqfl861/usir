// SPDX-License-Identifier: AGPL-3.0-only

//! What the phone's system gives the core library natively (WP9), without
//! Dart in between, so that background services and the notification extension
//! get the same as the app.
//!
//! - Android: the system checks the certificates of the servers. Its trust
//!   store and rules are only within reach of Java code, so Kotlin loads the
//!   library (`org.usir.core.CoreLibrary` in `app/rust_builder/`) and hands
//!   over the application context (`android.rs`) before anything else uses it.
//! - iOS: nothing to set up; its certificate checks are a C interface.
//!
//! The native `SecretStore` (C2) comes here next.

#[cfg(target_os = "android")]
mod android;

use usir_types::Result;

/// Fails when the library runs on Android without its Kotlin side, where the
/// first HTTPS connection would panic. Called when the library opens, so that
/// a missing set-up shows at once.
pub fn check_ready() -> Result<()> {
    #[cfg(target_os = "android")]
    if !android::is_ready() {
        return Err(usir_types::UsirError::internal(
            "the Android side is not set up: load the library with org.usir.core.CoreLibrary",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The class the crate rustls-platform-verifier calls on Android is ours
    /// (docs/adr/0016). For a new version of the crate, compare its
    /// `src/verification/android.rs` with the class: name, signature, fields
    /// and status codes. Then change the version here and in the class.
    #[test]
    fn the_android_verifier_is_written_for_the_locked_crate() {
        const VERSION: &str = "0.7.1";
        let core = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

        let lock = std::fs::read_to_string(format!("{core}/Cargo.lock")).unwrap();
        let locked: Vec<&str> = lock
            .split("[[package]]")
            .filter(|package| package.contains("\nname = \"rustls-platform-verifier\"\n"))
            .filter_map(|package| package.lines().find_map(|line| line.strip_prefix("version = ")))
            .collect();
        assert_eq!(locked, [format!("{VERSION:?}")]);

        let class = "app/rust_builder/android/src/main/kotlin/org/rustls/platformverifier/CertificateVerifier.kt";
        let source = std::fs::read_to_string(format!("{core}/../{class}")).unwrap();
        assert!(
            source.contains(&format!("rustls-platform-verifier` {VERSION}")),
            "{class}"
        );
    }

    #[test]
    fn nothing_to_set_up_on_the_host() {
        check_ready().unwrap();
    }
}
