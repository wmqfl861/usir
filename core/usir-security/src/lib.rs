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
//! Like every module it depends only on `usir-types`; `usir-core` assembles it.
//! Skeleton by WP0 (0B).
