// SPDX-License-Identifier: AGPL-3.0-only

//! Which version of the SDK the stores of a device have the form of, noted
//! beside them.
//!
//! The SDK changes its stores to the form of its own version when it opens
//! them. After an update of the app a push can arrive before the app itself
//! runs again, and [`crate::reader`] must not be the one to change them: it
//! has little time and memory, and the system may end it at any moment. So the
//! app's client notes the version as soon as all of its stores are open, and
//! the reader opens only stores of its own version.

use std::fs;
use std::path::Path;

/// The version of the SDK's crates, which are released together, in
/// `Cargo.lock`. The stores follow it.
const SDK: &str = "matrix-sdk 0.21.0";

/// The file, in the directory of the stores.
const FILE: &str = "sdk-version";

/// Notes that every store in `dir` has the form of this version.
pub(crate) fn note(dir: &Path) {
    if !is_ours(dir) {
        // Without the note there is only no content in the notifications, and
        // the next start of the app tries again.
        let _ = fs::write(dir.join(FILE), SDK);
    }
}

/// Takes the note back: stores are missing in `dir` until the app opens it
/// again, and nobody else is to make them.
pub(crate) fn forget(dir: &Path) {
    // With the note the reader would make them, empty ones.
    let _ = fs::remove_file(dir.join(FILE));
}

/// Whether every store in `dir` has the form of this version.
pub(crate) fn is_ours(dir: &Path) -> bool {
    fs::read_to_string(dir.join(FILE)).is_ok_and(|noted| noted == SDK)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When this fails after an upgrade, `SDK` gets the new version, and
    /// nothing else is to be done.
    #[test]
    fn goes_by_the_version_in_use() {
        let lock = include_str!("../../Cargo.lock");
        let crates = lock.split("[[package]]").filter_map(|entry| {
            let name = entry.split("name = \"").nth(1)?.split('"').next()?;
            let version = entry.split("version = \"").nth(1)?.split('"').next()?;
            Some((name, version))
        });
        let version = SDK.strip_prefix("matrix-sdk ").expect("a version");
        let sdk: Vec<_> = crates.filter(|(name, _)| name.starts_with("matrix-sdk")).collect();
        assert!(sdk.iter().any(|(name, _)| *name == "matrix-sdk-sqlite"));
        for (name, found) in sdk {
            assert_eq!(found, version, "{name}");
        }
    }

    #[test]
    fn only_stores_of_this_version_are_ours() {
        let dir = tempfile::tempdir().expect("a directory");
        assert!(!is_ours(dir.path()));
        for other in ["matrix-sdk 0.19.0", ""] {
            fs::write(dir.path().join(FILE), other).expect("write");
            assert!(!is_ours(dir.path()));
        }
        note(dir.path());
        assert!(is_ours(dir.path()));
        forget(dir.path());
        assert!(!is_ours(dir.path()));
    }
}
