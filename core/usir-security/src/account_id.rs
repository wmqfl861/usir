// SPDX-License-Identifier: AGPL-3.0-only

//! Account IDs (contracts/formats/account-id.md).
//!
//! Regular accounts are `@u` and 16 characters, key identities `@k` and 32
//! characters, both lowercase base32 without padding, then `:` and the server
//! name. A key identity's 32 characters come from its root public key, so they
//! are the same on every server: the root ID.

use std::fmt;

use sha2::{Digest as _, Sha256};

use crate::signing::PublicKey;

/// What the root ID hashes before the root public key.
pub const KEY_ID_LABEL: &[u8] = b"usir:key-id:v1";
/// Random bytes of a regular account ID.
pub const REGULAR_RANDOM_BYTES: usize = 10;
/// Characters of a root ID.
pub const ROOT_ID_CHARS: usize = 32;
/// The longest account ID.
pub const MAX_LENGTH: usize = 255;

/// The two kinds of account ID that U社 issues.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountKind {
    /// `@u…`, from random bytes.
    Regular,
    /// `@k…`, from the root public key.
    Key,
}

/// A parsed account ID, borrowing from the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountId<'a> {
    /// Regular or key identity.
    pub kind: AccountKind,
    /// The 16 or 32 base32 characters.
    pub id_part: &'a str,
    /// What follows the first colon.
    pub server_name: &'a str,
}

/// Why a text is not an account ID that U社 issues. [`AccountIdError::code`]
/// gives the reason code of `contracts/testvectors/account-id/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountIdError {
    /// Neither `@u` nor `@k` with the right number of characters.
    NotAUsirAccountId,
    /// The server name is not one.
    InvalidServerName,
    /// Longer than 255 characters.
    TooLong,
}

impl AccountIdError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotAUsirAccountId => "not_a_usir_account_id",
            Self::InvalidServerName => "invalid_server_name",
            Self::TooLong => "too_long",
        }
    }
}

impl fmt::Display for AccountIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for AccountIdError {}

/// RFC 4648 base32, lowercase, without padding.
pub fn base32_lower(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for &byte in bytes {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(ALPHABET[((buffer >> bits) & 0x1f) as usize]));
        }
    }
    if bits > 0 {
        out.push(char::from(ALPHABET[((buffer << (5 - bits)) & 0x1f) as usize]));
    }
    out
}

/// The 32 characters of a key identity: SHA-256 of the label and the root
/// public key, first 20 bytes, lowercase base32.
pub fn root_id(root_public_key: &PublicKey) -> String {
    let digest = Sha256::new()
        .chain_update(KEY_ID_LABEL)
        .chain_update(root_public_key)
        .finalize();
    base32_lower(&digest[..20])
}

/// The localpart of a regular account from its 10 random bytes.
pub fn regular_localpart(random: &[u8; REGULAR_RANDOM_BYTES]) -> String {
    format!("u{}", base32_lower(random))
}

/// The localpart of a key identity.
pub fn key_localpart(root_public_key: &PublicKey) -> String {
    format!("k{}", root_id(root_public_key))
}

/// `@<localpart>:<server_name>`, checking the server name and the length.
pub fn user_id(localpart: &str, server_name: &str) -> Result<String, AccountIdError> {
    if !is_server_name(server_name) {
        return Err(AccountIdError::InvalidServerName);
    }
    let id = format!("@{localpart}:{server_name}");
    if id.len() > MAX_LENGTH {
        return Err(AccountIdError::TooLong);
    }
    Ok(id)
}

/// A Matrix server name: a DNS name or an IP literal (IPv6 in brackets), with
/// an optional port, at most 255 characters, in lower case (account-id.md),
/// so that one server has one way to be written. Signatures, nonces, links
/// and account IDs all use this check.
pub fn is_server_name(text: &str) -> bool {
    if text.is_empty() || text.len() > MAX_LENGTH || text.bytes().any(|b| b.is_ascii_uppercase()) {
        return false;
    }
    let (host, port) = match text.rfind(':') {
        Some(i) if !text[i..].contains(']') => (&text[..i], Some(&text[i + 1..])),
        _ => (text, None),
    };
    let host_ok = if let Some(inner) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        !inner.is_empty() && inner.bytes().all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
    } else {
        !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    };
    let port_ok = port.is_none_or(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    host_ok && port_ok
}

