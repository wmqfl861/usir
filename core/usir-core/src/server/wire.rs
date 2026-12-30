// SPDX-License-Identifier: AGPL-3.0-only

//! The answers of C3 as they are on the wire, and what they become: here
//! those of `client-auth.yaml`. Fields that this version does not know are
//! ignored: a newer server may have more.

pub(super) mod communities;
pub(super) mod own_data;
pub(super) mod reports;
pub(super) mod standing;

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Map, Value};
use usir_security::b64;
use usir_types::crypto::ReauthCredential;
use usir_types::server_api::{
    self as api, Announcement, Challenge, CodeSent, CodeSession, KeyChallenge, LoginGuard, LoginMethod, LoginResult,
    OperatorContact, Reauthenticated, RelayCredentials, ServerAddress, ServerInfo, ServerLimits, ServerRetention,
    ServiceNonce, Takeover,
};
use usir_types::{DeviceId, ErrorKind, Result, Timestamp, UserId, UsirError};

use super::http::Answer;

/// An answer that becomes a `T` of C2.
pub(super) trait Wire<T>: for<'de> Deserialize<'de> {
    /// Checks what C3 promises and the app counts on. `server` is the one
    /// that answered.
    fn check(self, answer: &Answer, server: &ServerAddress) -> Result<T>;
}

/// Reads `answer` as a `W` and makes what C2 has of it.
pub(super) fn read<W: Wire<T>, T>(answer: &Answer, server: &ServerAddress) -> Result<T> {
    answer.read::<W>()?.check(answer, server)
}

/// An answer that says only that it worked.
#[derive(Deserialize)]
pub(super) struct Done {}

impl Wire<()> for Done {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<()> {
        Ok(())
    }
}

#[derive(Deserialize)]
pub(super) struct Info {
    server_name: String,
    module_version: String,
    registration: Registration,
    retention: Map<String, Value>,
    limits: Map<String, Value>,
    relay: Relay,
    directory: bool,
    announcements: Vec<Value>,
    /// Servers from before 0.5.6 have none.
    #[serde(default)]
    contact: Value,
}

#[derive(Deserialize)]
struct Registration {
    methods: Vec<String>,
    #[serde(default)]
    login_methods: Vec<String>,
    invite_code_required: bool,
}

#[derive(Deserialize)]
struct Relay {
    available: bool,
    max_file_bytes: Option<u64>,
}

#[derive(Deserialize)]
struct WireAnnouncement {
    id: String,
    ts: i64,
    title: Option<String>,
    body: String,
    lang: Option<String>,
}

/// The most characters of a version that are kept.
const MAX_VERSION_CHARS: usize = 64;

/// How many announcements there are at most, and how many characters their
/// titles and texts have (C3).
const MAX_ANNOUNCEMENTS: usize = 10;
const MAX_TITLE_CHARS: usize = 200;
const MAX_BODY_CHARS: usize = 10_000;

/// How long the email address and the web page of an operator are at most
/// (C3).
const MAX_EMAIL_BYTES: usize = 254;
const MAX_PAGE_BYTES: usize = 500;

