// SPDX-License-Identifier: AGPL-3.0-only

//! Slim core for the notification extension and background services (WP9).
//!
//! A push says only in which room which event came. [`notice`] looks up the
//! conversation in the archive of the app, fetches that event and decrypts it,
//! and decides how much of it the notification may show. It runs without
//! Flutter and without the app: on iOS in the notification extension, a
//! process of its own with little memory and about 30 seconds for each push,
//! on Android in the background.
//!
//! Whatever goes wrong, the answer is a [`Notice`] with what is known by then
//! and never an error, because the user is to learn that a message came.
//!
//! Swift and Kotlin call it through one function each (`ios.rs`,
//! `android.rs`), with texts in and a text out, the [`Notice`] as JSON; the
//! words for a notification are theirs. The calls are written by hand: for a
//! single function a generated binding would only add a library to load
//! (docs/adr/0023).
//!
//! [`push`] is for the app: it registers the phone with the account's
//! homeserver, so that signals come in the first place. [`connection`] is for
//! a phone that no push service reaches.

#[cfg(target_os = "android")]
mod android;
pub mod connection;
mod entry;
#[cfg(not(target_os = "android"))]
mod ios;
mod notice;
pub mod push;
#[cfg(any(test, all(target_os = "android", debug_assertions)))]
mod stand_in;
pub mod webpush;

pub use notice::{AppData, Kept, Kind, Notice, Outcome, Text, Unread, notice};
