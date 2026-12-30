// SPDX-License-Identifier: AGPL-3.0-only

//! What the linker is told for Android.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "android") {
        // The calls of `ioctl` in the library go through
        // `core/usir-platform/src/android/entropy.rs`, which says why.
        println!("cargo::rustc-link-arg-cdylib=-Wl,--wrap=ioctl");
        // The list of addresses that Android fills in when it loads the
        // library, in the short form that it reads since version 6: 3 MB less.
        println!("cargo::rustc-link-arg-cdylib=-Wl,--pack-dyn-relocs=android");
    }
}
