// SPDX-License-Identifier: AGPL-3.0-only

//! Links and QR codes (contracts/formats/links.md).
//!
//! User links and community links carry their IDs after the `#`, so the
//! website never receives them; the migration code exists only as an in-app
//! link, because it carries a one-time key; the hand-back of a third-party
//! login passes on what the login service put after the `#` of the callback
//! page. [`Site::parse`] reads every kind in the order of links.md, and its
//! answers are checked against `contracts/testvectors/links/`. What a link
//! does depends on where it came into the app too: [`entry`].

pub mod entry;

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use url::form_urlencoded;
use usir_types::constants::{APPLE_SERVICES_ID, GOOGLE_WEB_CLIENT_ID, LINK_SCHEME, WEBSITE_DOMAIN};
use usir_types::identity::{DeclarationStatus, IdentityCheck, IdentityPublicKey, ScannedIdentity};
use usir_types::matrix::DeviceTarget;
use usir_types::server_api::LoginService;
use usir_types::transport::{LocalInvite, LocalKey, LocalPublicKey, local_address_allowed};
use usir_types::{DeviceId, ErrorKind, MasterKey, UserId, UsirError};
use zeroize::Zeroizing;

use crate::account_id;
use crate::b64;
use crate::record_key::encode_master_key;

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
/// Bytes of the new phone's X25519 public key in a migration code.
pub const MIGRATION_PUBLIC_KEY_BYTES: usize = 32;
/// White space trimmed from both ends of a link before it is read: tab, line
/// feed, form feed, carriage return and space.
pub const LINK_WHITESPACE: [char; 5] = ['\t', '\n', '\x0c', '\r', ' '];
/// Bytes of the `state` of a third-party login.
pub const STATE_BYTES: usize = 32;
/// The longest `error` of a third-party login.
pub const MAX_ERROR_CHARS: usize = 128;

/// Error codes of links.
pub mod codes {
    /// A link of U社's that is not complete or not right (`InvalidInput`).
    pub const MALFORMED: &str = "USIR_LINK_MALFORMED";
    /// The migration code of a phone with another version of the app: update
    /// both. Scanned in person, an identity in a format that this app does
    /// not know: update it (`Unsupported`).
    pub const NEWER_VERSION: &str = "USIR_LINK_NEWER_VERSION";
}

