// SPDX-License-Identifier: AGPL-3.0-only

//! The files of messages, the pictures, voice messages and others: what a
//! message says about them, how they get from the servers into the archive of
//! the phone, and what goes out of a picture that the user sends
//! (docs/adr/0038). The channels and the direct chats both use this.
//!
//! - [`content`]: what a message says about its files.
//! - [`cipher`]: the encryption of files in encrypted rooms.
//! - [`picture`]: what the bytes of a picture say about it.
//! - [`here`]: the files that are on this phone.
//! - [`Media`]: brings those that are not, takes in what the user sends, and
//!   has it on the server.
//! - [`image`]: an image that the user sends. [`bare`] leaves out of it what
//!   nobody needs to show it, [`orientation`] knows how it has to be turned,
//!   and [`pixels`] makes it smaller.

pub mod bare;
pub mod cipher;
mod claims;
pub mod content;
mod expected;
pub mod here;
pub mod image;
mod intake;
mod media;
mod names;
pub mod orientation;
pub mod picture;
pub mod pixels;
mod upload;

pub use self::expected::{Expected, Progress, State};
pub use self::intake::{NewFile, TakenIn};
pub use self::media::{Media, Parts};

/// Error codes of this crate.
pub mod codes {
    /// What came from the server is not the file that the message is about.
    /// Asking again helps when it got damaged on its way only.
    pub const NOT_AS_SENT: &str = "USIR_FILE_NOT_AS_SENT";
    /// The user has chosen a file without anything in it. No server takes it.
    pub const EMPTY: &str = "USIR_FILE_EMPTY";
}
