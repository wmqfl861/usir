// SPDX-License-Identifier: AGPL-3.0-only

//! Links and QR codes (contracts/formats/links.md).
//!
//! User links and community links carry their IDs after the `#`, so the
//! website never receives them; the migration code exists only as an in-app
//! link, because it carries a one-time key; the hand-back of a third-party
//! login passes on what the login service put after the `#` of the callback
//! page. [`Site::parse`] reads every kind in the order of links.md, and its
//! answers are checked against `contracts/testvectors/links/`.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use usir_types::constants::{LINK_SCHEME, WEBSITE_DOMAIN};
use zeroize::Zeroizing;

use crate::account_id;
use crate::b64;

/// The longest link, in bytes of UTF-8.
pub const MAX_LINK_BYTES: usize = 8192;
/// The longest Matrix user ID.
pub const MAX_USER_ID: usize = 255;
/// Addresses a migration code holds at most.
pub const MAX_ADDRESSES: usize = 4;
/// The only version of the migration code.
pub const MIGRATION_VERSION: u32 = 1;
/// Bytes of the one-time key of a migration code.
pub const MIGRATION_KEY_BYTES: usize = 32;
/// Bytes of the `state` of a third-party login.
pub const STATE_BYTES: usize = 32;
/// The longest `error` of a third-party login.
pub const MAX_ERROR_CHARS: usize = 128;

/// What a link is, once read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Somebody's account, to open their profile or check them face to face.
    User {
        /// A Matrix user ID, not necessarily one U社 issued.
        user_id: String,
        /// The account's cross-signing master key.
        master_key: [u8; 32],
    },
    /// A community to preview.
    Community {
        /// The server the community lives on.
        server_name: String,
        /// The space, `!` and 43 base64url characters.
        space_id: String,
    },
    /// The code a new phone shows for a face-to-face migration.
    Migration(MigrationCode),
    /// The hand-back of a third-party login.
    OidcCallback(OidcCallback),
}

/// The code of a face-to-face migration: who the new phone is and where it
/// waits for the old one.
#[derive(Clone, PartialEq, Eq)]
pub struct MigrationCode {
    user_id: String,
    device_id: String,
    key: Zeroizing<[u8; MIGRATION_KEY_BYTES]>,
    addresses: Vec<SocketAddr>,
}

impl MigrationCode {
    /// Checks every part as links.md requires: a user ID, a device ID of 16
    /// characters `A`–`Z` and `2`–`7`, 1 to 4 addresses with a port other
    /// than 0, none all zeros, no IPv4-mapped IPv6, none twice, no IPv6 zone.
    pub fn new(
        user_id: &str,
        device_id: &str,
        key: [u8; MIGRATION_KEY_BYTES],
        addresses: Vec<SocketAddr>,
    ) -> Result<Self, LinkError> {
        let key = Zeroizing::new(key);
        if !is_user_id(user_id) || !is_device_id(device_id) || !addresses_ok(&addresses) {
            return Err(LinkError::Malformed);
        }
        Ok(Self {
            user_id: user_id.to_owned(),
            device_id: device_id.to_owned(),
            key,
            addresses,
        })
    }

    /// The version of the code; only [`MIGRATION_VERSION`] exists.
    pub fn version(&self) -> u32 {
        MIGRATION_VERSION
    }

    /// The account the new phone logged in to.
    pub fn user_id(&self) -> &str {
        &self.user_id
    }

    /// The new phone's device ID.
    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    /// The one-time key, the pre-shared key of the handshake. Secret.
    pub fn key(&self) -> &[u8; MIGRATION_KEY_BYTES] {
        &self.key
    }

    /// Where the new phone waits, in the order of the code.
    pub fn addresses(&self) -> &[SocketAddr] {
        &self.addresses
    }
}

impl fmt::Debug for MigrationCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MigrationCode")
            .field("user_id", &self.user_id)
            .field("device_id", &self.device_id)
            .field("key", &"<hidden>")
            .field("addresses", &self.addresses.len())
            .finish()
    }
}

/// The hand-back of a third-party login: the `state` the app chose and what
/// the login service answered. The app acts on it only while a login with
/// this `state` is under way.
#[derive(Clone, PartialEq, Eq)]
pub struct OidcCallback {
    /// The `state` of the login, 43 base64url characters.
    pub state: String,
    /// The identity token, or the error the login service gave.
    pub outcome: OidcOutcome,
}

