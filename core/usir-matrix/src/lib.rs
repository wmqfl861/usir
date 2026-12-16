// SPDX-License-Identifier: AGPL-3.0-only

//! The Matrix client (WP3; minimal version by 0B).
//!
//! [`MatrixClient`] implements [`usir_types::MatrixGateway`] and
//! [`usir_types::CryptoGateway`] with matrix-sdk 0.20. This is the only crate
//! that may depend on matrix-sdk, ruma or vodozemac (`tools/ci/core_deps.py`),
//! so an SDK upgrade touches nothing else. No SDK type appears in its public
//! interface; event contents are JSON.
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
//! - encrypted rooms (on by default), invites, joining, leaving, state
//!   events, room messages, room account data;
//! - encrypted to-device messages to chosen devices, the devices of an
//!   account;
//! - cross-signing as a separate step that never resets an existing
//!   identity, and the cross-signing state of this and other accounts.
//!
//! It never sends read receipts or typing notices. Synapse 1.167.0 sends an
//! extra push with the unread count whenever a receipt changes the number of
//! rooms with unread messages, private receipts included, and the push
//! gateway must never see that count (`docs/status/wp0.md`).
//!
//! Keys of encrypted messages go only to devices their owner cross-signed
//! ([`KeyRecipients::CrossSignedDevices`]). A second device of the same
//! account therefore sends and receives nothing encrypted until it is
//! verified, which comes with WP4's device verification. Inviting does not
//! hand over the keys of earlier messages.
//!
//! Still to do by WP3: see the list in [`usir_types::matrix`]; also the
//! trust requirement for decrypting (now the SDK's default, which decrypts
//! messages from unsigned devices too), refresh tokens and reporting changed
//! tokens to the caller.
//!
//! The integration tests run the Matrix conformance suite against the local
//! development server: `tools/dev/env.sh up`, then
//! `cargo test --workspace --features usir-matrix/devserver --test devserver`.

mod client;
mod convert;
mod error;
pub mod selfcheck;

pub use client::{KeyRecipients, MatrixClient, MatrixConfig};