impl Wire<ServerInfo> for Info {
    fn check(self, _: &Answer, server: &ServerAddress) -> Result<ServerInfo> {
        if self.server_name != server.name {
            // Neither name: a log must not say where somebody has an account.
            return Err(UsirError::new(
                ErrorKind::Conflict,
                api::codes::SERVER_MISMATCH,
                "the server has another name than the one it was asked for",
            ));
        }
        // The methods that this version knows, each once.
        let methods = |lists: &[&[String]]| {
            let named = |method: &LoginMethod| lists.iter().any(|list| list.iter().any(|name| name == method.as_str()));
            LoginMethod::ALL.into_iter().filter(named).collect()
        };
        let days = |key: &str| number(&self.retention, key);
        let limit = |key: &str| number(&self.limits, key);
        Ok(ServerInfo {
            version: self.module_version.chars().take(MAX_VERSION_CHARS).collect(),
            sign_up_methods: methods(&[&self.registration.methods]),
            login_methods: methods(&[&self.registration.methods, &self.registration.login_methods]),
            invite_code_required: self.registration.invite_code_required,
            retention: ServerRetention {
                dm_days: days("dm_days"),
                community_days_default: days("community_days_default"),
                community_days_min: days("community_days_min"),
                community_days_max: days("community_days_max"),
            },
            limits: ServerLimits {
                owned_communities: limit("owned_communities"),
                joined_communities: limit("joined_communities"),
                members: limit("members"),
                channels: limit("channels"),
                file_bytes: self.limits.get("max_file_bytes").and_then(Value::as_u64),
            },
            relay_available: self.relay.available,
            relay_max_file_bytes: self.relay.max_file_bytes,
            directory: self.directory,
            announcements: self
                .announcements
                .into_iter()
                .filter_map(announcement)
                .take(MAX_ANNOUNCEMENTS)
                .collect(),
            contact: contact(&self.contact),
            server_name: self.server_name,
        })
    }
}

fn number(fields: &Map<String, Value>, key: &str) -> Option<u32> {
    u32::try_from(fields.get(key)?.as_u64()?).ok()
}

/// An announcement; one that cannot be read does not make the server
/// unusable. The app shows it as it is, so it gets no more than C3 allows.
fn announcement(value: Value) -> Option<Announcement> {
    let wire: WireAnnouncement = serde_json::from_value(value).ok()?;
    let of_an_id = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    if wire.id.len() != 22 || !wire.id.bytes().all(of_an_id) {
        return None;
    }
    let is_tag = |tag: &String| tag.len() <= 35 && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let title = wire.title.map(|title| plain(&title, MAX_TITLE_CHARS, |_| false));
    Some(Announcement {
        id: wire.id,
        updated: Timestamp::said_by_server(wire.ts),
        title: title.filter(|title| !title.is_empty()),
        body: plain(&wire.body, MAX_BODY_CHARS, |c| c == '\n' || c == '\t'),
        language: wire.lang.filter(is_tag),
    })
}

/// How to reach the operator. The app shows it to people who look for help,
/// so what is not in the form of C3 is left out: nothing in it can look like
/// something that it is not.
fn contact(fields: &Value) -> OperatorContact {
    let text = |key: &str| fields.get(key).and_then(Value::as_str);
    OperatorContact {
        email: text("email").filter(|email| is_email(email)).map(str::to_owned),
        page: text("page").filter(|page| is_page(page)).map(str::to_owned),
    }
}

/// Whether `text` is one email address, in ASCII.
fn is_email(text: &str) -> bool {
    let of_a_name = |b: u8| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b);
    let fits =
        |(name, host): (&str, &str)| (1..=64).contains(&name.len()) && name.bytes().all(of_a_name) && is_host(host);
    text.len() <= MAX_EMAIL_BYTES && text.split_once('@').is_some_and(fits)
}

/// Whether `text` is an `https://` address of a host with a dot in its name,
/// with no user name before it, and with nothing in it that no address has.
fn is_page(text: &str) -> bool {
    let of_an_address = |b: u8| b.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=%".contains(&b);
    let Some(rest) = text.strip_prefix("https://") else {
        return false;
    };
    let (authority, _) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let (host, port) = authority.split_once(':').unwrap_or((authority, "443"));
    let is_port = (1..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit());
    text.len() <= MAX_PAGE_BYTES && text.bytes().all(of_an_address) && is_host(host) && is_port
}