/// What a login service answered.
#[derive(Clone, PartialEq, Eq)]
pub enum OidcOutcome {
    /// The identity token, for `POST /_usir/client/v1/auth/oidc/{google,apple}`.
    IdToken(Zeroizing<String>),
    /// The `error` of RFC 6749, for example `user_cancelled_authorize`.
    Error(String),
}

impl fmt::Debug for OidcCallback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let outcome = match &self.outcome {
            OidcOutcome::IdToken(_) => "id_token <hidden>".to_owned(),
            OidcOutcome::Error(error) => format!("error {error:?}"),
        };
        f.debug_struct("OidcCallback")
            .field("outcome", &outcome)
            .finish_non_exhaustive()
    }
}

/// Why a text is not a link to act on. [`LinkError::code`] gives the reason
/// code of the test vectors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkError {
    /// Not one of U社's links: the app treats it as an ordinary link.
    NotAUsirLink,
    /// Longer than 8192 bytes.
    TooLong,
    /// One of U社's links, but not written as links.md says.
    Malformed,
    /// A migration code of another version: both phones need the latest app.
    UnsupportedVersion,
}

impl LinkError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotAUsirLink => "not_a_usir_link",
            Self::TooLong => "too_long",
            Self::Malformed => "malformed",
            Self::UnsupportedVersion => "unsupported_version",
        }
    }
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for LinkError {}

/// The website and the in-app scheme that links are written for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site<'a> {
    /// `website_domain` of `contracts/constants.yaml`.
    pub website_domain: &'a str,
    /// `link_scheme` of `contracts/constants.yaml`.
    pub link_scheme: &'a str,
}

impl Site<'static> {
    /// The official website and scheme of `contracts/constants.yaml`.
    pub const OFFICIAL: Site<'static> = Site {
        website_domain: WEBSITE_DOMAIN,
        link_scheme: LINK_SCHEME,
    };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    User,
    Community,
    Migration,
    Oidc,
}

