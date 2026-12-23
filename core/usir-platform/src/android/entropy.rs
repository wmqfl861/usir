// SPDX-License-Identifier: AGPL-3.0-only

//! Random numbers on kernels older than 3.17, which some phones with Android 7
//! have.
//!
//! HTTPS takes its random numbers from AWS-LC. Where the kernel has no
//! `getrandom`, AWS-LC reads `/dev/urandom`, and before the first time it
//! waits until the kernel counts 256 bits in its pool, as a sign that the pool
//! was filled since the phone started. These kernels take from that count
//! whatever anyone reads from `/dev/urandom`, as every new process does, so it
//! can stay below 256 for minutes, and the first connection with it (#635).
//!
//! AWS-LC asks for the count through `ioctl` of the C library
//! (`crypto/rand_extra/urandom.c`), so `core/usir-ffi/build.rs` links the calls
//! of `ioctl` in the core library to [`__wrap_ioctl`]. It answers that question
//! as soon as `/dev/random` can be read, from 64 bits on, by which the
//! getrandom crate and libsodium tell that the pool was filled. Every other
//! call goes on to the system. ADR 0016 says what this gives up.

#![allow(unsafe_code, reason = "takes the place of a function of the C library")]

use std::ffi::{c_int, c_void};

/// `RNDGETENTCNT` of `<linux/random.h>`.
const BITS_IN_THE_POOL: c_int = 0x8004_5200_u32.cast_signed();

/// As many as AWS-LC waits for.
const ENOUGH: c_int = 256;

unsafe extern "C" {
    /// `ioctl` of the system.
    fn __real_ioctl(fd: c_int, request: c_int, ...) -> c_int;
}

/// Stands in for `ioctl(fd, request, argument)`; on the processors of Android
/// a function sees no difference between this and `ioctl(fd, request, ...)`.
///
/// # Safety
///
/// As for `ioctl`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wrap_ioctl(fd: c_int, request: c_int, argument: *mut c_void) -> c_int {
    // The crate waits for `/dev/random` before its first random number.
    if request == BITS_IN_THE_POOL && getrandom::fill(&mut [0]).is_ok() {
        // SAFETY: this request comes with a pointer to an int for the answer.
        unsafe { argument.cast::<c_int>().write(ENOUGH) };
        return 0;
    }
    // SAFETY: passed on as it came.
    unsafe { __real_ioctl(fd, request, argument) }
}
