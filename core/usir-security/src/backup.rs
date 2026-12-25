// SPDX-License-Identifier: AGPL-3.0-only

//! Backup files, `usir-backup-v1` (contracts/formats/backup.md), and the
//! same content as two phones hand it over face to face.
//!
//! From the outside in: [`mod@file`] has the header, the password and the
//! encrypted chunks, [`tar`] the tar file inside, and [`body`] its items:
//! whose backup it is, the seed and the secrets, room keys, the archive and
//! the [`files`] of its messages.
//! [`origin`] tells who wrote a backup, which decides what may be imported:
//! the password proves nothing, because the writer of a file chooses it.
//!
//! The key file of a key identity is a backup too, of the identity alone: a
//! [`body::Front`] without secrets, and nothing after it.
//!
//! None of these reads or writes files, the network or the archive. A reader
//! is given bytes as they come and hands out one entry at a time, a writer
//! the other way round, so a backup of any size takes little memory and its
//! plaintext never reaches the disk.
//!
//! [`export`] and [`import`] put them together with the archive and the keys
//! of this phone, step by step: whoever has the file or the connection reads
//! and writes the bytes. [`rows`] turns the lines of a backup into rows of the
//! archive and back.

use std::fmt;

use usir_types::{ErrorKind, UsirError};

use crate::password::OutOfMemory;

pub mod body;
pub mod export;
pub mod file;
pub mod files;
pub mod import;
pub mod origin;
pub mod rows;
pub mod tar;

/// Error codes of backup files.
pub mod codes {
    /// The file is no backup file of this app (`InvalidInput`).
    pub const NOT_A_BACKUP: &str = "USIR_BACKUP_NOT_A_BACKUP";
    /// The password is wrong (`InvalidInput`). A file whose first bytes were
    /// changed looks the same.
    pub const WRONG_PASSWORD: &str = "USIR_BACKUP_WRONG_PASSWORD";
    /// The file is not complete or was changed (`InvalidInput`).
    pub const DAMAGED: &str = "USIR_BACKUP_DAMAGED";
    /// The password fits, and the file holds something that no version of
    /// this app writes (`InvalidInput`).
    pub const MALFORMED: &str = "USIR_BACKUP_MALFORMED";
    /// A newer version of the app wrote the file: update the app
    /// (`Unsupported`).
    pub const NEWER_FORMAT: &str = "USIR_BACKUP_NEWER_FORMAT";
    /// The phone did not have the memory that the password of a file takes
    /// (`Unavailable`). Closing other apps can help.
    pub const NO_MEMORY: &str = "USIR_BACKUP_NO_MEMORY";
    /// The backup cannot be imported into the account that is logged in here,
    /// only read (`Forbidden`), see [`Origin::Unknown`](super::origin::Origin).
    pub const NOT_OWN: &str = "USIR_BACKUP_NOT_OWN";
    /// The file holds no key of a key identity (`NotFound`).
    pub const NO_KEY: &str = "USIR_BACKUP_NO_KEY";
    /// The phone has no space for all pictures, voice messages and files of
    /// the backup (`Conflict`). Everything else of it is here.
    pub const FILES_DO_NOT_FIT: &str = "USIR_BACKUP_FILES_DO_NOT_FIT";
    /// The password will not do for a new file (`InvalidInput`).
    pub const PASSWORD_WEAK: &str = "USIR_SECURITY_PASSWORD_WEAK";
}

/// Why a backup cannot be read, or cannot be read any further. What was read
/// before stays usable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupError {
    /// Not a backup file.
    NotABackup,
    /// A newer format of backup files: the user should update the app.
    NewerFormat,
    /// Parameters for Argon2id that a reader does not accept.
    BadParams,
    /// Another password, or the header was changed.
    WrongPassword,
    /// The file is incomplete, or it was changed.
    Damaged,
    /// The file is authentic, but not written as the format says.
    Malformed,
    /// A later version of the content: the user should update the app.
    UnsupportedVersion,
    /// The phone does not have the memory that the file asks for.
    OutOfMemory,
}

impl BackupError {
    /// The reason code of the format and of `contracts/testvectors/backup/`.
    /// `out_of_memory` is about the phone and has no test vector.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotABackup => "not_a_backup",
            Self::NewerFormat => "newer_format",
            Self::BadParams => "bad_params",
            Self::WrongPassword => "wrong_password",
            Self::Damaged => "damaged",
            Self::Malformed => "malformed",
            Self::UnsupportedVersion => "unsupported_version",
            Self::OutOfMemory => "out_of_memory",
        }
    }
}

impl From<OutOfMemory> for BackupError {
    fn from(_: OutOfMemory) -> Self {
        Self::OutOfMemory
    }
}

impl fmt::Display for BackupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for BackupError {}

impl From<BackupError> for UsirError {
    fn from(error: BackupError) -> Self {
        let (kind, code) = match error {
            BackupError::NotABackup => (ErrorKind::InvalidInput, codes::NOT_A_BACKUP),
            BackupError::WrongPassword => (ErrorKind::InvalidInput, codes::WRONG_PASSWORD),
            // The user can do the same about a header that this app does not
            // write as about a file that was cut short.
            BackupError::BadParams | BackupError::Damaged => (ErrorKind::InvalidInput, codes::DAMAGED),
            BackupError::Malformed => (ErrorKind::InvalidInput, codes::MALFORMED),
            BackupError::NewerFormat | BackupError::UnsupportedVersion => (ErrorKind::Unsupported, codes::NEWER_FORMAT),
            BackupError::OutOfMemory => (ErrorKind::Unavailable, codes::NO_MEMORY),
        };
        Self::new(kind, code, format!("the backup cannot be read: {error}"))
    }
}