impl Site<'_> {
    /// `https://<domain>/u#<user ID>/<master key>`.
    pub fn user_link(&self, user_id: &str, master_key: &[u8; 32]) -> String {
        format!(
            "https://{}/u#{}",
            self.website_domain,
            user_fragment(user_id, master_key)
        )
    }

    /// `usir://u#<user ID>/<master key>`.
    pub fn user_app_link(&self, user_id: &str, master_key: &[u8; 32]) -> String {
        format!("{}://u#{}", self.link_scheme, user_fragment(user_id, master_key))
    }

    /// `https://<domain>/c#<server name>/<space ID>`.
    pub fn community_link(&self, server_name: &str, space_id: &str) -> String {
        format!(
            "https://{}/c#{}",
            self.website_domain,
            community_fragment(server_name, space_id)
        )
    }

    /// `usir://c#<server name>/<space ID>`.
    pub fn community_app_link(&self, server_name: &str, space_id: &str) -> String {
        format!("{}://c#{}", self.link_scheme, community_fragment(server_name, space_id))
    }

    /// `usir://m#<version>/<user ID>/<device ID>/<key>/<addresses>`, the
    /// content of the QR code a new phone shows.
    pub fn migration_link(&self, code: &MigrationCode) -> Zeroizing<String> {
        let mut packed = Vec::with_capacity(code.addresses.len() * 19);
        for address in &code.addresses {
            match address.ip() {
                IpAddr::V4(ip) => {
                    packed.push(4);
                    packed.extend_from_slice(&ip.octets());
                }
                IpAddr::V6(ip) => {
                    packed.push(6);
                    packed.extend_from_slice(&ip.octets());
                }
            }
            packed.extend_from_slice(&address.port().to_be_bytes());
        }
        Zeroizing::new(format!(
            "{}://m#{}/{}/{}/{}/{}",
            self.link_scheme,
            MIGRATION_VERSION,
            encode_segment(&code.user_id),
            code.device_id,
            b64::encode(code.key.as_slice()),
            b64::encode(&packed),
        ))
    }

    /// The callback address of a third-party login in the browser.
    pub fn oidc_redirect_uri(&self) -> String {
        format!("https://{}/oidc", self.website_domain)
    }

    /// Reads a link in the order of links.md.
    pub fn parse(&self, link: &str) -> Result<Link, LinkError> {
        if link.len() > MAX_LINK_BYTES {
            return Err(LinkError::TooLong);
        }
        let (kind, fragment) = self.kind(link).ok_or(LinkError::NotAUsirLink)?;
        let fragment = fragment.filter(|f| !f.is_empty()).ok_or(LinkError::Malformed)?;
        if kind == Kind::Oidc {
            return parse_oidc(fragment).map(Link::OidcCallback);
        }
        let raw: Vec<&str> = fragment.split('/').collect();
        if kind == Kind::Migration {
            let version = decode_segment(raw[0]).ok_or(LinkError::Malformed)?;
            if !is_version(&version) {
                return Err(LinkError::Malformed);
            }
            if version != MIGRATION_VERSION.to_string() {
                return Err(LinkError::UnsupportedVersion);
            }
        }
        let segments = raw
            .iter()
            .map(|s| decode_segment(s))
            .collect::<Option<Vec<String>>>()
            .ok_or(LinkError::Malformed)?;
        match (kind, segments.as_slice()) {
            (Kind::User, [user_id, key]) if is_user_id(user_id) => Ok(Link::User {
                user_id: user_id.clone(),
                master_key: b64::decode_array(key).ok_or(LinkError::Malformed)?,
            }),
            (Kind::Community, [server_name, space_id])
                if account_id::is_server_name(server_name) && is_space_id(space_id) =>
            {
                Ok(Link::Community {
                    server_name: server_name.clone(),
                    space_id: space_id.clone(),
                })
            }
            (Kind::Migration, [_, user_id, device_id, key, addresses]) => {
                let key = Zeroizing::new(b64::decode_array(key).ok_or(LinkError::Malformed)?);
                let addresses = decode_addresses(addresses).ok_or(LinkError::Malformed)?;
                MigrationCode::new(user_id, device_id, *key, addresses).map(Link::Migration)
            }
            _ => Err(LinkError::Malformed),
        }
    }

    fn kind<'l>(&self, link: &'l str) -> Option<(Kind, Option<&'l str>)> {
        let (before, fragment) = match link.split_once('#') {
            Some((before, fragment)) => (before, Some(fragment)),
            None => (link, None),
        };
        let base = before.split_once('?').map_or(before, |(base, _)| base);
        let (scheme, rest) = base.split_once("://")?;
        let kind = if scheme.eq_ignore_ascii_case("https") {
            let (host, path) = rest.find('/').map_or((rest, ""), |i| rest.split_at(i));
            if !host.eq_ignore_ascii_case(self.website_domain) {
                return None;
            }
            match path {
                "/u" => Kind::User,
                "/c" => Kind::Community,
                "/oidc" => Kind::Oidc,
                _ => return None,
            }
        } else if scheme.eq_ignore_ascii_case(self.link_scheme) {
            match rest.to_ascii_lowercase().as_str() {
                "u" => Kind::User,
                "c" => Kind::Community,
                "m" => Kind::Migration,
                "oidc" => Kind::Oidc,
                _ => return None,
            }
        } else {
            return None;
        };
        Some((kind, fragment))
    }
}

fn user_fragment(user_id: &str, master_key: &[u8; 32]) -> String {
    format!("{}/{}", encode_segment(user_id), b64::encode(master_key))
}

fn community_fragment(server_name: &str, space_id: &str) -> String {
    format!("{}/{}", encode_segment(server_name), encode_segment(space_id))
}

/// Kept as they are when writing a link: the unreserved characters and `@ : !`.
fn kept(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'@' | b':' | b'!')
}

/// May stand unencoded in a fragment (RFC 3986: pchar, `/` and `?`).
fn fragment_char(byte: u8) -> bool {
    kept(byte)
        || matches!(
            byte,
            b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'=' | b'/' | b'?'
        )
}

/// Percent-encodes everything but the unreserved characters and `@ : !`,
/// with upper-case hex digits.
pub fn encode_segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for &byte in text.as_bytes() {
        if kept(byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Percent-decodes one segment: `%` and two hex digits of either case, other
/// characters only those a fragment may hold, the result UTF-8.
pub fn decode_segment(text: &str) -> Option<String> {
    percent_decode(text, false)
}

fn percent_decode(text: &str, plus_is_space: bool) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let pair = bytes.get(i + 1..i + 3)?;
                let value = std::str::from_utf8(pair)
                    .ok()
                    .filter(|p| p.bytes().all(|b| b.is_ascii_hexdigit()))
                    .and_then(|p| u8::from_str_radix(p, 16).ok())?;
                out.push(value);
                i += 3;
            }
            b'+' if plus_is_space => {
                out.push(b' ');
                i += 1;
            }
            byte if fragment_char(byte) => {
                out.push(byte);
                i += 1;
            }
            _ => return None,
        }
    }
    String::from_utf8(out).ok()
}

