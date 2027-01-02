// SPDX-License-Identifier: AGPL-3.0-only

//! The local archive in one SQLCipher database (WP3).
//!
//! [`SqlArchive`] implements [`usir_types::Archive`]: conversations,
//! messages, windows of a timeline, unread counts, settings, the records of
//! the modules, the files of messages, the changes of every commit, and the
//! export and import of a backup. Its tables have the names of their module in front, and each
//! module brings its own upgrade scripts.
//! The key comes only through [`usir_types::SecretStore`]. See
//! `docs/adr/0014-local-archive.md` for the choices behind it, and
//! `docs/adr/0038-files-of-messages.md` for the files, which lie beside the
//! database.
//!
//! The archive and the SDK's stores link the same SQLite: there is exactly
//! one `libsqlite3-sys` in the build (`tools/ci/core_deps.py`), compiled as
//! SQLCipher. The SDK's own databases are plain SQLite files whose contents
//! the SDK encrypts itself.

mod archive;
mod chunks;
mod claim;
mod connection;
mod migrate;
pub mod selfcheck;
mod worker;

pub use archive::{ArchiveConfig, LostMessage, Paused, Repaired, SqlArchive};
