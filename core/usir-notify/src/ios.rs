// SPDX-License-Identifier: AGPL-3.0-only

//! The way in from Swift. `app/rust_builder/ios/Core/UsirNotice.h` declares
//! these functions, and `Notice.swift` beside it calls them.

#![allow(unsafe_code, reason = "a C interface")]

use std::ffi::{CStr, CString, c_char};

use crate::entry::notice_json;

/// The notice for `event` of `room`, as JSON; see [`crate::Notice`]. The
/// caller gives the text back with [`usir_notice_free`].
///
/// # Safety
///
/// `data_dir`, `room` and `event` point to texts that end with a zero byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn usir_notice(
    data_dir: *const c_char,
    room: *const c_char,
    event: *const c_char,
    limit_ms: u32,
) -> *mut c_char {
    // SAFETY: the caller's part, see above.
    let text = |text| unsafe { CStr::from_ptr(text) }.to_string_lossy();
    let json = notice_json(&text(data_dir), &text(room), &text(event), limit_ms);
    // JSON never has a zero byte.
    CString::new(json).unwrap_or_default().into_raw()
}

/// Frees a text from [`usir_notice`].
///
/// # Safety
///
/// `text` comes from [`usir_notice`], and nobody uses it any more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn usir_notice_free(text: *mut c_char) {
    // SAFETY: the caller's part, see above.
    drop(unsafe { CString::from_raw(text) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_with_a_text_that_the_caller_gives_back() {
        let dir = tempfile::tempdir().unwrap();
        let dir = CString::new(dir.path().to_str().unwrap()).unwrap();
        // SAFETY: the texts end with a zero byte, and the answer is given back once.
        unsafe {
            let answer = usir_notice(dir.as_ptr(), c"!room:a.usir.test".as_ptr(), c"$event".as_ptr(), 1_000);
            assert_eq!(CStr::from_ptr(answer), cr#"{"outcome":"not_set_up"}"#);
            usir_notice_free(answer);
        }
    }
}