fn is_base32_lower(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
}

/// Classifies an account ID, in the order of account-id.md.
pub fn parse(text: &str) -> Result<AccountId<'_>, AccountIdError> {
    for (prefix, chars, kind) in [
        ("@u", 16, AccountKind::Regular),
        ("@k", ROOT_ID_CHARS, AccountKind::Key),
    ] {
        let Some(rest) = text.strip_prefix(prefix) else {
            continue;
        };
        let (Some(id_part), Some(server_name)) = (rest.get(..chars), rest.get(chars + 1..)) else {
            continue;
        };
        if !is_base32_lower(id_part) || rest.as_bytes().get(chars) != Some(&b':') || server_name.is_empty() {
            continue;
        }
        if !is_server_name(server_name) {
            return Err(AccountIdError::InvalidServerName);
        }
        if text.len() > MAX_LENGTH {
            return Err(AccountIdError::TooLong);
        }
        return Ok(AccountId {
            kind,
            id_part,
            server_name,
        });
    }
    Err(AccountIdError::NotAUsirAccountId)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base32_of_rfc4648() {
        assert_eq!(base32_lower(b""), "");
        assert_eq!(base32_lower(b"f"), "my");
        assert_eq!(base32_lower(b"foobar"), "mzxw6ytboi");
        assert_eq!(base32_lower(&[0xff; 10]), "7".repeat(16));
    }

    #[test]
    fn server_names() {
        for good in [
            "hs1.usir.test",
            "hs1.usir.test:8448",
            "[::1]",
            "[::1]:8008",
            "[::ffff:1.2.3.4]",
            "127.0.0.1",
            "a",
        ] {
            assert!(is_server_name(good), "{good}");
        }
        for bad in [
            "",
            "bad_server",
            "hs1.usir.test:",
            "hs1:123456",
            "[::1",
            "[]",
            "[::1%0]",
            "a b",
            "hs1.usir.test\n",
            "HS1.usir.test",
            "[::FFFF:1.2.3.4]",
        ] {
            assert!(!is_server_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn parse_needs_the_whole_shape() {
        let id = format!("@k{}:hs1.usir.test", "a".repeat(32));
        assert_eq!(parse(&id).unwrap().kind, AccountKind::Key);
        assert_eq!(parse(&format!("{id}\n")), Err(AccountIdError::InvalidServerName));
        let upper = format!("@k{}:HS1.usir.test", "a".repeat(32));
        assert_eq!(parse(&upper), Err(AccountIdError::InvalidServerName));
        assert_eq!(user_id("ua", "Hs1.usir.test"), Err(AccountIdError::InvalidServerName));
        assert_eq!(parse("@uaaaaaaaaaaaaaaaa:"), Err(AccountIdError::NotAUsirAccountId));
    }

    /// Both an account ID and a server name have at most 255 characters.
    #[test]
    fn the_longest_ones() {
        let localpart = regular_localpart(&[7; REGULAR_RANDOM_BYTES]);
        let server = |length: usize| "a".repeat(length);
        for (length, is_one) in [(254, true), (255, true), (256, false)] {
            assert_eq!(is_server_name(&server(length)), is_one, "a server name of {length}");
            let server = server(length - "@:".len() - localpart.len());
            let id = format!("@{localpart}:{server}");
            assert_eq!(id.len(), length);
            let expected = if is_one {
                Ok(id.clone())
            } else {
                Err(AccountIdError::TooLong)
            };
            assert_eq!(user_id(&localpart, &server), expected, "an ID of {length}");
            assert_eq!(parse(&id).map(|_| id.clone()), expected, "an ID of {length}");
        }
    }
}
