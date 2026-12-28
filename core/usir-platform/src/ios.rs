// SPDX-License-Identifier: AGPL-3.0-only

//! The secrets on iOS: generic passwords in the keychain.

use std::ptr;

use async_trait::async_trait;
use core_foundation::base::{CFType, TCFType as _};
use core_foundation::data::CFData;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::CFString;
use security_framework::access_control::{ProtectionMode, SecAccessControl};
use security_framework::base::Error;
use security_framework::passwords::{PasswordOptions, delete_generic_password_options, generic_password};
use security_framework_sys::item::{kSecAttrAccessControl, kSecValueData};
use security_framework_sys::keychain_item::{SecItemAdd, SecItemUpdate};
use usir_types::constants::APP_ID;
use usir_types::secret_store::codes;
use usir_types::{ErrorKind, Result, SecretAccess, SecretBytes, SecretStore, UsirError};

/// The app group, whose members share the keychain items too:
/// `app/ios/Runner/Runner.entitlements`.
fn app_group() -> String {
    format!("group.{APP_ID}")
}

/// The name the items have in common. iOS keeps them when the app is deleted;
/// `SharedStorage.swift` in `app/rust_builder/` deletes them by this name when
/// it is installed again.
const SERVICE: &str = "org.usir.core";

/// `errSecItemNotFound`. iOS also says this of an item that is damaged, and
/// lets a new one take its place; so nothing here is [`codes::LOST`].
const NOT_FOUND: i32 = -25300;

/// `errSecInteractionNotAllowed`: the phone is locked.
const LOCKED: i32 = -25308;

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

    async fn put_with_access(&self, name: &str, secret: SecretBytes, access: SecretAccess) -> Result<()> {
        in_keychain("store", name, move |item| {
            // It stays on this phone, also when the user moves to a new one.
            let class = match access {
                SecretAccess::AfterFirstUnlock => ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly,
                SecretAccess::WhileUnlocked => ProtectionMode::AccessibleWhenUnlockedThisDeviceOnly,
            };
            let access = SecAccessControl::create_with_protection(Some(class), 0)?;
            store(item, secret.expose(), access)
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
        item.set_access_group(&app_group());
        // Never in the user's iCloud keychain.
        item.set_access_synchronized(Some(false));
        work(item)
    })
    .await
    .map_err(|e| UsirError::internal(format!("{step} a secret: {e}")))?
    .map_err(|e| {
        let message = format!("{step} a secret: {e} ({})", e.code());
        match e.code() {
            LOCKED => UsirError::new(ErrorKind::Unavailable, codes::LOCKED, message),
            _ => UsirError::internal(message),
        }
    })
}

/// Stores `secret` as `item`, in the place of an earlier one if there is one.
///
/// `set_generic_password_options` of the crate would look for the earlier one
/// by its access too, and not find it where that is about to change.
#[allow(unsafe_code, reason = "C functions, which the crate does not offer like this")]
fn store(item: PasswordOptions, secret: &[u8], access: SecAccessControl) -> security_framework::base::Result<()> {
    #[expect(deprecated, reason = "nothing else says what is in it")]
    let mut item = item.query;
    // SAFETY: both are constants of the system.
    let new = unsafe {
        [
            (kSecValueData, CFData::from_buffer(secret).into_CFType()),
            (kSecAttrAccessControl, access.into_CFType()),
        ]
        .map(|(name, value)| (CFString::wrap_under_get_rule(name), value))
    };
    let dictionary = |pairs: &[(CFString, CFType)]| CFDictionary::from_CFType_pairs(pairs);
    let found = dictionary(&item);
    // SAFETY: the dictionaries live until the functions return, and nothing is
    // asked for that they would write to the last pointer.
    let mut status = unsafe { SecItemUpdate(found.as_concrete_TypeRef(), dictionary(&new).as_concrete_TypeRef()) };
    if status == NOT_FOUND {
        item.extend(new);
        status = unsafe { SecItemAdd(dictionary(&item).as_concrete_TypeRef(), ptr::null_mut()) };
    }
    if status == 0 {
        Ok(())
    } else {
        Err(Error::from_code(status))
    }
}