/// A Matrix user ID: `@`, a localpart of `[a-z0-9._=/+-]`, `:`, a server
/// name (account-id.md), at most 255 characters.
pub fn is_user_id(text: &str) -> bool {
    if text.len() > MAX_USER_ID {
        return false;
    }
    let Some((localpart, server_name)) = text.strip_prefix('@').and_then(|rest| rest.split_once(':')) else {
        return false;
    };
    !localpart.is_empty()
        && localpart
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._=/+-".contains(&b))
        && account_id::is_server_name(server_name)
}

fn is_device_id(text: &str) -> bool {
    text.len() == 16
        && text
            .bytes()
            .all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b))
}

fn is_space_id(text: &str) -> bool {
    text.strip_prefix('!').is_some_and(|rest| {
        rest.len() == 43
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

fn is_version(text: &str) -> bool {
    (1..=9).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()) && (text == "0" || !text.starts_with('0'))
}

fn addresses_ok(addresses: &[SocketAddr]) -> bool {
    (1..=MAX_ADDRESSES).contains(&addresses.len())
        && addresses.iter().enumerate().all(|(i, address)| {
            let ip_ok = match address {
                SocketAddr::V4(v4) => *v4.ip() != Ipv4Addr::UNSPECIFIED,
                SocketAddr::V6(v6) => {
                    *v6.ip() != Ipv6Addr::UNSPECIFIED
                        && v6.ip().to_ipv4_mapped().is_none()
                        && v6.scope_id() == 0
                        && v6.flowinfo() == 0
                }
            };
            ip_ok && address.port() != 0 && !addresses[..i].contains(address)
        })
}

fn decode_addresses(text: &str) -> Option<Vec<SocketAddr>> {
    let bytes = b64::decode(text)?;
    let mut addresses = Vec::new();
    let mut rest = bytes.as_slice();
    while let Some((&family, tail)) = rest.split_first() {
        let size = match family {
            4 => 4,
            6 => 16,
            _ => return None,
        };
        if tail.len() < size + 2 {
            return None;
        }
        let (raw, tail) = tail.split_at(size);
        let (port, tail) = tail.split_at(2);
        let ip = match <[u8; 4]>::try_from(raw) {
            Ok(v4) => IpAddr::V4(Ipv4Addr::from(v4)),
            Err(_) => IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(raw).ok()?)),
        };
        addresses.push(SocketAddr::new(ip, u16::from_be_bytes([port[0], port[1]])));
        rest = tail;
    }
    addresses_ok(&addresses).then_some(addresses)
}

fn parse_oidc(fragment: &str) -> Result<OidcCallback, LinkError> {
    let (mut state, mut id_token, mut error) = (None, None, None);
    for item in fragment.split('&').filter(|item| !item.is_empty()) {
        let (raw_name, raw_value) = item.split_once('=').unwrap_or((item, ""));
        let name = percent_decode(raw_name, true).ok_or(LinkError::Malformed)?;
        let value = Zeroizing::new(percent_decode(raw_value, true).ok_or(LinkError::Malformed)?);
        let slot = match name.as_str() {
            "state" => &mut state,
            "id_token" => &mut id_token,
            "error" => &mut error,
            _ => continue,
        };
        if slot.replace(value).is_some() {
            return Err(LinkError::Malformed);
        }
    }
    let state = state
        .filter(|s| b64::decode_array::<STATE_BYTES>(s).is_some())
        .ok_or(LinkError::Malformed)?;
    let outcome = match (id_token, error) {
        (Some(token), None) if is_jwt(&token) => OidcOutcome::IdToken(token),
        (None, Some(error)) if is_oauth_error(&error) => OidcOutcome::Error(error.to_string()),
        _ => return Err(LinkError::Malformed),
    };
    Ok(OidcCallback {
        state: state.to_string(),
        outcome,
    })
}

