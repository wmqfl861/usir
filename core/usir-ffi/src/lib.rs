// SPDX-License-Identifier: AGPL-3.0-only

//! The C1 interface for the Flutter app.
//!
//! Step 2 of 0B adds the entry object `UsirApp`, the data models, the
//! streams and the Dart bindings generated with flutter_rust_bridge 2.13.0;
//! the defining work packages then fill in one file per interface object
//! under `src/api/`. Owned by wp0 until 0B is done, then by WP3.
//!
//! For now it links the three libraries that every app build must carry and
//! runs their [`selfcheck`].

pub mod selfcheck;
