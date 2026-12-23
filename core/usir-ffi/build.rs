// SPDX-License-Identifier: AGPL-3.0-only

//! On Android the calls of `ioctl` in the library go through
//! `core/usir-platform/src/android/entropy.rs`, which says why.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "android") {
        println!("cargo::rustc-link-arg-cdylib=-Wl,--wrap=ioctl");
    }
}