/// Whether `name` is the name of a host, in ASCII and with a dot in it.
fn is_host(name: &str) -> bool {
    let is_label = |label: &str| {
        (1..=63).contains(&label.len())
            && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    name.contains('.') && name.split('.').all(is_label)
}

/// The first `max` characters of `text` without its control characters,
/// except those that `stays` keeps, and without those that turn around the
/// text next to them, which would then seem to say something else.
fn plain(text: &str, max: usize, stays: fn(char) -> bool) -> String {
    let turns_around = |c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let shown = text
        .chars()
        .filter(|c| stays(*c) || !(c.is_control() || turns_around(*c)));
    shown.take(max).collect()
}

#[derive(Deserialize)]
pub(super) struct Puzzle {
    challenge_id: String,
    alg: String,
    /// Another `alg` has others.
    params: Value,
    expires_ts: i64,
}

#[derive(Deserialize)]
struct PuzzleParams {
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
    hash_bytes: u32,
    salt: String,
    difficulty: u32,
}

impl Wire<Challenge> for Puzzle {
    fn check(self, answer: &Answer, _: &ServerAddress) -> Result<Challenge> {
        let unsupported = || super::unsupported_server("the puzzle is of another kind, or too hard");
        if self.alg != "argon2id" {
            return Err(unsupported());
        }
        let params: PuzzleParams = serde_json::from_value(self.params).map_err(|_| answer.not_as_agreed("puzzle"))?;
        let challenge = Challenge {
            challenge_id: self.challenge_id,
            memory_kib: params.memory_kib,
            iterations: params.iterations,
            salt: bytes(answer, &params.salt)?,
            difficulty: params.difficulty,
            valid_for: answer.time_until(self.expires_ts),
        };
        let known = params.parallelism == 1 && params.hash_bytes == 32;
        match known && challenge.is_bearable() {
            true => Ok(challenge),
            false => Err(unsupported()),
        }
    }
}

/// The answer to a request for a code, at a login or a second verification.
#[derive(Deserialize)]
pub(super) struct Sent {
    #[serde(alias = "reauth_id")]
    session_id: String,
    expires_ts: i64,
    #[serde(default)]
    resend_after_ms: u64,
}

impl Sent {
    pub(super) fn check(self, answer: &Answer, method: LoginMethod) -> CodeSent {
        CodeSent {
            session: CodeSession {
                method,
                id: self.session_id,
            },
            valid_for: answer.time_until(self.expires_ts),
            resend_after: Duration::from_millis(self.resend_after_ms),
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Login {
    login_token: String,
    user_id: UserId,
    device_id: String,
    new_account: bool,
    takeover_required: bool,
    expires_in_ms: u64,
}

impl Wire<LoginResult> for Login {
    fn check(self, answer: &Answer, server: &ServerAddress) -> Result<LoginResult> {
        Ok(LoginResult {
            login_token: self.login_token,
            user_id: own_account(answer, server, self.user_id)?,
            device_id: device(answer, self.device_id)?,
            new_account: self.new_account,
            takeover_required: self.takeover_required,
            valid_for: Duration::from_millis(self.expires_in_ms),
        })
    }
}

#[derive(Deserialize)]
pub(super) struct Nonce {
    server_nonce: String,
    expires_ts: i64,
}

impl Wire<ServiceNonce> for Nonce {
    fn check(self, answer: &Answer, _: &ServerAddress) -> Result<ServiceNonce> {
        Ok(ServiceNonce {
            server_nonce: bytes(answer, &self.server_nonce)?,
            valid_for: answer.time_until(self.expires_ts),
        })
    }
}

#[derive(Deserialize)]
pub(super) struct ForKey {
    challenge: String,
    expires_ts: i64,
}

impl Wire<KeyChallenge> for ForKey {
    fn check(self, answer: &Answer, _: &ServerAddress) -> Result<KeyChallenge> {
        Ok(KeyChallenge {
            challenge: bytes(answer, &self.challenge)?,
            valid_for: answer.time_until(self.expires_ts),
        })
    }
}

#[derive(Deserialize)]
pub(super) struct ReauthStarted {
    reauth_id: String,
    expires_ts: i64,
}

impl Wire<api::ReauthStarted> for ReauthStarted {
    fn check(self, answer: &Answer, _: &ServerAddress) -> Result<api::ReauthStarted> {
        Ok(api::ReauthStarted {
            reauth_id: bytes(answer, &self.reauth_id)?,
            valid_for: answer.time_until(self.expires_ts),
        })
    }
}

#[derive(Deserialize)]
pub(super) struct Credential {
    credential: String,
    expires_ts: i64,
    user_id: UserId,
}

impl Wire<Reauthenticated> for Credential {
    fn check(self, answer: &Answer, server: &ServerAddress) -> Result<Reauthenticated> {
        Ok(Reauthenticated {
            user_id: own_account(answer, server, self.user_id)?,
            credential: ReauthCredential::new(self.credential),
            valid_for: answer.time_until(self.expires_ts),
        })
    }
}

#[derive(Deserialize)]
pub(super) struct TakeoverState {
    state: String,
    new_device_id: Option<String>,
    expires_ts: Option<i64>,
}

impl Wire<Option<Takeover>> for TakeoverState {
    fn check(self, answer: &Answer, _: &ServerAddress) -> Result<Option<Takeover>> {
        match (self.state.as_str(), self.new_device_id, self.expires_ts) {
            ("none", _, _) => Ok(None),
            ("pending", Some(new_device), Some(expires_ts)) => Ok(Some(Takeover {
                new_device: device(answer, new_device)?,
                valid_for: answer.time_until(expires_ts),
            })),
            _ => Err(answer.not_as_agreed("no takeover")),
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Guard {
    available: bool,
    enabled: bool,
    set_ts: Option<i64>,
    #[serde(default)]
    wrong_attempts: u32,
    last_wrong_ts: Option<i64>,
}

impl Wire<LoginGuard> for Guard {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<LoginGuard> {
        Ok(LoginGuard {
            available: self.available,
            enabled: self.enabled,
            set: self.set_ts.map(Timestamp::said_by_server),
            wrong_attempts: self.wrong_attempts,
            last_wrong: self.last_wrong_ts.map(Timestamp::said_by_server),
        })
    }
}

/// The most addresses of a relay that C3 has.
const MAX_RELAY_URIS: usize = 10;

#[derive(Deserialize)]
pub(super) struct RelayAccess {
    username: String,
    password: String,
    ttl_ms: u64,
    uris: Vec<String>,
    max_file_bytes: u64,
}

impl Wire<RelayCredentials> for RelayAccess {
    fn check(self, answer: &Answer, _: &ServerAddress) -> Result<RelayCredentials> {
        let of_a_relay = |uri: &String| uri.starts_with("turn:") || uri.starts_with("turns:");
        let uris: Vec<_> = self.uris.into_iter().filter(of_a_relay).take(MAX_RELAY_URIS).collect();
        if uris.is_empty() {
            return Err(answer.not_as_agreed("no address of a relay"));
        }
        Ok(RelayCredentials {
            uris,
            username: self.username,
            password: self.password,
            valid_for: Duration::from_millis(self.ttl_ms),
            max_file_bytes: self.max_file_bytes,
        })
    }
}

/// `N` bytes in base64url.
fn bytes<const N: usize>(answer: &Answer, text: &str) -> Result<[u8; N]> {
    b64::decode_array(text).ok_or_else(|| answer.not_as_agreed("not the bytes"))
}

/// An account of the server that answered: it can answer for no other.
fn own_account(answer: &Answer, server: &ServerAddress, user_id: UserId) -> Result<UserId> {
    let named = user_id.localpart().is_some_and(|localpart| !localpart.is_empty());
    match named && user_id.server_name() == Some(&server.name) {
        true => Ok(user_id),
        false => Err(answer.not_as_agreed("not an account of this server")),
    }
}

/// A device ID as C3 has it. It names a directory on the phone.
fn device(answer: &Answer, id: String) -> Result<DeviceId> {
    let made_by_the_server = id.len() == 16 && id.bytes().all(|b| matches!(b, b'A'..=b'Z' | b'2'..=b'7'));
    match made_by_the_server {
        true => Ok(DeviceId::new(id)),
        false => Err(answer.not_as_agreed("no device ID")),
    }
}
