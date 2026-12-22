// SPDX-License-Identifier: AGPL-3.0-only

//! Backup files, `usir-backup-v1` (contracts/formats/backup.md), and the
//! same content as two phones hand it over face to face.
//!
//! From the outside in: [`mod@file`] has the header, the password and the
//! encrypted chunks, [`tar`] the tar file inside, and [`body`] its items:
//! whose backup it is, the seed and the secrets, room keys and the archive.
//! [`origin`] tells who wrote a backup, which decides what may be imported:
//! the password proves nothing, because the writer of a file chooses it.
//!
//! The key file of a key identity is a backup too, of the identity alone: a
//! [`body::Front`] without secrets, and nothing after it.
//!
//! Nothing here reads or writes files, the network or the archive. A reader
//! is given bytes as they come and hands out one entry at a time, a writer
//! the other way round, so a backup of any size takes little memory and its
//! plaintext never reaches the disk.

use std::fmt;

use crate::password::OutOfMemory;

pub mod body;
pub mod file;
pub mod origin;
pub mod tar;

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
