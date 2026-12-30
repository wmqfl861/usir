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
//!   has it on the server. The direct chats use the latter as
//!   [`usir_types::Uploads`].
//! - [`image`]: an image that the user sends. [`bare`] leaves out of it what
//!   nobody needs to show it, and [`profile`] out of what its colours mean,
//!   [`orientation`] knows how it has to be turned, and [`pixels`] makes it
//!   smaller.

mod avatar;
pub mod bare;
pub mod cipher;
mod claims;
pub mod content;
mod direct;
mod expected;
pub mod here;
pub mod image;
mod intake;
mod media;
mod names;
pub mod orientation;
pub mod picture;
pub mod pixels;
pub mod profile;
mod upload;

pub use self::avatar::Avatar;
pub use self::expected::{Expected, Progress, State};
pub use self::intake::{NewFile, TakenIn, VOICE_TYPE};
pub use self::media::{Media, Parts};

/// Error codes of this crate.
pub mod codes {
    pub use usir_types::content::codes::NOT_AS_SENT;

    /// The user has chosen a file without anything in it. No server takes it.
    pub const EMPTY: &str = "USIR_FILE_EMPTY";
}
