// SPDX-License-Identifier: AGPL-3.0-only

//! The way in from Swift. `app/rust_builder/ios/Core/UsirNotice.h` declares
//! these functions, and `Notice.swift` beside it calls them.

#![allow(unsafe_code, reason = "a C interface")]

use std::ffi::{CStr, CString, c_char};
use std::sync::Arc;

use usir_types::SecretStore;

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
    let data_dir = text(data_dir);
    let json = notice_json(&data_dir, &secret_store(&data_dir), &text(room), &text(event), limit_ms);
    // JSON never has a zero byte.
    CString::new(json).unwrap_or_default().into_raw()
}

/// The phone's own; on a computer, for tests, the files that the app has
/// there.
#[cfg_attr(target_os = "ios", expect(unused_variables, reason = "a phone knows where"))]
fn secret_store(data_dir: &str) -> Arc<dyn SecretStore> {
    #[cfg(target_os = "ios")]
    return usir_platform::secret_store();
    #[cfg(not(target_os = "ios"))]
    Arc::new(usir_core::FileSecretStore::new(format!("{data_dir}/secrets")))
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
            let expected = cr#"{"outcome":"not_set_up","is_news":true,"mentions_me":false,"kind":"message"}"#;
            assert_eq!(CStr::from_ptr(answer), expected);
            usir_notice_free(answer);
        }
    }
}
