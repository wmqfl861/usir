// SPDX-License-Identifier: AGPL-3.0-only

//! The secrets on iOS: generic passwords in the keychain.

use async_trait::async_trait;
use security_framework::access_control::{ProtectionMode, SecAccessControl};
use security_framework::passwords::{
    PasswordOptions, delete_generic_password_options, generic_password, set_generic_password_options,
};
use usir_types::{Result, SecretBytes, SecretStore, UsirError};

/// The app group, whose members share the keychain items too:
/// `app/ios/Runner/Runner.entitlements`.
const GROUP: &str = "group.org.usir.app";

/// The name the items have in common. iOS keeps them when the app is deleted;
/// `SharedStorage.swift` in `app/rust_builder/` deletes them by this name when
/// it is installed again.
const SERVICE: &str = "org.usir.core";

/// `errSecItemNotFound`.
const NOT_FOUND: i32 = -25300;

pub(crate) struct Keychain;

#[async_trait]
impl SecretStore for Keychain {
    async fn get(&self, name: &str) -> Result<Option<SecretBytes>> {
        in_keychain("read", name, |item| match generic_password(item) {
            Ok(secret) => Ok(Some(SecretBytes::new(secret))),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(e),
        })
        .await
    }

    async fn put(&self, name: &str, secret: SecretBytes) -> Result<()> {
        in_keychain("store", name, move |mut item| {
            // Readable once the user has unlocked the phone after a restart,
            // because notifications need the archive while it is locked. It
            // stays on this phone, also when the user moves to a new one.
            let class = ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly;
            item.set_access_control(SecAccessControl::create_with_protection(Some(class), 0)?);
            set_generic_password_options(secret.expose(), item)
        })
        .await
    }

    async fn delete(&self, name: &str) -> Result<()> {
        in_keychain("delete", name, |item| match delete_generic_password_options(item) {
            Err(e) if e.code() == NOT_FOUND => Ok(()),
            other => other,
        })
        .await
    }
}

/// Runs `work` on a thread that may wait for the keychain, another process.
async fn in_keychain<T, F>(step: &'static str, name: &str, work: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce(PasswordOptions) -> security_framework::base::Result<T> + Send + 'static,
{
    let name = name.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut item = PasswordOptions::new_generic_password(SERVICE, &name);
        item.set_access_group(GROUP);
        // Never in the user's iCloud keychain.
        item.set_access_synchronized(Some(false));
        work(item)
    })
    .await
    .map_err(|e| UsirError::internal(format!("{step} a secret: {e}")))?
    .map_err(|e| UsirError::internal(format!("{step} a secret: {e} ({})", e.code())))
}
