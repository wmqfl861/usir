// SPDX-License-Identifier: AGPL-3.0-only

//! Assembly of the core library (WP3).
//!
//! The only place that knows the real implementations: it creates them,
//! hands every module its interfaces as `Arc<dyn …>` and runs the sync loop.
//! Modules depend only on `usir-types`. The C1 entry object `UsirApp` in
//! `usir-ffi` is a thin layer over what is assembled here.
//!
//! So far it has the real implementations of the basic interfaces
//! ([`SystemClock`], [`OsRng`]), [`install_tls_provider`], the client of the
//! server modules ([`HttpServers`]), the devices ([`MatrixDevices`]),
//! [`puzzle`], and for computers a secret store (`FileSecretStore`); the
//! account on this phone ([`account`]); the login ([`login`]) and the second
//! verification ([`reauth`]); the backup of the new key of a key identity
//! ([`KeyBackup`]); the settings of the phone ([`PhoneFile`]); and what goes
//! on while somebody is logged in ([`online`]): the sync loop, which goes by
//! what the app says about the phone ([`Host`]), the private chats and the
//! communities.

pub mod account;
pub mod backup_files;
pub mod channels;
pub mod content;
mod devices;
mod disk;
pub mod files;
mod host;
mod key_backup;
pub mod login;
pub mod online;
mod phone_file;
mod platform;
pub mod puzzle;
pub mod reauth;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod secret_files;
mod server;
#[cfg(test)]
mod test_phone;

pub use account::Account;
pub use devices::MatrixDevices;
pub use host::Host;
pub use key_backup::{KeyBackup, NewKeyPlace};
pub use online::Online;
pub use phone_file::{Language, PhoneFile, PhoneSettings};
pub use platform::{OsRng, SystemClock, install_tls_provider};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use secret_files::FileSecretStore;
pub use server::HttpServers;