fn is_jwt(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

/// RFC 6749 section 4.2.2.1: `%x20-21 / %x23-5B / %x5D-7E`, here at most 128.
fn is_oauth_error(text: &str) -> bool {
    (1..=MAX_ERROR_CHARS).contains(&text.len())
        && text
            .bytes()
            .all(|b| matches!(b, 0x20..=0x21 | 0x23..=0x5b | 0x5d..=0x7e))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: Site<'static> = Site {
        website_domain: "usir.example",
        link_scheme: "usir",
    };
    const USER: &str = "@alice:hs1.usir.test";

    fn code() -> MigrationCode {
        let addresses = vec![
            "192.168.1.20:40123".parse().unwrap(),
            "[fd00::20]:40123".parse().unwrap(),
        ];
        MigrationCode::new(USER, "ABCDEFGHIJKLMNOP", [7; 32], addresses).unwrap()
    }

    #[test]
    fn links_read_back() {
        let key = [9; 32];
        for link in [SITE.user_link(USER, &key), SITE.user_app_link(USER, &key)] {
            assert_eq!(
                SITE.parse(&link),
                Ok(Link::User {
                    user_id: USER.to_owned(),
                    master_key: key
                })
            );
        }
        let space = format!("!{}", "A".repeat(43));
        assert_eq!(
            SITE.parse(&SITE.community_link("[::1]:8448", &space)),
            Ok(Link::Community {
                server_name: "[::1]:8448".to_owned(),
                space_id: space.clone()
            })
        );
        assert_eq!(SITE.parse(&SITE.migration_link(&code())), Ok(Link::Migration(code())));
    }

    #[test]
    fn encoding_keeps_only_the_safe_characters() {
        assert_eq!(encode_segment("@a/b+c=d:[::1]!~é"), "@a%2Fb%2Bc%3Dd:%5B::1%5D!~%C3%A9");
        assert_eq!(decode_segment("%40a%2fb+c=d").as_deref(), Some("@a/b+c=d"));
        for bad in ["%", "%4", "%zz", "a b", "a#b", "[", "é", "%FF"] {
            assert_eq!(decode_segment(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn migration_codes_refuse_what_links_md_forbids() {
        let ok: SocketAddr = "10.0.0.7:40000".parse().unwrap();
        let user = USER;
        let device = "ABCDEFGHIJKLMNOP";
        let new = |addresses: Vec<SocketAddr>| MigrationCode::new(user, device, [1; 32], addresses);
        assert!(new(vec![ok]).is_ok());
        assert_eq!(new(vec![]), Err(LinkError::Malformed));
        assert_eq!(new(vec![ok; 2]), Err(LinkError::Malformed), "twice");
        assert_eq!(new(vec!["10.0.0.7:0".parse().unwrap()]), Err(LinkError::Malformed));
        assert_eq!(new(vec!["0.0.0.0:1".parse().unwrap()]), Err(LinkError::Malformed));
        assert_eq!(
            new(vec!["[::ffff:10.0.0.7]:1".parse().unwrap()]),
            Err(LinkError::Malformed)
        );
        assert_eq!(
            new(vec!["[fe80::1%2]:1".parse().unwrap()]),
            Err(LinkError::Malformed),
            "zone"
        );
        let five = (1..=5).map(|i| SocketAddr::new([10, 0, 0, i].into(), 1)).collect();
        assert_eq!(new(five), Err(LinkError::Malformed));
        assert_eq!(
            MigrationCode::new(user, "abcdefghijklmnop", [1; 32], vec![ok]),
            Err(LinkError::Malformed)
        );
        assert_eq!(
            MigrationCode::new("alice", device, [1; 32], vec![ok]),
            Err(LinkError::Malformed)
        );
    }

    #[test]
    fn secrets_stay_out_of_debug_output() {
        let shown = format!("{:?}", code());
        assert!(shown.contains("<hidden>") && !shown.contains("7, 7"), "{shown}");
        let callback = OidcCallback {
            state: "s".repeat(43),
            outcome: OidcOutcome::IdToken(Zeroizing::new("a.b.c".to_owned())),
        };
        let shown = format!("{callback:?}");
        assert!(!shown.contains("a.b.c") && !shown.contains("sss"), "{shown}");
    }

    #[test]
    fn the_official_site_comes_from_the_constants() {
        assert_eq!(Site::OFFICIAL.website_domain, WEBSITE_DOMAIN);
        assert_eq!(
            Site::OFFICIAL.oidc_redirect_uri(),
            format!("https://{WEBSITE_DOMAIN}/oidc")
        );
    }
}
