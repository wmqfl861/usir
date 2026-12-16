// SPDX-License-Identifier: AGPL-3.0-only

//! The Matrix client (WP3; minimal version by 0B).
//!
//! Implements [`usir_types::MatrixGateway`] and [`usir_types::CryptoGateway`]
//! with matrix-sdk 0.20. This is the only crate that may depend on
//! matrix-sdk, ruma or vodozemac (`tools/ci/core_deps.py`), so an SDK upgrade
//! touches nothing else. No SDK type appears in its public interface.
//!
//! The SDK keeps its data in its own SQLite stores, opened with a 32-byte
//! random key from the caller (`SqliteStoreConfig::key`), not a passphrase:
//! a passphrase costs 200,000 rounds of PBKDF2 for each of the four stores
//! on every start.

pub mod selfcheck;
