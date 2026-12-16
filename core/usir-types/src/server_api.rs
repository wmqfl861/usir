// SPDX-License-Identifier: AGPL-3.0-only

//! The U社 server modules.
//!
//! Defined by WP3: a typed client for the `/_usir` HTTP interfaces (C3),
//! generated from the OpenAPI files in `contracts/http/` and wrapped thinly.
//! Errors keep the server's error codes from `contracts/errors/`.
//!
//! 0B only declares the interface. Until WP3 adds the methods, tests log in
//! through the development login client in `usir_testkit` (from PR-B on).

/// Typed client for `/_usir/client/v1`.
pub trait ServerApi: Send + Sync {}
