// SPDX-License-Identifier: AGPL-3.0-only

//! Key identities and the protection of an account (WP4).
//!
//! WP4 implements here: key identities with their seeds, signatures and
//! rotation chains; identity claims and checking a contact's identity; the
//! record key and sealing of encrypted records (`usir-sealed-v1`, C7), offered
//! to other modules as [`usir_types::IdentityProvider`]; device verification;
//! the recovery key and recovery password; backup files (`usir-backup-v1`)
//! and face-to-face migration.
//!
//! So far it has these C7 formats of `contracts/formats/`:
//!
//! - [`canonical_json`] and [`signing`]: canonical JSON and signatures with a
//!   purpose (`signing.md`);
//! - [`account_id`]: regular and key-identity account IDs (`account-id.md`);
//! - [`seed`] and [`mnemonic`]: identity seeds, their 12-word mnemonics and
//!   the keys they derive (`identity.md`);
//! - [`declaration`]: identity declarations, rotation statements and the
//!   rotation chain (`identity.md`);
//! - [`own_chain`]: this device's own rotation chain, and where a restored
//!   phone reads it (`identity.md`);
//! - [`rotation_proof`]: the proof of possession of a new key that goes with
//!   a rotation to the server (`identity.md`);
//! - [`key_login`] and [`key_reauth`]: the signatures of a key login and of a
//!   second verification, which never pass for each other (`identity.md`);
//! - [`oidc_nonce`]: the nonces of Google and Apple logins and second
//!   verifications (`oidc-nonce.md`);
//! - [`links`]: user links, community links, the migration code and the
//!   hand-back of a third-party login (`links.md`);
//! - [`sealed`] and [`record_key`]: the record key, and encrypted records,
//!   `usir-sealed-v1` (`sealed-record.md`);
//! - [`backup`] and [`password`]: backup files, `usir-backup-v1`, and who
//!   wrote one (`backup.md`).
//!
//! [`migration`] sends the content of a backup from the old phone to the new
//! one, face to face (`docs/protocol/wp4-migration.md`).
//!
//! On them stands [`provider`], the [`usir_types::IdentityProvider`] of a
//! signed-in device. [`stored_key`] has the key while there is none: for
//! signing up, logging in and logging out. [`quiz`] asks for some of its words.
//!
//! Every signed object is checked in the order its format gives, starting
//! with the same three steps: an object within the limits of canonical JSON,
//! its `ctx`, and `unsupported_version` for a later version. Where the JSON
//! text is at hand, the `*_text` functions read it strictly first.
//!
//! `tests/vectors.rs` and `tests/backup.rs` check all of them against
//! `contracts/testvectors/`.
//!
//! Like every module it depends only on `usir-types`; `usir-core` assembles it.

pub mod account_id;
pub mod b64;
pub mod backup;
mod contacts;
pub mod declaration;
mod key_history;
pub mod key_login;
pub mod key_reauth;
pub mod links;
pub mod migration;
pub mod mnemonic;
pub mod oidc_nonce;
mod own;
pub mod own_chain;
pub mod password;
pub mod provider;
pub mod quiz;
pub mod record_key;
pub mod rotation_proof;
pub mod sealed;
pub mod seed;
mod signed;
pub mod signing;
mod standing;
mod storage_keys;
pub mod stored_key;

/// Canonical JSON. It is in `usir-types`, because `usir-matrix` reads the
/// transition secret of a key rotation with it too.
pub use usir_types::canonical_json;
