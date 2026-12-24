// SPDX-License-Identifier: AGPL-3.0-only

//! [`FileSecretStore`]: secrets on a computer.

use std::fs;
use std::io;
use std::path::PathBuf;

use async_trait::async_trait;
use tokio::sync::Mutex;
use usir_types::{Result, SecretAccess, SecretBytes, SecretStore};

use crate::disk::{blocking, replace};

/// A [`SecretStore`] for the command line client and for tests on a computer,
/// where nothing better is at hand: every secret is a file that only this
/// user can read. Whoever can read the user's files can read them, at any
/// time: it does not matter which [`SecretAccess`] one has. Phones have
/// secure storage of their own (`usir-platform`), and this one is not built
/// for them.
pub struct FileSecretStore {
    dir: PathBuf,
    /// Held while something is changed: two that replace the same file would
    /// get in each other's way.
    changing: Mutex<()>,
}

impl FileSecretStore {
    /// Secrets in the directory `dir`, which the first one makes.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            changing: Mutex::default(),
        }
    }

    /// Any name becomes one that a file can have, also where files do not
    /// tell capitals from small letters.
    fn path(&self, name: &str) -> PathBuf {
        let name: String = name.bytes().map(|b| format!("{b:02x}")).collect();
        self.dir.join(name + ".secret")
    }
}

#[async_trait]
impl SecretStore for FileSecretStore {
    async fn get(&self, name: &str) -> Result<Option<SecretBytes>> {
        let path = self.path(name);
        blocking("read a secret", move || match fs::read(path) {
            Ok(secret) => Ok(Some(SecretBytes::new(secret))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        })
        .await
    }

    async fn put_with_access(&self, name: &str, secret: SecretBytes, _: SecretAccess) -> Result<()> {
        let _changing = self.changing.lock().await;
        let (dir, path) = (self.dir.clone(), self.path(name));
        blocking("store a secret", move || {
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.recursive(true).create(dir)?;
            replace(&path, secret.expose())
        })
        .await
    }

    async fn delete(&self, name: &str) -> Result<()> {
        let _changing = self.changing.lock().await;
        let path = self.path(name);
        blocking("delete a secret", move || match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret(bytes: &[u8]) -> SecretBytes {
        SecretBytes::new(bytes.to_vec())
    }

    #[tokio::test]
    async fn secrets_stay_until_they_are_deleted() {
        let data = tempfile::tempdir().unwrap();
        let dir = data.path().join("secrets");
        let store = FileSecretStore::new(&dir);
        assert!(store.get("archive.0123").await.unwrap().is_none());
        store.delete("archive.0123").await.unwrap();
        // Names that one file system or another would mix up.
        for (name, value) in [("a.key", "1"), ("A.key", "2"), ("a.new", "3"), ("../a", "4"), ("", "5")] {
            store.put(name, secret(b"before")).await.unwrap();
            store.put(name, secret(value.as_bytes())).await.unwrap();
        }
        let again = FileSecretStore::new(&dir);
        for (name, value) in [("a.key", "1"), ("A.key", "2"), ("a.new", "3"), ("../a", "4"), ("", "5")] {
            let kept = again.get(name).await.unwrap().unwrap();
            assert_eq!(kept.expose(), value.as_bytes(), "{name}");
        }
        again.delete("a.key").await.unwrap();
        assert!(store.get("a.key").await.unwrap().is_none());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);
        assert_eq!(fs::read_dir(data.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn nobody_else_can_read_them() {
        use std::os::unix::fs::PermissionsExt as _;

        let data = tempfile::tempdir().unwrap();
        let dir = data.path().join("secrets");
        FileSecretStore::new(&dir).put("key", secret(b"1")).await.unwrap();
        let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        for file in fs::read_dir(&dir).unwrap() {
            assert_eq!(mode(&file.unwrap().path()), 0o600);
        }
    }
}