/// What a link is, once read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Somebody's account, to open their profile or check them face to face.
    User {
        /// A Matrix user ID, not necessarily one U社 issued.
        user_id: String,
        /// The account's cross-signing master key.
        master_key: [u8; 32],
        /// A key identity's current key, the one its server accepted last
        /// (`current_key` of its declaration once published); `None` for every
        /// other account.
        current_key: Option<[u8; 32]>,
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

impl Link {
    /// Whether it is the user link of the account that `check` is about, and
    /// names the identity that this found: the same master key and, where the
    /// declaration of a key identity holds and so shows it, the same current
    /// key. A link that does not is an old one, or not an honest one, or the
    /// server is not.
    pub fn names(&self, check: &IdentityCheck) -> bool {
        let Self::User {
            user_id,
            master_key,
            current_key,
        } = self
        else {
            return false;
        };
        let named = named(master_key, current_key.as_ref());
        let declared = match check.key_identity.as_ref().map(|key| &key.declaration) {
            Some(DeclarationStatus::Valid { presented, .. }) => Some(&presented.key),
            _ => None,
        };
        *user_id == check.user_id.as_str()
            && check.master_key.as_ref() == Some(&named.master_key)
            && declared.is_none_or(|declared| named.current_key.as_ref() == Some(declared))
    }
}

/// The identity that a user link with these keys names, as the identity
/// provider compares it.
fn named(master_key: &[u8; 32], current_key: Option<&[u8; 32]>) -> ScannedIdentity {
    ScannedIdentity {
        master_key: MasterKey::new(encode_master_key(master_key)),
        current_key: current_key.map(|key| IdentityPublicKey::new(b64::encode(key))),
    }
}

/// The code of a face-to-face migration: who the new phone is, the public
/// key it made for this code, and where it waits for the old one.
#[derive(Clone, PartialEq, Eq)]
pub struct MigrationCode {
    user_id: String,
    device_id: String,
    public_key: [u8; MIGRATION_PUBLIC_KEY_BYTES],
    key: Zeroizing<[u8; MIGRATION_KEY_BYTES]>,
    addresses: Vec<SocketAddr>,
}

impl MigrationCode {
    /// Checks every part as links.md requires: a user ID, a device ID of 16
    /// characters `A`–`Z` and `2`–`7`, a public key that is not all zeros,
    /// 1 to 4 addresses that [`local_address_allowed`] allows, none twice.
    pub fn new(
        user_id: &str,
        device_id: &str,
        public_key: &[u8; MIGRATION_PUBLIC_KEY_BYTES],
        key: &[u8; MIGRATION_KEY_BYTES],
        addresses: Vec<SocketAddr>,
    ) -> Result<Self, LinkError> {
        if !is_user_id(user_id)
            || !is_device_id(device_id)
            || public_key.iter().all(|b| *b == 0)
            || !addresses_ok(&addresses)
        {
            return Err(LinkError::Malformed);
        }
        Ok(Self {
            user_id: user_id.to_owned(),
            device_id: device_id.to_owned(),
            public_key: *public_key,
            key: Zeroizing::new(*key),
            addresses,
        })
    }

    /// The code of the phone `me` that waits with `invite`.
    pub(crate) fn of_invite(me: &DeviceTarget, invite: &LocalInvite) -> Result<Self, LinkError> {
        if invite.version != MIGRATION_VERSION {
            return Err(LinkError::UnsupportedVersion);
        }
        Self::new(
            me.user_id.as_str(),
            me.device_id.as_str(),
            invite.public_key.as_bytes(),
            invite.key.as_bytes(),
            invite.addresses.clone(),
        )
    }

    /// The phone that shows the code, and how to connect to it.
    pub(crate) fn to_invite(&self) -> (DeviceTarget, LocalInvite) {
        let phone = DeviceTarget {
            user_id: UserId::new(self.user_id.clone()),
            device_id: DeviceId::new(self.device_id.clone()),
        };
        let invite = LocalInvite {
            version: self.version(),
            public_key: LocalPublicKey::from_bytes(self.public_key),
            key: LocalKey::from_bytes(*self.key),
            addresses: self.addresses.clone(),
        };
        (phone, invite)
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

    /// The X25519 public key the new phone made for this code: the
    /// responder's static key of the NKpsk0 handshake (C5).
    pub fn public_key(&self) -> &[u8; MIGRATION_PUBLIC_KEY_BYTES] {
        &self.public_key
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
            .field("public_key", &b64::encode(&self.public_key))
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

impl From<LinkError> for UsirError {
    fn from(error: LinkError) -> Self {
        let (kind, code) = match error {
            LinkError::NotAUsirLink | LinkError::TooLong | LinkError::Malformed => {
                (ErrorKind::InvalidInput, codes::MALFORMED)
            }
            LinkError::UnsupportedVersion => (ErrorKind::Unsupported, codes::NEWER_VERSION),
        };
        Self::new(kind, code, error.code())
    }
}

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
    /// `https://<domain>/u#<user ID>/<master key>`, and `/<current key>` for a
    /// key identity. Only links that read back: `Malformed` for a user ID
    /// links.md does not allow, and for a current key given for an account
    /// that is not a key identity or missing for one that is.
    pub fn user_link(
        &self,
        user_id: &str,
        master_key: &[u8; 32],
        current_key: Option<&[u8; 32]>,
    ) -> Result<String, LinkError> {
        Ok(format!(
            "https://{}/u#{}",
            self.website_domain,
            user_fragment(user_id, master_key, current_key)?
        ))
    }

    /// `usir://u#…`, written and checked like [`Site::user_link`].
    pub fn user_app_link(
        &self,
        user_id: &str,
        master_key: &[u8; 32],
        current_key: Option<&[u8; 32]>,
    ) -> Result<String, LinkError> {
        Ok(format!(
            "{}://u#{}",
            self.link_scheme,
            user_fragment(user_id, master_key, current_key)?
        ))
    }

    /// `https://<domain>/c#<server name>/<space ID>`. `Malformed` for a server
    /// name or space ID links.md does not allow.
    pub fn community_link(&self, server_name: &str, space_id: &str) -> Result<String, LinkError> {
        Ok(format!(
            "https://{}/c#{}",
            self.website_domain,
            community_fragment(server_name, space_id)?
        ))
    }

    /// `usir://c#<server name>/<space ID>`, checked like [`Site::community_link`].
    pub fn community_app_link(&self, server_name: &str, space_id: &str) -> Result<String, LinkError> {
        Ok(format!(
            "{}://c#{}",
            self.link_scheme,
            community_fragment(server_name, space_id)?
        ))
    }

    /// `usir://m#<version>/<user ID>/<device ID>/<public key>/<key>/<addresses>`,
    /// the content of the QR code a new phone shows.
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
            "{}://m#{}/{}/{}/{}/{}/{}",
            self.link_scheme,
            MIGRATION_VERSION,
            encode_segment(&code.user_id),
            code.device_id,
            b64::encode(&code.public_key),
            b64::encode(code.key.as_slice()),
            b64::encode(&packed),
        ))
    }

    /// The callback address of a third-party login in the browser.
    pub fn oidc_redirect_uri(&self) -> String {
        format!("https://{}/oidc", self.website_domain)
    }

    /// The page of `service` in the browser on which the user logs in there.
    /// What it answers comes back to [`Self::oidc_redirect_uri`] as an
    /// [`OidcCallback`]: an identity token with this `nonce` (oidc-nonce.md),
    /// and `state`, which is [`STATE_BYTES`] random bytes in base64url.
    pub fn login_page(&self, service: LoginService, nonce: &str, state: &str) -> String {
        let (page, client_id) = match service {
            LoginService::Google => ("https://accounts.google.com/o/oauth2/v2/auth", GOOGLE_WEB_CLIENT_ID),
            LoginService::Apple => ("https://appleid.apple.com/auth/authorize", APPLE_SERVICES_ID),
        };
        let asked: &[(&str, &str)] = match service {
            LoginService::Google => &[
                ("response_type", "id_token"),
                ("scope", "openid email"),
                // Also when they have only one account there, or have been
                // here before.
                ("prompt", "select_account"),
            ],
            LoginService::Apple => &[("response_type", "code id_token"), ("response_mode", "fragment")],
        };
        let mut query = form_urlencoded::Serializer::new(String::new());
        query
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", &self.oidc_redirect_uri())
            .extend_pairs(asked)
            .append_pair("nonce", nonce)
            .append_pair("state", state);
        // A space is "+" only in what a form sends.
        format!("{page}?{}", query.finish().replace('+', "%20"))
    }

    /// Reads a link in the order of links.md, after trimming
    /// [`LINK_WHITESPACE`] from both ends.
    pub fn parse(&self, link: &str) -> Result<Link, LinkError> {
        let link = link.trim_matches(LINK_WHITESPACE);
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
            (Kind::User, [user_id, key]) if is_user_id(user_id) && !is_key_identity(user_id) => Ok(Link::User {
                user_id: user_id.clone(),
                master_key: b64::decode_array(key).ok_or(LinkError::Malformed)?,
                current_key: None,
            }),
            (Kind::User, [user_id, key, current]) if is_user_id(user_id) && is_key_identity(user_id) => {
                Ok(Link::User {
                    user_id: user_id.clone(),
                    master_key: b64::decode_array(key).ok_or(LinkError::Malformed)?,
                    current_key: Some(b64::decode_array(current).ok_or(LinkError::Malformed)?),
                })
            }
            (Kind::Community, [server_name, space_id])
                if account_id::is_server_name(server_name) && is_space_id(space_id) =>
            {
                Ok(Link::Community {
                    server_name: server_name.clone(),
                    space_id: space_id.clone(),
                })
            }
            (Kind::Migration, [_, user_id, device_id, public_key, key, addresses]) => {
                let public_key = b64::decode_array(public_key).ok_or(LinkError::Malformed)?;
                let key = Zeroizing::new(b64::decode_array(key).ok_or(LinkError::Malformed)?);
                let addresses = decode_addresses(addresses).ok_or(LinkError::Malformed)?;
                MigrationCode::new(user_id, device_id, &public_key, &key, addresses).map(Link::Migration)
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

fn user_fragment(user_id: &str, master_key: &[u8; 32], current_key: Option<&[u8; 32]>) -> Result<String, LinkError> {
    if !is_user_id(user_id) || is_key_identity(user_id) != current_key.is_some() {
        return Err(LinkError::Malformed);
    }
    let mut fragment = format!("{}/{}", encode_segment(user_id), b64::encode(master_key));
    if let Some(current_key) = current_key {
        fragment.push('/');
        fragment.push_str(&b64::encode(current_key));
    }
    Ok(fragment)
}

fn community_fragment(server_name: &str, space_id: &str) -> Result<String, LinkError> {
    if !account_id::is_server_name(server_name) || !is_space_id(space_id) {
        return Err(LinkError::Malformed);
    }
    Ok(format!("{}/{}", encode_segment(server_name), encode_segment(space_id)))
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
/// name (account-id.md, so in lower case), at most 255 characters.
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

/// A user ID in the form of a key identity (account-id.md), whose user link
/// carries the current key.
pub fn is_key_identity(user_id: &str) -> bool {
    matches!(
        account_id::parse(user_id),
        Ok(account_id::AccountId {
            kind: account_id::AccountKind::Key,
            ..
        })
    )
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

/// 1 to 4 addresses, each one [`local_address_allowed`] allows (C2, the rule
/// both the new and the old phone use), none twice. An IPv6 flow label is
/// refused too: the code cannot carry it, so it would not read back.
fn addresses_ok(addresses: &[SocketAddr]) -> bool {
    (1..=MAX_ADDRESSES).contains(&addresses.len())
        && addresses.iter().enumerate().all(|(i, address)| {
            let no_flow = match address {
                SocketAddr::V4(_) => true,
                SocketAddr::V6(v6) => v6.flowinfo() == 0,
            };
            local_address_allowed(address) && no_flow && !addresses[..i].contains(address)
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
    use usir_types::identity::{
        AccountKind, ChainComparison, ChainEnd, KeyIdentityCheck, KnownAccounts, MasterKeyBinding,
    };

    use super::*;

    const SITE: Site<'static> = Site {
        website_domain: "usir.example",
        link_scheme: "usir",
    };
    const USER: &str = "@alice:hs1.usir.test";
    const KEY_USER: &str = "@kaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:hs1.usir.test";

    fn code() -> MigrationCode {
        let addresses = vec![
            "192.168.1.20:40123".parse().unwrap(),
            "[fd00::20]:40123".parse().unwrap(),
        ];
        MigrationCode::new(USER, "ABCDEFGHIJKLMNOP", &[5; 32], &[7; 32], addresses).unwrap()
    }

    #[test]
    fn links_read_back() {
        let key = [9; 32];
        for (user_id, current_key) in [(USER, None), (KEY_USER, Some([3; 32]))] {
            for link in [
                SITE.user_link(user_id, &key, current_key.as_ref()).unwrap(),
                SITE.user_app_link(user_id, &key, current_key.as_ref()).unwrap(),
            ] {
                assert_eq!(
                    SITE.parse(&link),
                    Ok(Link::User {
                        user_id: user_id.to_owned(),
                        master_key: key,
                        current_key
                    })
                );
            }
        }
        let space = format!("!{}", "A".repeat(43));
        for link in [
            SITE.community_link("[::1]:8448", &space).unwrap(),
            SITE.community_app_link("[::1]:8448", &space).unwrap(),
        ] {
            assert_eq!(
                SITE.parse(&link),
                Ok(Link::Community {
                    server_name: "[::1]:8448".to_owned(),
                    space_id: space.clone()
                })
            );
        }
        let link = SITE.migration_link(&code());
        assert_eq!(link.split('/').count(), 8, "{}", link.as_str());
        assert_eq!(SITE.parse(&link), Ok(Link::Migration(code())));
        assert_eq!(code().public_key(), &[5; 32]);
    }

    /// What a check of `user` found, with the master key and the declared key
    /// of these bytes.
    fn found(user: &str, master_key: Option<u8>, declared: Option<u8>) -> IdentityCheck {
        let end = |byte: u8| ChainEnd {
            length: 1,
            key: IdentityPublicKey::new(b64::encode(&[byte; 32])),
        };
        let declaration = match declared {
            Some(byte) => DeclarationStatus::Valid {
                chain: ChainComparison::New,
                presented: end(byte),
                ts: 1,
                master_key: MasterKeyBinding::New,
            },
            None => DeclarationStatus::Missing,
        };
        let is_key_identity = is_key_identity(user);
        IdentityCheck {
            user_id: UserId::new(user),
            kind: if is_key_identity {
                AccountKind::Key
            } else {
                AccountKind::Regular
            },
            master_key: master_key.map(|byte| MasterKey::new(encode_master_key(&[byte; 32]))),
            verified: false,
            verified_in_person: false,
            accepted: None,
            accepted_in_person: false,
            not_as_scanned: false,
            key_identity: is_key_identity.then_some(KeyIdentityCheck {
                declaration,
                remembered: None,
                accounts: KnownAccounts::None,
            }),
        }
    }

    #[test]
    fn a_user_link_names_one_identity_of_one_account() {
        let link = |user: &str, master_key: u8, current_key: Option<u8>| {
            let current_key = current_key.map(|byte| [byte; 32]);
            let link = SITE.user_link(user, &[master_key; 32], current_key.as_ref()).unwrap();
            SITE.parse(&link).unwrap()
        };
        let regular = link(USER, 9, None);
        assert!(regular.names(&found(USER, Some(9), None)));
        assert!(!regular.names(&found(USER, Some(8), None)));
        assert!(!regular.names(&found(USER, None, None)));
        assert!(!regular.names(&found("@bob:hs1.usir.test", Some(9), None)));

        let key_identity = link(KEY_USER, 9, Some(3));
        assert!(key_identity.names(&found(KEY_USER, Some(9), Some(3))));
        // From before the key was replaced, or of another chain.
        assert!(!key_identity.names(&found(KEY_USER, Some(9), Some(4))));
        assert!(!key_identity.names(&found(KEY_USER, Some(8), Some(3))));
        // No server shows a current key, so there is nothing to compare.
        assert!(key_identity.names(&found(KEY_USER, Some(9), None)));

        let space = format!("!{}", "A".repeat(43));
        let community = SITE.community_link("hs1.usir.test", &space).unwrap();
        assert!(!SITE.parse(&community).unwrap().names(&found(USER, Some(9), None)));
    }

    #[test]
    fn links_are_written_only_when_they_read_back() {
        let key = [9; 32];
        let space = format!("!{}", "A".repeat(43));
        assert!(is_key_identity(KEY_USER) && !is_key_identity(USER));
        assert_eq!(
            SITE.user_link(KEY_USER, &key, None),
            Err(LinkError::Malformed),
            "no current key"
        );
        assert_eq!(
            SITE.user_link(USER, &key, Some(&key)),
            Err(LinkError::Malformed),
            "not a key identity"
        );
        for user_id in ["@Alice:hs1.usir.test", "@alice:HS1.usir.test", "alice", "@alice:"] {
            assert_eq!(
                SITE.user_link(user_id, &key, None),
                Err(LinkError::Malformed),
                "{user_id}"
            );
            assert_eq!(
                SITE.user_app_link(user_id, &key, None),
                Err(LinkError::Malformed),
                "{user_id}"
            );
        }
        for server_name in ["HS1.usir.test", "", "hs1.usir.test/x", "[::FFFF:1.2.3.4]"] {
            assert_eq!(
                SITE.community_link(server_name, &space),
                Err(LinkError::Malformed),
                "{server_name}"
            );
        }
        for space_id in [
            "!short",
            &format!("${}", "A".repeat(43)),
            &format!("!{}", "+".repeat(43)),
        ] {
            assert_eq!(
                SITE.community_app_link("hs1.usir.test", space_id),
                Err(LinkError::Malformed),
                "{space_id}"
            );
        }
    }

    #[test]
    fn white_space_around_a_link_is_trimmed_and_nothing_else() {
        let link = SITE.user_link(USER, &[9; 32], None).unwrap();
        let read = SITE.parse(&link);
        for padded in [
            format!(" {link}"),
            format!("{link}\n"),
            format!("\t{link}\r\n"),
            format!("\x0c{link} "),
        ] {
            assert_eq!(SITE.parse(&padded), read, "{padded:?}");
        }
        for padded in [
            format!("\u{a0}{link}"),
            format!("{link}\u{200b}"),
            format!("{link}\u{3000}"),
        ] {
            assert_ne!(SITE.parse(&padded), read, "{padded:?}");
        }
        assert_eq!(SITE.parse(" \t\r\n"), Err(LinkError::NotAUsirLink));
        let longest = format!("https://usir.example/u#{}", "a".repeat(MAX_LINK_BYTES - 23));
        assert_eq!(longest.len(), MAX_LINK_BYTES);
        assert_eq!(SITE.parse(&format!("  {longest}\n")), Err(LinkError::Malformed));
        assert_eq!(SITE.parse(&format!("{longest}a")), Err(LinkError::TooLong));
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
    fn an_identity_token_has_three_parts() {
        for token in ["a.b.c", "eyJ-_9.Zz.0"] {
            assert!(is_jwt(token), "{token}");
        }
        for other in [
            "", "a", "a.b", "a.b.c.d", ".b.c", "a..c", "a.b.", "a.b c.d", "a.b.c=", "a.b+.c", "a.b.é",
        ] {
            assert!(!is_jwt(other), "{other:?}");
        }
    }

    #[test]
    fn a_migration_code_is_the_invite_of_a_phone() {
        let (phone, invite) = code().to_invite();
        assert_eq!(phone.user_id.as_str(), USER);
        assert_eq!(MigrationCode::of_invite(&phone, &invite), Ok(code()));
        // The channel has changed, and this code says nothing of that.
        let version = MIGRATION_VERSION + 1;
        let newer = MigrationCode::of_invite(&phone, &LocalInvite { version, ..invite });
        assert_eq!(newer, Err(LinkError::UnsupportedVersion));
    }

    #[test]
    fn migration_codes_refuse_what_links_md_forbids() {
        let ok: SocketAddr = "10.0.0.7:40000".parse().unwrap();
        let user = USER;
        let device = "ABCDEFGHIJKLMNOP";
        let new = |addresses: Vec<SocketAddr>| MigrationCode::new(user, device, &[2; 32], &[1; 32], addresses);
        assert!(new(vec![ok]).is_ok());
        for allowed in [
            "169.254.3.4:9",
            "100.64.0.1:9",
            "8.8.8.8:9",
            "[fd00::1]:9",
            "[2001:db8::1]:9",
        ] {
            assert!(new(vec![allowed.parse().unwrap()]).is_ok(), "{allowed}");
        }
        assert_eq!(new(vec![]), Err(LinkError::Malformed));
        assert_eq!(new(vec![ok; 2]), Err(LinkError::Malformed), "twice");
        for refused in [
            "10.0.0.7:0",
            "0.0.0.0:1",
            "127.0.0.1:1",
            "127.1.2.3:1",
            "224.0.0.251:1",
            "239.255.255.250:1",
            "255.255.255.255:1",
            "[::]:1",
            "[::1]:1",
            "[ff02::fb]:1",
            "[fe80::1]:1",
            "[febf::1]:1",
            "[::ffff:10.0.0.7]:1",
            "[fe80::1%2]:1",
            "[fd00::1%2]:1",
        ] {
            assert_eq!(
                new(vec![refused.parse().unwrap()]),
                Err(LinkError::Malformed),
                "{refused}"
            );
            assert_eq!(
                new(vec![ok, refused.parse().unwrap()]),
                Err(LinkError::Malformed),
                "{refused} after a good one"
            );
        }
        let flow = SocketAddr::V6(std::net::SocketAddrV6::new("fd00::1".parse().unwrap(), 9, 7, 0));
        assert_eq!(new(vec![flow]), Err(LinkError::Malformed), "flow label");
        let five = (1..=5).map(|i| SocketAddr::new([10, 0, 0, i].into(), 1)).collect();
        assert_eq!(new(five), Err(LinkError::Malformed));
        assert_eq!(
            MigrationCode::new(user, "abcdefghijklmnop", &[2; 32], &[1; 32], vec![ok]),
            Err(LinkError::Malformed)
        );
        assert_eq!(
            MigrationCode::new("alice", device, &[2; 32], &[1; 32], vec![ok]),
            Err(LinkError::Malformed)
        );
        assert_eq!(
            MigrationCode::new("@alice:HS1.usir.test", device, &[2; 32], &[1; 32], vec![ok]),
            Err(LinkError::Malformed)
        );
        assert_eq!(
            MigrationCode::new(user, device, &[0; 32], &[1; 32], vec![ok]),
            Err(LinkError::Malformed),
            "public key all zeros"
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
    fn the_login_pages_ask_for_a_token_after_the_hash() {
        let query = |service| {
            let page = SITE.login_page(service, "the-nonce", "the-state");
            let page = url::Url::parse(&page).unwrap();
            let host = page.host_str().unwrap().to_owned();
            assert!(!page.query().unwrap().contains('+'), "{page}");
            let mut query: Vec<_> = page.query_pairs().into_owned().collect();
            let common = [
                ("redirect_uri", "https://usir.example/oidc"),
                ("nonce", "the-nonce"),
                ("state", "the-state"),
            ];
            for (name, value) in common {
                let at = query.iter().position(|(n, v)| n == name && v == value);
                query.remove(at.unwrap_or_else(|| panic!("{name} in {page}")));
            }
            (host, query)
        };
        let pairs = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            let owned = |(name, value): &(&str, &str)| ((*name).to_owned(), (*value).to_owned());
            pairs.iter().map(owned).collect()
        };
        assert_eq!(
            query(LoginService::Google),
            (
                "accounts.google.com".to_owned(),
                pairs(&[
                    ("client_id", GOOGLE_WEB_CLIENT_ID),
                    ("response_type", "id_token"),
                    ("scope", "openid email"),
                    ("prompt", "select_account"),
                ])
            )
        );
        // With a scope Apple would only send a form, which the page of the
        // website cannot read.
        assert_eq!(
            query(LoginService::Apple),
            (
                "appleid.apple.com".to_owned(),
                pairs(&[
                    ("client_id", APPLE_SERVICES_ID),
                    ("response_type", "code id_token"),
                    ("response_mode", "fragment"),
                ])
            )
        );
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
