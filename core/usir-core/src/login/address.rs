// SPDX-License-Identifier: AGPL-3.0-only

//! What users type: addresses that codes go to, and the codes.

use usir_types::error_codes::USIR_AUTH_CODE_INVALID;
use usir_types::server_api::CodeAddress;
use usir_types::{ErrorKind, Result, UsirError};

use super::codes;

/// The longest address that mail goes to (RFC 5321).
const MAX_EMAIL: usize = 254;

/// `typed` in the form in which the server takes it. Whether anything can be
/// sent there, only the server knows.
pub(super) fn read_address(typed: &CodeAddress) -> Result<CodeAddress> {
    let address = match typed {
        CodeAddress::Email(address) => email(address).map(CodeAddress::Email),
        CodeAddress::Phone(number) => phone(number).map(CodeAddress::Phone),
    };
    address.ok_or_else(invalid)
}

/// An email address, if that is one.
pub(super) fn email(typed: &str) -> Option<String> {
    let address: String = typed.trim().chars().map(narrow).collect();
    let (name, host) = address.rsplit_once('@')?;
    let plain = !address.chars().any(|c| c.is_whitespace() || c.is_control());
    let whole = !name.is_empty() && !host.is_empty() && !name.contains('@');
    (plain && whole && address.len() <= MAX_EMAIL).then_some(address)
}

/// `+` and the digits, the country code first.
fn phone(typed: &str) -> Option<String> {
    let number: String = typed.chars().map(narrow).filter(|c| !is_filler(*c)).collect();
    let digits = number.strip_prefix('+')?;
    let whole = (8..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
    (whole && !digits.starts_with('0')).then_some(number)
}

/// The six digits of a code. Another number of them is a wrong code, which
/// the server need not count.
pub(crate) fn read_code(typed: &str) -> Result<String> {
    let code: String = typed.chars().map(narrow).filter(|c| !is_filler(*c)).collect();
    if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) {
        Ok(code)
    } else {
        Err(UsirError::new(
            ErrorKind::InvalidInput,
            USIR_AUTH_CODE_INVALID,
            "a code has six digits",
        ))
    }
}

pub(super) fn invalid() -> UsirError {
    UsirError::new(
        ErrorKind::InvalidInput,
        codes::ADDRESS_INVALID,
        "no address that a code can be sent to",
    )
}

/// What a Chinese keyboard gives at its full width, at the usual one.
fn narrow(c: char) -> char {
    match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        c => c,
    }
}

/// What people put between the digits of a number to read it better.
fn is_filler(c: char) -> bool {
    // The other dashes and hyphens come from copied text, as do marks for
    // the direction of the text.
    c.is_whitespace()
        || matches!(c, '-' | '(' | ')' | '.' | '\u{2010}'..='\u{2015}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_come_in_many_forms() {
        for typed in [
            "+8613800138000",
            " +86 138 0013 8000 ",
            "+86 (138) 0013-8000",
            "\u{ff0b}\u{ff18}\u{ff16} 13800138000",
            "+86.138.0013.8000",
            "\u{202d}+86 138\u{2011}0013\u{2011}8000\u{202c}",
        ] {
            let read = read_address(&CodeAddress::Phone(typed.to_owned())).unwrap();
            assert_eq!(read.as_str(), "+8613800138000", "{typed}");
        }
        for typed in [
            "",
            "+",
            "13800138000",
            "0086 13800138000",
            "+0138001380",
            "+1234567",
            "+1234567890123456",
            "+86 1380013800O",
            "+86+13800138000",
        ] {
            let refused = read_address(&CodeAddress::Phone(typed.to_owned())).unwrap_err();
            assert_eq!(refused.code, codes::ADDRESS_INVALID, "{typed}");
        }
    }

    #[test]
    fn addresses_are_only_looked_at() {
        for (typed, read) in [
            (" Alice.B+x@Mail.Example.org\n", "Alice.B+x@Mail.Example.org"),
            ("alice\u{ff20}mail\u{ff0e}test", "alice@mail.test"),
        ] {
            let address = read_address(&CodeAddress::Email(typed.to_owned())).unwrap();
            assert_eq!(address, CodeAddress::Email(read.to_owned()));
        }
        let long = format!("{}@mail.test", "a".repeat(250));
        for typed in [
            "",
            "alice",
            "@mail.test",
            "alice@",
            "a b@mail.test",
            "a@b@mail.test",
            &long,
        ] {
            let refused = read_address(&CodeAddress::Email(typed.to_owned())).unwrap_err();
            assert_eq!(refused.code, codes::ADDRESS_INVALID, "{typed}");
        }
    }

    #[test]
    fn codes_have_six_digits() {
        for typed in [
            "012345",
            " 012 345",
            "012-345",
            "\u{ff10}\u{ff11}\u{ff12}\u{ff13}\u{ff14}\u{ff15}",
        ] {
            assert_eq!(read_code(typed).unwrap(), "012345");
        }
        for typed in ["", "12345", "1234567", "12345a", "\u{664}\u{665}\u{666}123"] {
            assert_eq!(read_code(typed).unwrap_err().code, USIR_AUTH_CODE_INVALID);
        }
    }
}
