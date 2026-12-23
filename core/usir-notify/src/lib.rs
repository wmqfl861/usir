// SPDX-License-Identifier: AGPL-3.0-only

//! Slim core for the notification extension and background services (WP9).
//!
//! WP9 implements here what the iOS notification extension and the Android
//! background service need: fetch the message named in a push by its ID,
//! decrypt it, build the notification and update the badge from the local
//! archive, sharing the stores with the app across processes. Bindings for
//! Swift and Kotlin are generated with UniFFI (or a hand-written C interface
//! if UniFFI does not fit). Memory must stay within the iOS notification
//! extension's limit.
//!
//! Skeleton by WP0 (0B).
