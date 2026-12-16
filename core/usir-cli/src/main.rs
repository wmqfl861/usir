// SPDX-License-Identifier: AGPL-3.0-only

//! The command-line client (WP3).
//!
//! WP3 builds it on `usir-core`: register and log in, send and receive in
//! channels, scriptable for the G2 end-to-end tests. It uses the Linux
//! `SecretStore` and never ships in the app.

fn main() {
    eprintln!(
        "usir {}: the command-line client is not implemented yet (WP3)",
        env!("CARGO_PKG_VERSION")
    );
}
