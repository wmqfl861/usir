// SPDX-License-Identifier: AGPL-3.0-only

//! The local archive in one SQLCipher database (WP3).
//!
//! WP3 implements [`usir_types::Archive`] here: tables prefixed per module,
//! each module with its own upgrade scripts run by the migrator,
//! transactions, change subscriptions, windows of a timeline, unread counts,
//! drafts, settings, encrypted attachments, export and import for backups and
//! opening an archive read-only. The database key comes only through
//! [`usir_types::SecretStore`].
//!
//! The archive and the SDK's stores link the same SQLite: there is exactly
//! one `libsqlite3-sys` in the build (`tools/ci/core_deps.py`), compiled as
//! SQLCipher. The SDK's own databases are plain SQLite files whose contents
//! the SDK encrypts itself.
//!
//! Until then this crate only has the [`selfcheck`] run by the app builds.

pub mod selfcheck;
