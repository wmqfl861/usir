// SPDX-License-Identifier: AGPL-3.0-only

//! Key identities.
//!
//! Defined by WP4: signing with a key identity, creating and checking
//! identity claims, the result of checking a contact's identity, and the
//! longest rotation chain seen for every root ID.
//!
//! WP4 also keeps the record key here: 32 random bytes, stored in the local
//! archive and, as `org.usir.record_key`, in Matrix secret storage. Through
//! this interface WP4 provides sealing and unsealing of encrypted records in
//! the `usir-sealed-v1` format (C7); WP5 uses it for the peer record of every
//! direct chat (`org.usir.dm.peer`, C4).
//!
//! 0B only declares the interface; WP4 adds the methods and the fake in
//! `usir_testkit::identity`.

/// Key identities, identity claims and encrypted records.
pub trait IdentityProvider: Send + Sync {}
