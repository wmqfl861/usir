// SPDX-License-Identifier: AGPL-3.0-only

//! The Matrix client (WP3; minimal version by 0B).
//!
//! [`MatrixClient`] implements [`usir_types::MatrixGateway`],
//! [`usir_types::CryptoGateway`] and [`usir_types::Pushers`] with matrix-sdk
//! 0.21. This is the only crate that may depend on matrix-sdk, ruma or
//! vodozemac (`tools/ci/core_deps.py`), so an SDK upgrade touches nothing
//! else. No SDK type appears in its public interface; event contents are JSON.
//!
//! The SDK keeps its data in its own SQLite stores, opened with a 32-byte
//! random key from the caller (`SqliteStoreConfig::key`), not a passphrase:
//! a passphrase costs 200,000 rounds of PBKDF2 for each of the four stores
//! on every start, and the choice cannot change without migrating the stores.
//!
//! What this minimal version does:
//! - login with a login token and the device ID of the same login result,
//!   restoring a saved session, one sync at a time with the items passed to
//!   every subscriber;
//! - encrypted rooms (on by default), invites, joining (also by a public or
//!   restricted join rule), knocking, leaving, kicks and bans, state events
//!   and the whole current state of a room, room messages, room account
//!   data;
//! - profile fields: reading any account's (extended profiles, Matrix
//!   1.16), writing and deleting the account's own;
//! - one event by its ID, decrypted when this device can, and page by page
//!   the events that a sync left out of a room's timeline;
//! - telling when the server has deleted a room, which no sync says;
//! - exporting the Megolm sessions of chosen events for a report;
//! - encrypted to-device messages to chosen devices, the devices of an
//!   account;
//! - cross-signing as a separate step that never resets an existing
//!   identity, and the cross-signing state of this and other accounts;
//! - secret storage and recovery (`m.secret_storage`): setting it up with a
//!   passphrase or recovery key, restoring the cross-signing keys and the
//!   backup key on a new device, changing the secret, a new key backup
//!   version, restoring the room keys of the key backup, and the app's own
//!   secrets such as the record key of C7;
//! - resetting cross-signing with a second verification (the Matrix UIA
//!   stage `org.usir.reauth` of C3), and dropping the outbound room keys;
//! - the steps of a key rotation (C7), with the pause that holds back what
//!   the holder of the old seed could use, and the old key backups taken
//!   over at its end (`docs/adr/0015-key-rotation.md`);
//! - the account's private keys and the room keys, out for a backup file and
//!   in from one (C7 `backup.md`);
//! - verifying a new device with one that holds the account's keys, by the
//!   emoji that both show, after which the new one gets the keys.
//!
//! Secret storage is read and written in its account data directly, with
//! the SDK's cryptography, rather than through the SDK's `SecretStore`
//! (`src/recovery.rs` gives the reasons): every key description is checked
//! for parameters that keep the key derivation short before anything is
//! derived from a secret, and keys are restored only when they are the
//! account's current ones on the server. The SDK derives a passphrase key
//! in 2 seconds in a debug build, so `core/Cargo.toml` builds the hash
//! crates optimized also there.
//!
//! No request is retried inside the SDK (`RequestConfig::disable_retry`):
//! its own retries wait up to 15 minutes on the real clock, while the
//! caller retries with its [`usir_types::Clock`] and can show what is
//! pending. The requests go with an HTTP client of ours, which finds out that
//! a connection is dead, and with which a sync that waits can be given up
//! (`src/http.rs`).
//!
//! It never sends read receipts or typing notices. Synapse 1.167.0 sends an
//! extra push with the unread count whenever a receipt changes the number of
//! rooms with unread messages, private receipts included, and the push
//! gateway must never see that count (`docs/status/wp0.md`).
//!
//! Keys of encrypted messages go only to devices their owner cross-signed
//! ([`KeyRecipients::CrossSignedDevices`]). A second device of the same
//! account therefore sends and receives nothing encrypted until it is signed,
//! which it does itself once it has the account's private keys: from secret
//! storage, from a file, or from the first device, which signs it then
//! ([`usir_types::verification`]). A plain invite
//! hands over no keys of earlier messages; a history invite hands over a
//! key bundle (MSC4268) with only the sessions this device saw used since
//! the caller's cutoff (`docs/adr/0009-history-key-bundles.md`).
//!
//! On top of that, the key rule of each room ([`usir_types::matrix::KeyRule`])
//! decides which accounts get its room keys, in two steps inside the SDK's
//! stores (`docs/adr/0008-key-recipient-rules.md`): the state store lists
//! only the rule's accounts as the room's members when the SDK picks the
//! recipients of a room key, and the crypto store refuses to save a room key
//! that is about to go to any other device, so nothing is sent then. The
//! member list the caller reads comes from the member events and is not
//! narrowed.
//!
//! The client builds matrix-sdk's `BaseClient` itself and gives it to the
//! SDK's builder, to keep a way to the crypto machine: a switch and an import
//! there have no counterpart in the SDK's client. The builder's method for it
//! is public but hidden from its documentation, so check it with every
//! upgrade.
//!
//! Still to do by WP3: see the list in [`usir_types::matrix`]; also the
//! trust requirement for decrypting (now the SDK's default, which decrypts
//! messages from unsigned devices too), refresh tokens and reporting changed
//! tokens to the caller.
//!
//! Beside the client, [`MatrixReader`] reads one event for a notification,
//! from another process if need be, and changes nothing in the stores.
//! [`MatrixWatch`] hears that there is one, on a phone that no push service
//! reaches, and [`MatrixPushers`] registers a phone that one does reach.
//!
//! The integration tests run the Matrix conformance suite against the local
//! development server: `tools/dev/env.sh up`, then
//! `cargo test --workspace --features usir-matrix/devserver --test devserver`.

// The futures of matrix-sdk have more inside one another than the usual 128.
#![recursion_limit = "256"]

mod client;
mod convert;
mod error;
mod given_keys;
mod held;
mod history;
mod http;
mod ignoring;
mod key_rooms;
mod key_rules;
mod lists;
mod media;
mod mend;
mod missing_keys;
mod outdated;
mod pause;
mod push_rules;
mod pushers;
mod reader;
mod recovery;
mod request;
mod reset;
mod room_keys;
mod rotation;
pub mod selfcheck;
mod senders;
mod store_version;
mod stores;
mod syncs;
mod taking_in;
mod uia;
mod verification;
mod watch;

pub use client::{FEW_EVENTS, KeyRecipients, MatrixClient, MatrixConfig};
pub use mend::mend;
pub use pushers::MatrixPushers;
pub use reader::MatrixReader;
pub use recovery::generate_recovery_key;
pub use request::Requests;
pub use watch::MatrixWatch;
