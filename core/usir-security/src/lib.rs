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
//! So far it has the C7 formats of `contracts/formats/` that freeze at G1:
//!
//! - [`canonical_json`] and [`signing`]: canonical JSON and signatures with a
//!   purpose (`signing.md`);
//! - [`account_id`]: regular and key-identity account IDs (`account-id.md`);
//! - [`seed`] and [`mnemonic`]: identity seeds, their 12-word mnemonics and
//!   the keys they derive (`identity.md`);
//! - [`declaration`]: identity declarations, rotation statements and the
//!   rotation chain (`identity.md`);
//! - [`key_login`]: key-login signatures (`identity.md`);
//! - [`links`]: user links, community links, the migration code and the
//!   hand-back of a third-party login (`links.md`).
//!
//! `tests/vectors.rs` checks all of them against `contracts/testvectors/`.
//!
//! Like every module it depends only on `usir-types`; `usir-core` assembles it.

pub mod account_id;
pub mod b64;
pub mod canonical_json;
pub mod declaration;
pub mod key_login;
pub mod links;
pub mod mnemonic;
pub mod seed;
pub mod signing;
