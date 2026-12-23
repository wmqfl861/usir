// SPDX-License-Identifier: AGPL-3.0-only

//! Logging in.

/// Client codes of a login, never sent by a server. Those of finding the
/// server are in [`usir_types::server_api::codes`].
pub mod codes {
    /// What the user typed is no address that a code can be sent to.
    pub const ADDRESS_INVALID: &str = "USIR_LOGIN_ADDRESS_INVALID";
    /// The login is for another account than the one on this phone.
    pub const OTHER_ACCOUNT: &str = "USIR_LOGIN_OTHER_ACCOUNT";

    /// Every code of this module.
    pub const ALL: &[&str] = &[ADDRESS_INVALID, OTHER_ACCOUNT];
}
