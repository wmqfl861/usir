// SPDX-License-Identifier: AGPL-3.0-only

//! U社 servers in memory: [`FakeServer`] is the fake of [`ServerApi`], on
//! the accounts and devices of a [`FakeMatrix`], and [`FakeServers`] finds
//! it by its name.
//!
//! A login here ends with a token that the clients of the [`FakeMatrix`] log
//! in with, and what the server modules do to an account shows there: a
//! takeover that is completed logs the other devices out. Keys are those of
//! [`crate::identity::FakeIdentity`], and nobody signs anything for real.
//!
//! What a server answers follows C3 (`contracts/http/client-auth.yaml`,
//! `client-community.yaml`, and the directory and the reports in
//! `client-governance.yaml`), in the order in which the server modules look
//! at things; the conformance suite ([`conformance`]) compares the two. Left
//! out: how often an address or an account may ask for something, except for
//! one code a minute and twenty reports a day; what else than its rooms and
//! messages the server keeps about an account; that a login passphrase must
//! not be a common one; the wait after several wrong ones; and that new key
//! identities may own and join fewer communities.
//!
//! Test controls are the methods of [`FakeServer`]: what the server says
//! about itself ([`FakeServer::set_info`]), the codes and identity tokens
//! that come from elsewhere ([`FakeServer::last_code`],
//! [`FakeServer::sign_in`]), invite codes, accounts that replaced their key
//! ([`FakeServer::add_key_account`]) or that the operator suspended
//! ([`FakeServer::set_suspension`]) or stopped
//! ([`FakeServer::stop_account`]), and a network that loses a request or an
//! answer ([`FakeServer::set_reachable`], [`FakeServer::lose_next_answer`]).
//! What there is of communities outside of the [`FakeMatrix`] comes from
//! [`FakeServer::add_community_elsewhere`], [`FakeServer::set_directory`] and
//! [`FakeServer::add_file`]. The reports that came in are in
//! [`FakeServer::reports`], and [`FakeServer::decide_report`] deals with one.

mod communities;
pub mod conformance;
mod media;
mod own_data;
mod reports;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use argon2::{Algorithm, Argon2, Block, Params, Version};
use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};
use usir_types::crypto::ReauthCredential;
use usir_types::error::codes::{M_FORBIDDEN, M_INVALID_PARAM, M_LIMIT_EXCEEDED, M_USER_DEACTIVATED, M_USER_SUSPENDED};
use usir_types::error_codes::{self, *};
use usir_types::identity::{IdentityPublicKey, MAX_ROTATIONS};
use usir_types::media::{MediaClaim, MediaDeclaration};
use usir_types::server_api::{
    Challenge, ChallengeAnswer, Closing, CodeAddress, CodeSent, CodeSession, CommunityMedia, CommunityPreview,
    Deletion, DirectoryCategory, DirectoryPage, DirectoryQuery, FoundServer, KeyChallenge, KeyLogin, ListingStatus,
    LoginGuard, LoginMethod, LoginResult, LoginService, MediaUsage, NewCommunity, NewReport, OperatorContact,
    OwnDataPage, OwnReports, Reachability, ReauthProof, ReauthScope, ReauthSigner, ReauthStarted, Reauthenticated,
    RelayCredentials, ReportOperator, ReportReceipt, ReportTarget, ServerAddress, ServerInfo, ServerLimits,
    ServerRetention, ServiceLogin, ServiceNonce, Standing, Suspension, Takeover, codes,
};
use usir_types::{
    CommunityRef, DeviceId, ErrorKind, EventId, Result, RoomId, ServerApi, Servers, Timestamp, UserId, UsirError,
};

pub use self::communities::FakeDirectory;
pub use self::media::file_of;
pub use self::reports::TakenReport;
use crate::identity;
use crate::matrix::{FakeMatrix, FileLimits, LARGEST_FILE};

const MINUTE: Duration = Duration::from_secs(60);
/// How long most things count: codes, puzzles, nonces, credentials.
const TEN_MINUTES: Duration = Duration::from_secs(600);
/// How long a key has to sign something.
const FIVE_MINUTES: Duration = Duration::from_secs(300);
/// How long a login token counts; the fake takes it later as well.
const LOGIN_TOKEN: Duration = Duration::from_secs(120);

/// How many wrong codes end a session.
const CODE_ATTEMPTS: i64 = 5;

/// Servers that can be found by their name.
#[derive(Clone, Default)]
pub struct FakeServers {
    servers: Arc<Mutex<BTreeMap<String, Found>>>,
}

#[derive(Clone)]
enum Found {
    Server(FakeServer),
    /// Something else answers there.
    NoneOfOurs,
}

impl FakeServers {
    /// No server yet: nothing answers at any name.
    pub fn new() -> Self {
        Self::default()
    }

    /// `server` can be found by its name from now on.
    pub fn add(&self, server: &FakeServer) {
        self.add_at(&server.matrix.server_name(), server);
    }

    /// Test control: `server` answers at `name`, and still calls itself by
    /// its own name.
    pub fn add_at(&self, name: &str, server: &FakeServer) {
        self.lock().insert(name.to_owned(), Found::Server(server.clone()));
    }

    /// Test control: what answers at `name` is no U社 server.
    pub fn add_other(&self, name: &str) {
        self.lock().insert(name.to_owned(), Found::NoneOfOurs);
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Found>> {
        self.servers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl Servers for FakeServers {
    async fn find(&self, name: &str) -> Result<FoundServer> {
        let name = name.trim().to_ascii_lowercase();
        let allowed = |b: u8| b.is_ascii_alphanumeric() || b".-:[]".contains(&b);
        if name.is_empty() || !name.bytes().all(allowed) {
            return Err(UsirError::invalid_input("not the name of a server"));
        }
        let found = self.lock().get(&name).cloned();
        match found {
            None => Err(UsirError::network("no server at that name")),
            Some(Found::NoneOfOurs) => Err(UsirError::new(
                ErrorKind::Unsupported,
                codes::SERVER_UNSUPPORTED,
                "no U社 server at that name",
            )),
            Some(Found::Server(server)) => {
                let api = server.at(&name, None);
                Ok(FoundServer {
                    info: api.server_info().await?,
                    api: Arc::new(api),
                })
            }
        }
    }

    fn open(&self, address: &ServerAddress, access_token: Option<&str>) -> Arc<dyn ServerApi> {
        match self.lock().get(&address.name) {
            Some(Found::Server(server)) => Arc::new(server.at(&address.name, access_token)),
            _ => Arc::new(Nobody(address.clone())),
        }
    }
}

/// The interfaces of a server that is not there.
struct Nobody(ServerAddress);

#[async_trait]
impl ServerApi for Nobody {
    fn address(&self) -> &ServerAddress {
        &self.0
    }

    fn server_time(&self) -> Option<Timestamp> {
        None
    }

    async fn server_info(&self) -> Result<ServerInfo> {
        Err(UsirError::network("no server at that name"))
    }
}

/// A U社 server in memory. Clones are the same server.
#[derive(Clone)]
pub struct FakeServer {
    matrix: FakeMatrix,
    state: Arc<Mutex<State>>,
}

struct State {
    info: ServerInfo,
    deliveries_fail: bool,
    difficulty: u32,
    challenges: HashMap<String, OpenChallenge>,
    /// How many accounts each invite code is still good for.
    invite_codes: BTreeMap<String, u32>,
    code_sessions: HashMap<String, OpenCode>,
    /// The code and the time of the last one that went to each address.
    sent: HashMap<CodeAddress, (String, Timestamp)>,
    /// What the login services know about the tokens they gave out.
    id_tokens: HashMap<String, IdToken>,
    server_nonces: HashMap<[u8; 32], (LoginService, Timestamp)>,
    key_challenges: HashMap<[u8; 32], Timestamp>,
    reauths: HashMap<[u8; 32], OpenReauth>,
    credentials: HashMap<String, Credential>,
    accounts: BTreeMap<UserId, Account>,
    /// What the operator says about the accounts that they suspended.
    suspensions: BTreeMap<UserId, Suspension>,
    /// The accounts that wait for their other devices to be logged out, each
    /// with the device that stays; `None` when they do not have to.
    to_log_out: Option<Vec<(UserId, DeviceId)>>,
    hides_takeovers: bool,
    slow_to_delete: bool,
    relay: Option<Duration>,
    communities: communities::Communities,
    /// How much the files of an account and of a community may take.
    file_limits: FileLimits,
    /// Those that came in, the first one first.
    reports: Vec<TakenReport>,
}

struct OpenChallenge {
    method: LoginMethod,
    challenge: Challenge,
    until: Timestamp,
}

struct OpenCode {
    to: CodeAddress,
    code: String,
    attempts: i64,
    until: Timestamp,
    purpose: CodePurpose,
}

enum CodePurpose {
    Login { invite_code: Option<String> },
    Reauth(ReauthScope, UserId),
}

struct IdToken {
    service: LoginService,
    person: String,
    nonce: String,
}

struct OpenReauth {
    scope: ReauthScope,
    user: UserId,
    signer: ReauthSigner,
    until: Timestamp,
}

struct Credential {
    user: UserId,
    scope: ReauthScope,
    until: Timestamp,
}

struct Account {
    owner: Owner,
    login_guard: Option<Guard>,
    deactivated: bool,
    /// The operator has deactivated it: what it logged in with stays taken.
    banned: bool,
    owned_communities: i64,
}

/// What an account logs in with.
#[derive(Clone, PartialEq, Eq)]
enum Owner {
    Address(CodeAddress),
    /// Somebody's account at a login service.
    Person(LoginService, String),
    /// The keys of a key identity, the one it has now at the end.
    Keys(Vec<IdentityPublicKey>),
}

struct Guard {
    passphrase: String,
    set: Timestamp,
    wrong_attempts: u32,
    last_wrong: Option<Timestamp>,
}

/// The refusal with `code` of the registry, with these parameters.
pub(crate) fn refused(code: &str, params: Value) -> UsirError {
    let info = error_codes::ALL.iter().find(|info| info.code == code);
    let status = info.expect("a code of the registry").http;
    answer(status, code, params)
}

/// What a server answered instead.
pub(crate) fn answer(status: u16, code: &str, params: Value) -> UsirError {
    let mut fields = match params {
        Value::Object(fields) => fields,
        _ => Map::new(),
    };
    fields.insert("errcode".to_owned(), json!(code));
    UsirError::from_answer("fake server", status, &fields)
}

pub(crate) fn invalid_param() -> UsirError {
    answer(400, M_INVALID_PARAM, json!({}))
}

fn deactivated() -> UsirError {
    answer(403, M_USER_DEACTIVATED, json!({}))
}

fn suspended() -> UsirError {
    answer(403, M_USER_SUSPENDED, json!({}))
}

/// `N` bytes made up from `n`, which no other number gives.
fn made_up<const N: usize>(n: u64) -> [u8; N] {
    let mut bytes = std::array::from_fn(|i| (i as u8).wrapping_mul(29) ^ 0xa5);
    bytes[..8].copy_from_slice(&n.to_le_bytes());
    bytes
}

/// The hash of a solution, as in `client-auth.yaml`.
fn puzzle_hash(challenge: &Challenge, solution: &[u8]) -> [u8; 32] {
    let params = Params::new(challenge.memory_kib, challenge.iterations, 1, Some(32)).expect("allowed parameters");
    let mut memory = vec![Block::new(); params.block_count()];
    let mut hash = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(
            &[b"usir:pow:v1", solution].concat(),
            &challenge.salt,
            &mut hash,
            &mut memory,
        )
        .expect("allowed lengths");
    hash
}

fn solves(challenge: &Challenge, solution: &[u8]) -> bool {
    let hash = puzzle_hash(challenge, solution);
    let zeros = hash.iter().take_while(|byte| **byte == 0).count();
    let rest = hash.get(zeros).map_or(0, |byte| byte.leading_zeros());
    zeros as u32 * 8 + rest >= challenge.difficulty
}

/// What solves `challenge`: for tests, whose puzzles are easy.
pub fn solve(challenge: &Challenge) -> ChallengeAnswer {
    let numbers = 0u64..;
    let mut solutions = numbers.map(|number| number.to_be_bytes().to_vec());
    ChallengeAnswer {
        challenge_id: challenge.challenge_id.clone(),
        solution: solutions
            .find(|solution| solves(challenge, solution))
            .expect("one of all numbers"),
    }
}

impl FakeServer {
    /// The server modules of `matrix`: every way to log in and to sign up,
    /// no invite codes, a relay, and easy puzzles.
    pub fn new(matrix: &FakeMatrix) -> Self {
        let info = ServerInfo {
            server_name: matrix.server_name(),
            version: "0.0.0-fake".to_owned(),
            sign_up_methods: LoginMethod::ALL.to_vec(),
            login_methods: LoginMethod::ALL.to_vec(),
            invite_code_required: false,
            retention: ServerRetention {
                dm_days: Some(3),
                community_days_default: Some(90),
                community_days_min: Some(1),
                community_days_max: Some(365),
            },
            limits: ServerLimits {
                owned_communities: Some(5),
                joined_communities: Some(200),
                members: Some(5000),
                channels: Some(50),
                file_bytes: Some(LARGEST_FILE),
            },
            relay_available: true,
            relay_max_file_bytes: Some(200 << 20),
            directory: true,
            announcements: Vec::new(),
            contact: OperatorContact::default(),
        };
        Self {
            matrix: matrix.clone(),
            state: Arc::new(Mutex::new(State {
                info,
                deliveries_fail: false,
                difficulty: 2,
                challenges: HashMap::new(),
                invite_codes: BTreeMap::new(),
                code_sessions: HashMap::new(),
                sent: HashMap::new(),
                id_tokens: HashMap::new(),
                server_nonces: HashMap::new(),
                key_challenges: HashMap::new(),
                reauths: HashMap::new(),
                credentials: HashMap::new(),
                accounts: BTreeMap::new(),
                suspensions: BTreeMap::new(),
                to_log_out: None,
                hides_takeovers: false,
                slow_to_delete: false,
                relay: Some(Duration::from_secs(3600)),
                communities: communities::Communities::default(),
                file_limits: FileLimits::default(),
                reports: Vec::new(),
            })),
        }
    }

    /// The Matrix server that has the accounts.
    pub fn matrix(&self) -> &FakeMatrix {
        &self.matrix
    }

    /// Its interfaces, with the login that `access_token` is for.
    pub fn api(&self, access_token: Option<&str>) -> FakeServerApi {
        self.at(&self.matrix.server_name(), access_token)
    }

    fn at(&self, name: &str, access_token: Option<&str>) -> FakeServerApi {
        FakeServerApi {
            server: self.clone(),
            address: ServerAddress {
                name: name.to_owned(),
                url: format!("https://{name}"),
            },
            access_token: access_token.map(str::to_owned),
            has_answered: AtomicBool::new(false),
        }
    }

    /// Test control: changes what the server says about itself, and with it
    /// which ways to sign up and to log in it has, whether a new account
    /// needs an invite code, whether it has a relay, and how large a file it
    /// takes.
    pub fn set_info(&self, change: impl FnOnce(&mut ServerInfo)) {
        change(&mut self.lock().info);
    }

    /// Test control: whether requests reach the server: those of this
    /// interface, and those with which a device logs in and out, asks for the
    /// list of the devices, for the identity or the profile of an account, for
    /// a secret of the app, for the members of a room and for what a sync left
    /// out of a timeline, the room keys of the key backup, and changes its
    /// name.
    pub fn set_reachable(&self, reachable: bool) {
        self.matrix.set_reachable(reachable);
    }

    /// Test control: how many requests there were so far, of those that
    /// [`Self::set_reachable`] names.
    pub fn requests(&self) -> u64 {
        self.matrix.requests()
    }

    /// Test control: the date of the phones is far off, so that the
    /// certificate of the server is not good for them: the requests that
    /// [`Self::set_reachable`] names fail because of that.
    pub fn set_wrong_date(&self, wrong: bool) {
        self.matrix.set_wrong_date(wrong);
    }

    /// Test control: the server does what the next of these requests asks
    /// for, and its answer is lost.
    pub fn lose_next_answer(&self) {
        self.lose_answer_after(0);
    }

    /// Test control: the same for the request that comes after `answered`
    /// others.
    pub fn lose_answer_after(&self, answered: u32) {
        self.matrix.lose_answer_after(answered);
    }

    /// Test control: once it has answered as many more of these requests, the
    /// server cannot be reached until [`Self::set_reachable`] says so.
    pub fn set_unreachable_after(&self, answered: NonZeroU32) {
        self.matrix.set_unreachable_after(answered);
    }

    /// Test control: while it is `slow`, a takeover that is completed is over
    /// and the other devices of the account are still there. The real server
    /// needs a moment for them, too. They are logged out once it is not slow
    /// any more.
    pub fn set_slow_to_log_out(&self, slow: bool) {
        if slow {
            self.lock().to_log_out.get_or_insert_default();
            return;
        }
        let waiting = self.lock().to_log_out.take();
        for (user, device) in waiting.into_iter().flatten() {
            self.matrix.leave_account_to(&user, &device);
        }
    }

    /// Test control: while they are `hidden`, [`ServerApi::takeover`] answers
    /// that no other device is taking the account over, whether one is or not.
    pub fn hide_takeovers(&self, hidden: bool) {
        self.lock().hides_takeovers = hidden;
    }

    /// Test control: while it is `slow`, a phone that logs in with what the
    /// server has given it gets no answer: the connection stays open.
    pub fn set_slow_to_log_in(&self, slow: bool) {
        self.matrix.set_slow_to_log_in(slow);
    }

    /// Test control: while it is `slow`, [`ServerApi::deactivate`] gets no
    /// answer, and nothing else either: the connection stays open.
    pub fn set_slow_to_delete(&self, slow: bool) {
        self.lock().slow_to_delete = slow;
    }

    /// Test control: whether mails and text messages do not go out.
    pub fn set_deliveries_fail(&self, fail: bool) {
        self.lock().deliveries_fail = fail;
    }

    /// Test control: how hard the puzzles are from now on. The answers to
    /// easier ones do not count any more.
    pub fn set_difficulty(&self, difficulty: u32) {
        self.lock().difficulty = difficulty;
    }

    /// Test control: `code` lets `accounts` new accounts in.
    pub fn add_invite_code(&self, code: &str, accounts: u32) {
        self.lock().invite_codes.insert(code.to_owned(), accounts);
    }

    /// The last code that arrived at `address`.
    pub fn last_code(&self, address: &CodeAddress) -> Option<String> {
        self.lock().sent.get(address).map(|(code, _)| code.clone())
    }

    /// What `service` gives the app when `person` signs in there for
    /// `nonce`: an identity token. Everybody has an account, under their
    /// email address if `person` is one.
    pub fn sign_in(&self, service: LoginService, person: &str, nonce: &str) -> String {
        let part = |json: Value| URL_SAFE_NO_PAD.encode(json.to_string());
        let email = person.contains('@').then_some(person);
        let token = [
            part(json!({ "alg": "none" })),
            part(json!({ "email": email, "nonce": nonce })),
            format!("signature_{}", self.matrix.next_number()),
        ]
        .join(".");
        let claims = IdToken {
            service,
            person: person.to_owned(),
            nonce: nonce.to_owned(),
        };
        self.lock().id_tokens.insert(token.clone(), claims);
        token
    }

    /// Test control: the account of a key identity whose keys were `keys`
    /// one after the other, the last one being the one it has now.
    pub fn add_key_account(&self, keys: &[IdentityPublicKey]) -> UserId {
        let user = identity::account_of_key(&keys[0], &self.matrix.server_name()).expect("a key");
        // Only makes sure that the account exists.
        self.matrix.grant_login(&user);
        self.matrix.forget_logins(&user);
        self.lock()
            .accounts
            .insert(user.clone(), Account::new(Owner::Keys(keys.to_vec())));
        user
    }

    /// Test control: lets the owner of `user` in, as at the end of a login:
    /// for tests that are not about how somebody logs in. Makes the account
    /// when it is not there.
    pub fn let_in(&self, user: &UserId) -> LoginResult {
        self.api(None).log_in(user, false)
    }

    /// Test control: `user` owns `count` communities besides those in the
    /// [`FakeMatrix`]. They keep the account from being deleted.
    pub fn set_owned_communities(&self, user: &UserId, count: i64) {
        if let Some(account) = self.lock().accounts.get_mut(user) {
            account.owned_communities = count;
        }
    }

    /// Test control: the operator suspends the account of `user` and says
    /// this about it; `None` lifts the suspension. What the account cannot do
    /// then is at [`FakeMatrix::set_suspended`], and the interfaces here
    /// refuse as much.
    pub fn set_suspension(&self, user: &UserId, suspension: Option<Suspension>) {
        self.matrix.set_suspended(user, suspension.is_some());
        let suspensions = &mut self.lock().suspensions;
        match suspension {
            Some(suspension) => suspensions.insert(user.clone(), suspension),
            None => suspensions.remove(user),
        };
    }

    /// Test control: the operator stops the account of `user` for good. What
    /// it logged in with lets nobody in any more, and unlike after its owner
    /// has deleted it, nobody gets a new account with that either.
    pub fn stop_account(&self, user: &UserId) {
        if let Some(account) = self.lock().accounts.get_mut(user) {
            (account.deactivated, account.banned) = (true, true);
        }
        self.matrix.delete_account(user);
    }

    /// Test control: the account has used up what it may send through the
    /// relay today, or not any more. Every account of the server at once.
    pub fn set_relay_used_up(&self, used_up: bool) {
        self.lock().relay = (!used_up).then_some(Duration::from_secs(3600));
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Account {
    fn new(owner: Owner) -> Self {
        Self {
            owner,
            login_guard: None,
            deactivated: false,
            banned: false,
            owned_communities: 0,
        }
    }

    /// The key of a key identity.
    fn current_key(&self) -> Option<&IdentityPublicKey> {
        match &self.owner {
            Owner::Keys(keys) => keys.last(),
            _ => None,
        }
    }
}

/// What a new account has to bring along, besides what it logs in with.
struct Registration<'a> {
    method: LoginMethod,
    invite_code: Option<&'a str>,
    /// `None` when the puzzle was solved before the code was sent.
    answer: Option<Option<&'a ChallengeAnswer>>,
}

impl State {
    /// Fails for what a suspended account cannot do.
    fn require_good_standing(&self, user: &UserId) -> Result<()> {
        match self.suspensions.contains_key(user) {
            true => Err(suspended()),
            false => Ok(()),
        }
    }

    /// Fails when nobody can log in with `method`.
    fn require_method(&self, method: LoginMethod) -> Result<()> {
        match self.info.login_methods.contains(&method) {
            true => Ok(()),
            false => Err(method_disabled(method)),
        }
    }

    /// Looks at the answer to a puzzle, which is used up by that.
    fn use_answer(&mut self, answer: &ChallengeAnswer, method: LoginMethod, now: Timestamp) -> Result<()> {
        let open = self.challenges.remove(&answer.challenge_id);
        let right = open.is_some_and(|open| {
            open.method == method
                && now < open.until
                && open.challenge.difficulty >= self.difficulty
                && solves(&open.challenge, &answer.solution)
        });
        match right {
            true => Ok(()),
            false => Err(refused(USIR_AUTH_CHALLENGE_INVALID, json!({}))),
        }
    }

    fn check_invite_code(&self, code: &str) -> Result<()> {
        match self.invite_codes.get(code) {
            Some(1..) => Ok(()),
            _ => Err(refused(USIR_AUTH_INVITE_CODE_INVALID, json!({}))),
        }
    }

    /// The rules for new accounts that can be looked at without using
    /// anything up.
    fn check_registration(&self, new: &Registration<'_>) -> Result<()> {
        if !self.info.sign_up_methods.contains(&new.method) {
            return Err(method_disabled(new.method));
        }
        match new.invite_code {
            Some(code) => self.check_invite_code(code)?,
            None if self.info.invite_code_required => return Err(refused(USIR_AUTH_INVITE_CODE_REQUIRED, json!({}))),
            None => {}
        }
        match new.answer {
            Some(None) => Err(refused(USIR_AUTH_CHALLENGE_REQUIRED, json!({}))),
            _ => Ok(()),
        }
    }

    fn use_invite_code(&mut self, code: Option<&str>) {
        if let Some(accounts) = code.and_then(|code| self.invite_codes.get_mut(code)) {
            *accounts -= 1;
        }
    }

    /// The account of somebody with an address or with an account at a login
    /// service. One that they deleted has given both up. Fails for one that
    /// the operator has stopped.
    fn account_of(&self, owner: &Owner) -> Result<Option<UserId>> {
        let mut accounts = self.accounts.iter();
        let theirs = accounts.find(|(_, account)| account.owner == *owner && (!account.deactivated || account.banned));
        match theirs {
            Some((_, account)) if account.deactivated => Err(deactivated()),
            theirs => Ok(theirs.map(|(user, _)| user.clone())),
        }
    }

    /// Fails as long as the account wants its login passphrase as well.
    fn check_login_guard(&mut self, user: &UserId, given: Option<&str>, now: Timestamp) -> Result<()> {
        let guard = self
            .accounts
            .get_mut(user)
            .and_then(|account| account.login_guard.as_mut());
        let Some(guard) = guard else {
            return Ok(());
        };
        match given {
            None => Err(refused(USIR_AUTH_LOGIN_GUARD_REQUIRED, json!({}))),
            Some(given) if given.trim() == guard.passphrase => {
                guard.wrong_attempts = 0;
                guard.last_wrong = None;
                Ok(())
            }
            Some(_) => {
                guard.wrong_attempts += 1;
                guard.last_wrong = Some(now);
                Err(refused(USIR_AUTH_LOGIN_GUARD_INVALID, json!({ "retry_in_ms": 0 })))
            }
        }
    }

    /// Looks at `code`. A wrong one is counted.
    fn try_code(&mut self, session: &CodeSession, code: &str, now: Timestamp) -> Result<&OpenCode> {
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid_param());
        }
        let expired = || refused(USIR_AUTH_CODE_EXPIRED, json!({}));
        let open = self.code_sessions.get_mut(&session.id).ok_or_else(expired)?;
        if open.to.method() != session.method || now >= open.until || open.attempts == 0 {
            return Err(expired());
        }
        if open.code != code {
            open.attempts -= 1;
            return Err(refused(
                USIR_AUTH_CODE_INVALID,
                json!({ "attempts_left": open.attempts }),
            ));
        }
        Ok(open)
    }

    /// The credential of a second verification that is over.
    fn use_credential(&mut self, credential: &ReauthCredential, scope: &ReauthScope, now: Timestamp) -> Option<UserId> {
        let given = self.credentials.get(credential.expose())?;
        if given.scope != *scope || now >= given.until {
            return None;
        }
        self.credentials.remove(credential.expose()).map(|given| given.user)
    }
}

fn method_disabled(method: LoginMethod) -> UsirError {
    refused(USIR_AUTH_METHOD_DISABLED, json!({ "method": method.as_str() }))
}

/// Whether something can be sent to this address at all.
fn is_deliverable(address: &CodeAddress) -> bool {
    match address {
        CodeAddress::Email(email) => email
            .split_once('@')
            .is_some_and(|(local, domain)| !local.is_empty() && domain.contains('.') && !email.contains(' ')),
        CodeAddress::Phone(number) => number
            .strip_prefix('+')
            .is_some_and(|digits| (8..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())),
    }
}

/// Reads the fields that every signature of a key has, and checks the server
/// and the time in it.
fn signed_field(object: &Value, server: &str, field: &str, now: Timestamp) -> Option<[u8; 32]> {
    let signed = object["ts"].as_i64().map(Timestamp::from_millis)?;
    let off = match signed > now {
        true => signed.saturating_duration_since(now),
        false => now.saturating_duration_since(signed),
    };
    let bytes = URL_SAFE_NO_PAD.decode(object[field].as_str()?).ok()?;
    let fits = object["server_name"].as_str() == Some(server) && off <= TEN_MINUTES;
    fits.then_some(bytes)?.try_into().ok()
}

fn signature_invalid() -> UsirError {
    refused(USIR_AUTH_KEY_SIGNATURE_INVALID, json!({}))
}

fn nonce_mismatch() -> UsirError {
    refused(USIR_AUTH_OIDC_NONCE_MISMATCH, json!({}))
}

fn reauth_invalid() -> UsirError {
    refused(USIR_AUTH_REAUTH_INVALID, json!({}))
}

/// The nonce of an identity token (`contracts/formats/oidc-nonce.md`):
/// `label` tells a login from a second verification.
fn token_nonce(label: &str, random: &[u8; 32], server: &str) -> String {
    let digest = Sha256::new()
        .chain_update(label)
        .chain_update(random)
        .chain_update(server)
        .finalize();
    URL_SAFE_NO_PAD.encode(digest)
}

/// A [`FakeServer`] as an app has it, with or without a login.
pub struct FakeServerApi {
    server: FakeServer,
    address: ServerAddress,
    access_token: Option<String>,
    has_answered: AtomicBool,
}

impl FakeServerApi {
    /// Has the server do `work`, as far as the network lets it.
    fn request<T>(&self, work: impl FnOnce(&mut State, Timestamp) -> Result<T>) -> Result<T> {
        let now = self.server.matrix.clock().now();
        let answer = self
            .server
            .matrix
            .over_network(|| Ok(work(&mut self.server.lock(), now)))?;
        self.has_answered.store(true, Ordering::Relaxed);
        answer
    }

    /// The same for what needs a login, whose account and device `work`
    /// gets.
    fn as_account<T>(&self, work: impl FnOnce(&mut State, Timestamp, &UserId, &DeviceId) -> Result<T>) -> Result<T> {
        let token = self.access_token.as_deref().ok_or_else(UsirError::no_session)?;
        self.request(|state, now| {
            let (user, device) = self.server.matrix.device_of(token)?;
            work(state, now, &user, &device)
        })
    }

    fn number(&self) -> u64 {
        self.server.matrix.next_number()
    }

    fn server_name(&self) -> String {
        self.server.matrix.server_name()
    }

    /// Sends a code to `to`: the puzzle, the limit, the code.
    fn send(
        &self,
        state: &mut State,
        now: Timestamp,
        to: &CodeAddress,
        answer: &ChallengeAnswer,
        purpose: CodePurpose,
    ) -> Result<CodeSent> {
        if let CodePurpose::Login {
            invite_code: Some(code),
        } = &purpose
        {
            state.check_invite_code(code)?;
        }
        state.use_answer(answer, to.method(), now)?;
        if let Some((_, last)) = state.sent.get(to) {
            let waited = now.saturating_duration_since(*last);
            if waited < MINUTE {
                let wait = (MINUTE - waited).as_millis() as u64;
                return Err(refused(
                    USIR_AUTH_DELIVERY_LIMIT_EXCEEDED,
                    json!({ "retry_in_ms": wait }),
                ));
            }
        }
        if state.deliveries_fail {
            return Err(refused(USIR_AUTH_DELIVERY_FAILED, json!({})));
        }
        let n = self.number();
        let id = format!("fake_code_session_{n}");
        // Another one each time, and none that a test would guess.
        let code = format!("{:06}", n.wrapping_mul(271_829) % 1_000_000);
        state.sent.insert(to.clone(), (code.clone(), now));
        let open = OpenCode {
            to: to.clone(),
            code,
            attempts: CODE_ATTEMPTS,
            until: now.saturating_add(TEN_MINUTES),
            purpose,
        };
        state.code_sessions.insert(id.clone(), open);
        Ok(CodeSent {
            session: CodeSession {
                method: to.method(),
                id,
            },
            valid_for: TEN_MINUTES,
            resend_after: MINUTE,
        })
    }

    /// Lets the device of a login in, once nothing speaks against it any
    /// more.
    fn log_in(&self, user: &UserId, new_account: bool) -> LoginResult {
        let (login, takeover_required) = self.server.matrix.grant_login(user);
        LoginResult {
            login_token: login.login_token,
            user_id: login.user_id,
            device_id: login.device_id,
            new_account,
            takeover_required,
            valid_for: LOGIN_TOKEN,
        }
    }

    /// Makes the account of `owner`.
    fn register(&self, state: &mut State, owner: Owner, invite_code: Option<&str>) -> LoginResult {
        state.use_invite_code(invite_code);
        let user = match &owner {
            Owner::Keys(keys) => identity::account_of_key(&keys[0], &self.server_name()).expect("a key"),
            _ => UserId::new(format!(
                "@u{}:{}",
                identity::base32_lower(&made_up::<10>(self.number())),
                self.server_name()
            )),
        };
        state.accounts.insert(user.clone(), Account::new(owner));
        self.log_in(&user, true)
    }

    /// What an identity token of `service` says, if it is one.
    fn read_token<'a>(state: &'a State, service: LoginService, token: &str) -> Result<&'a IdToken> {
        let known = state.id_tokens.get(token).filter(|known| known.service == service);
        known.ok_or_else(|| refused(USIR_AUTH_OIDC_TOKEN_INVALID, json!({})))
    }

    /// The credential for what a second verification of `user` was started
    /// for.
    fn credential(
        &self,
        state: &mut State,
        now: Timestamp,
        user: &UserId,
        scope: ReauthScope,
    ) -> Result<Reauthenticated> {
        let text = match &scope {
            ReauthScope::MatrixUia { session } => {
                let credential = self.server.matrix.reauth_credential(user, session)?;
                credential.expose().to_owned()
            }
            ReauthScope::Deactivate | ReauthScope::LoginGuard => format!("fake_credential_{}", self.number()),
        };
        let credential = Credential {
            user: user.clone(),
            scope,
            until: now.saturating_add(TEN_MINUTES),
        };
        state.credentials.insert(text.clone(), credential);
        Ok(Reauthenticated {
            user_id: user.clone(),
            credential: ReauthCredential::new(text),
            valid_for: TEN_MINUTES,
        })
    }
}

#[async_trait]
impl ServerApi for FakeServerApi {
    fn address(&self) -> &ServerAddress {
        &self.address
    }

    fn server_time(&self) -> Option<Timestamp> {
        let has_answered = self.has_answered.load(Ordering::Relaxed);
        has_answered.then(|| self.server.matrix.clock().now())
    }

    async fn server_info(&self) -> Result<ServerInfo> {
        let info = self.request(|state, _| Ok(state.info.clone()))?;
        match info.server_name == self.address.name {
            true => Ok(info),
            false => Err(UsirError::new(
                ErrorKind::Conflict,
                codes::SERVER_MISMATCH,
                "the server has another name than the one it was asked for",
            )),
        }
    }

    async fn challenge(&self, method: LoginMethod) -> Result<Challenge> {
        self.request(|state, now| {
            state.require_method(method)?;
            let n = self.number();
            let challenge = Challenge {
                challenge_id: format!("fake_challenge_{n}"),
                memory_kib: 8,
                iterations: 1,
                salt: made_up(n),
                difficulty: state.difficulty,
                valid_for: TEN_MINUTES,
            };
            let open = OpenChallenge {
                method,
                challenge: challenge.clone(),
                until: now.saturating_add(TEN_MINUTES),
            };
            state.challenges.insert(challenge.challenge_id.clone(), open);
            Ok(challenge)
        })
    }

    async fn send_code(
        &self,
        to: &CodeAddress,
        answer: &ChallengeAnswer,
        invite_code: Option<&str>,
    ) -> Result<CodeSent> {
        self.request(|state, now| {
            state.require_method(to.method())?;
            if !is_deliverable(to) {
                return Err(invalid_param());
            }
            let invite_code = invite_code.map(str::to_owned);
            self.send(state, now, to, answer, CodePurpose::Login { invite_code })
        })
    }

    async fn verify_code(&self, session: &CodeSession, code: &str, login_guard: Option<&str>) -> Result<LoginResult> {
        self.request(|state, now| {
            state.require_method(session.method)?;
            let open = state.try_code(session, code, now)?;
            let CodePurpose::Login { invite_code } = &open.purpose else {
                return Err(refused(USIR_AUTH_CODE_EXPIRED, json!({})));
            };
            let (owner, invite_code) = (Owner::Address(open.to.clone()), invite_code.clone());
            // A refusal from here on leaves the code usable.
            let result = match state.account_of(&owner)? {
                Some(user) => {
                    state.check_login_guard(&user, login_guard, now)?;
                    self.log_in(&user, false)
                }
                None => {
                    state.check_registration(&Registration {
                        method: session.method,
                        invite_code: invite_code.as_deref(),
                        answer: None,
                    })?;
                    self.register(state, owner, invite_code.as_deref())
                }
            };
            state.code_sessions.remove(&session.id);
            Ok(result)
        })
    }

    async fn service_nonce(&self, service: LoginService) -> Result<ServiceNonce> {
        self.request(|state, now| {
            state.require_method(service.into())?;
            let server_nonce = made_up(self.number());
            let until = now.saturating_add(TEN_MINUTES);
            state.server_nonces.insert(server_nonce, (service, until));
            Ok(ServiceNonce {
                server_nonce,
                valid_for: TEN_MINUTES,
            })
        })
    }

    async fn log_in_with_service(&self, login: &ServiceLogin) -> Result<LoginResult> {
        self.request(|state, now| {
            let method = LoginMethod::from(login.service);
            state.require_method(method)?;
            let token = Self::read_token(state, login.service, &login.id_token)?;
            let expected = token_nonce("usir:oidc-nonce:v1", &login.server_nonce, &self.server_name());
            let given_out = state.server_nonces.get(&login.server_nonce);
            let counts = given_out.is_some_and(|(service, until)| *service == login.service && now < *until);
            if token.nonce != expected || !counts {
                return Err(nonce_mismatch());
            }
            let owner = Owner::Person(login.service, token.person.clone());
            if let Some(user) = state.account_of(&owner)? {
                state.server_nonces.remove(&login.server_nonce);
                return Ok(self.log_in(&user, false));
            }
            let invite_code = login.invite_code.as_deref();
            state.check_registration(&Registration {
                method,
                invite_code,
                answer: Some(login.answer.as_ref()),
            })?;
            let answer = login.answer.as_ref().expect("looked at just now");
            state.use_answer(answer, method, now)?;
            state.server_nonces.remove(&login.server_nonce);
            Ok(self.register(state, owner, invite_code))
        })
    }

    async fn key_challenge(&self, _user_id: Option<&UserId>) -> Result<KeyChallenge> {
        self.request(|state, now| {
            state.require_method(LoginMethod::Key)?;
            let challenge = made_up(self.number());
            state.key_challenges.insert(challenge, now.saturating_add(FIVE_MINUTES));
            Ok(KeyChallenge {
                challenge,
                valid_for: FIVE_MINUTES,
            })
        })
    }

    async fn verify_key(&self, login: &KeyLogin) -> Result<LoginResult> {
        self.request(|state, now| {
            state.require_method(LoginMethod::Key)?;
            let key = &login.public_key;
            let server = self.server_name();
            let derived = identity::account_of_key(key, &server).ok_or_else(invalid_param)?;
            let challenge = signed_field(&login.signature, &server, "challenge", now)
                .filter(|_| identity::key_login_is_signed_by(key, &login.signature))
                .ok_or_else(signature_invalid)?;
            // A key stays with the account that has had it, whatever its own
            // account ID would be.
            let had_by = state.accounts.iter().find_map(|(user, account)| match &account.owner {
                Owner::Keys(keys) if keys.contains(key) => Some(user.clone()),
                _ => None,
            });
            let user = login
                .user_id
                .clone()
                .or(had_by.clone())
                .unwrap_or_else(|| derived.clone());
            let account = state.accounts.get(&user);
            let registering = account.is_none();
            match account {
                Some(account) if account.deactivated => return Err(deactivated()),
                Some(account) if account.current_key() == Some(key) => {}
                Some(_) if had_by.as_ref() == Some(&user) => return Err(refused(USIR_AUTH_KEY_SUPERSEDED, json!({}))),
                None if user == derived && had_by.is_none() => {}
                _ => return Err(signature_invalid()),
            }
            let until = state.key_challenges.get(&challenge);
            if until.is_none_or(|until| now >= *until) {
                return Err(signature_invalid());
            }
            if !registering {
                state.key_challenges.remove(&challenge);
                return Ok(self.log_in(&user, false));
            }
            if login.login_only {
                state.key_challenges.remove(&challenge);
                return Err(refused(USIR_AUTH_KEY_NOT_REGISTERED, json!({})));
            }
            // The signature is used up last: what was missing or wrong can be
            // sent with the same one.
            state.check_registration(&Registration {
                method: LoginMethod::Key,
                invite_code: login.invite_code.as_deref(),
                answer: Some(login.answer.as_ref()),
            })?;
            let answer = login.answer.as_ref().expect("looked at just now");
            state.use_answer(answer, LoginMethod::Key, now)?;
            state.key_challenges.remove(&challenge);
            Ok(self.register(state, Owner::Keys(vec![key.clone()]), login.invite_code.as_deref()))
        })
    }

    async fn rotate_key(&self, proof: &Value) -> Result<()> {
        self.as_account(|state, now, user, device| {
            let invalid = || refused(USIR_AUTH_KEY_ROTATION_INVALID, json!({}));
            let key = |field: &str| {
                let key = IdentityPublicKey::new(proof["rotation"][field].as_str()?);
                identity::account_of_key(&key, "a.server").map(|_| key)
            };
            let (previous, new) = (
                key("prev_key").ok_or_else(invalid)?,
                key("new_key").ok_or_else(invalid)?,
            );
            let signed = proof["ts"].as_i64().map(Timestamp::from_millis).ok_or_else(invalid)?;
            if !identity::rotation_proof_is_signed(proof, &previous, &new)
                || proof["server_name"].as_str() != Some(&self.server_name())
            {
                return Err(invalid());
            }
            let known = |account: &Account| matches!(&account.owner, Owner::Keys(keys) if keys.contains(&new));
            let new_is_known = state.accounts.values().any(known);
            let Some(Owner::Keys(keys)) = state.accounts.get_mut(user).map(|account| &mut account.owner) else {
                return Err(invalid());
            };
            // Before the time (`identity.md`, "持有证明"): whoever hears nothing
            // else than that a proof is late knows that no key was replaced
            // with it.
            if keys.last() != Some(&previous) {
                return Err(refused(USIR_AUTH_KEY_ROTATION_CONFLICT, json!({})));
            }
            let apart = now.saturating_duration_since(signed);
            if apart.max(signed.saturating_duration_since(now)) > TEN_MINUTES {
                return Err(invalid());
            }
            if keys.len() > MAX_ROTATIONS as usize {
                return Err(refused(USIR_AUTH_KEY_CHAIN_FULL, json!({})));
            }
            if new_is_known {
                return Err(invalid());
            }
            keys.push(new);
            // What the old key had begun is over.
            state.reauths.retain(|_, reauth| reauth.user != *user);
            state.credentials.retain(|_, credential| credential.user != *user);
            self.server.matrix.forget_logins(user);
            self.server.matrix.leave_account_to(user, device);
            Ok(())
        })
    }

    async fn start_code_reauth(
        &self,
        scope: &ReauthScope,
        user_id: &UserId,
        to: &CodeAddress,
        answer: &ChallengeAnswer,
    ) -> Result<CodeSent> {
        self.request(|state, now| {
            state.require_method(to.method())?;
            if !is_deliverable(to) {
                return Err(invalid_param());
            }
            let purpose = CodePurpose::Reauth(scope.clone(), user_id.clone());
            self.send(state, now, to, answer, purpose)
        })
    }

    async fn start_signed_reauth(
        &self,
        scope: &ReauthScope,
        user_id: &UserId,
        signer: ReauthSigner,
    ) -> Result<ReauthStarted> {
        self.request(|state, now| {
            state.require_method(signer.into())?;
            if *scope == ReauthScope::LoginGuard {
                return Err(invalid_param());
            }
            let valid_for = match signer {
                ReauthSigner::Key => FIVE_MINUTES,
                ReauthSigner::Service(_) => TEN_MINUTES,
            };
            let reauth_id = made_up(self.number());
            let open = OpenReauth {
                scope: scope.clone(),
                user: user_id.clone(),
                signer,
                until: now.saturating_add(valid_for),
            };
            state.reauths.insert(reauth_id, open);
            Ok(ReauthStarted { reauth_id, valid_for })
        })
    }

    async fn verify_reauth(&self, proof: &ReauthProof) -> Result<Reauthenticated> {
        let wrong_account = || refused(USIR_AUTH_REAUTH_WRONG_ACCOUNT, json!({}));
        self.request(|state, now| match proof {
            ReauthProof::Code {
                session,
                code,
                login_guard,
            } => {
                let open = state.try_code(session, code, now)?;
                let CodePurpose::Reauth(scope, user) = &open.purpose else {
                    return Err(refused(USIR_AUTH_CODE_EXPIRED, json!({})));
                };
                let (scope, user, owner) = (scope.clone(), user.clone(), Owner::Address(open.to.clone()));
                if state.account_of(&owner)?.as_ref() != Some(&user) {
                    state.code_sessions.remove(&session.id);
                    return Err(wrong_account());
                }
                if scope == ReauthScope::Deactivate {
                    state.check_login_guard(&user, login_guard.as_deref(), now)?;
                }
                state.code_sessions.remove(&session.id);
                self.credential(state, now, &user, scope)
            }
            ReauthProof::Service { reauth_id, id_token } => {
                let open = state.reauths.get(reauth_id).filter(|open| now < open.until);
                let Some(OpenReauth {
                    scope,
                    user,
                    signer: ReauthSigner::Service(service),
                    ..
                }) = open
                else {
                    return Err(nonce_mismatch());
                };
                let token = Self::read_token(state, *service, id_token)?;
                if token.nonce != token_nonce("usir:oidc-reauth:v1", reauth_id, &self.server_name()) {
                    return Err(nonce_mismatch());
                }
                let owner = Owner::Person(*service, token.person.clone());
                let (scope, user) = (scope.clone(), user.clone());
                let is_theirs = state.account_of(&owner)?.as_ref() == Some(&user);
                state.reauths.remove(reauth_id);
                match is_theirs {
                    true => self.credential(state, now, &user, scope),
                    false => Err(wrong_account()),
                }
            }
            ReauthProof::Key { reauth_id, signature } => {
                let open = state.reauths.get(reauth_id).filter(|open| now < open.until);
                let Some(open) = open.filter(|open| open.signer == ReauthSigner::Key) else {
                    return Err(signature_invalid());
                };
                let account = state.accounts.get(&open.user).filter(|account| !account.deactivated);
                let key = account.and_then(Account::current_key);
                let purpose = open.scope.purpose().map(|purpose| purpose.as_str());
                let fits = signed_field(signature, &self.server_name(), "reauth_id", now) == Some(*reauth_id)
                    && signature["purpose"].as_str() == purpose
                    && key.is_some_and(|key| identity::key_reauth_is_signed_by(key, signature));
                if !fits {
                    return Err(signature_invalid());
                }
                let (scope, user) = (open.scope.clone(), open.user.clone());
                state.reauths.remove(reauth_id);
                self.credential(state, now, &user, scope)
            }
        })
    }

    async fn takeover(&self) -> Result<Option<Takeover>> {
        self.as_account(|state, now, user, _| {
            let pending = self.server.matrix.takeover(user);
            Ok(pending.filter(|_| !state.hides_takeovers).map(|pending| Takeover {
                new_device: pending.new_device,
                valid_for: pending.deadline.saturating_duration_since(now),
            }))
        })
    }

    async fn keep_takeover(&self) -> Result<Takeover> {
        self.as_account(|_, now, user, device| {
            let pending = self.server.matrix.keep_takeover(user, device);
            let pending = pending.ok_or_else(|| refused(USIR_AUTH_TAKEOVER_NOT_FOUND, json!({})))?;
            Ok(Takeover {
                new_device: pending.new_device,
                valid_for: pending.deadline.saturating_duration_since(now),
            })
        })
    }

    async fn complete_takeover(&self) -> Result<()> {
        self.as_account(|state, _, user, device| {
            let pending = self.server.matrix.takeover(user);
            if pending.is_none_or(|pending| pending.new_device != *device) {
                return Err(refused(USIR_AUTH_TAKEOVER_NOT_FOUND, json!({})));
            }
            match &mut state.to_log_out {
                Some(waiting) => {
                    self.server.matrix.end_takeover(user);
                    waiting.push((user.clone(), device.clone()));
                }
                None => self.server.matrix.leave_account_to(user, device),
            }
            Ok(())
        })
    }

    async fn deactivate(&self, credential: &ReauthCredential) -> Result<()> {
        if self.server.lock().slow_to_delete {
            return std::future::pending().await;
        }
        self.request(|state, now| {
            let held = state.credentials.get(credential.expose());
            if let Some(count @ 1..) = held.map(|held| self.owned_communities(state, &held.user)) {
                return Err(refused(USIR_AUTH_OWNS_COMMUNITIES, json!({ "count": count })));
            }
            let user = state.use_credential(credential, &ReauthScope::Deactivate, now);
            let user = user.ok_or_else(reauth_invalid)?;
            if let Some(account) = state.accounts.get_mut(&user) {
                account.deactivated = true;
                // The server forgets the later keys. The first one gives the
                // account ID, which nobody gets again.
                if let Owner::Keys(keys) = &mut account.owner {
                    keys.truncate(1);
                }
            }
            self.server.matrix.delete_account(&user);
            Ok(())
        })
    }

    async fn login_guard(&self) -> Result<LoginGuard> {
        self.as_account(|state, _, user, _| {
            let account = state.accounts.get(user);
            let guard = account.and_then(|account| account.login_guard.as_ref());
            Ok(LoginGuard {
                available: account.is_some_and(|account| matches!(account.owner, Owner::Address(_))),
                enabled: guard.is_some(),
                set: guard.map(|guard| guard.set),
                wrong_attempts: guard.map_or(0, |guard| guard.wrong_attempts),
                last_wrong: guard.and_then(|guard| guard.last_wrong),
            })
        })
    }

    async fn set_login_guard(&self, passphrase: &str, credential: Option<&ReauthCredential>) -> Result<()> {
        self.as_account(|state, now, user, device| {
            let account = state.accounts.get(user);
            if !account.is_some_and(|account| matches!(account.owner, Owner::Address(_))) {
                return Err(answer(403, M_FORBIDDEN, json!({})));
            }
            let is_set = account.is_some_and(|account| account.login_guard.is_some());
            if passphrase.trim().chars().count() < 8 {
                return Err(answer(400, "M_WEAK_PASSWORD", json!({})));
            }
            if is_set {
                let user_of = credential.and_then(|c| state.use_credential(c, &ReauthScope::LoginGuard, now));
                if user_of.as_ref() != Some(user) {
                    return Err(reauth_invalid());
                }
            }
            if let Some(account) = state.accounts.get_mut(user) {
                account.login_guard = Some(Guard {
                    passphrase: passphrase.trim().to_owned(),
                    set: now,
                    wrong_attempts: 0,
                    last_wrong: None,
                });
            }
            // A new device that is taking the account over leaves the old one
            // in until it is done.
            let takeover = self.server.matrix.takeover(user);
            if takeover.is_none_or(|takeover| takeover.new_device != *device) {
                self.server.matrix.leave_account_to(user, device);
            }
            Ok(())
        })
    }

    async fn remove_login_guard(&self, credential: &ReauthCredential) -> Result<()> {
        self.as_account(|state, now, user, _| {
            let is_set = state
                .accounts
                .get(user)
                .is_some_and(|account| account.login_guard.is_some());
            if is_set && state.use_credential(credential, &ReauthScope::LoginGuard, now).as_ref() != Some(user) {
                return Err(reauth_invalid());
            }
            if let Some(account) = state.accounts.get_mut(user) {
                account.login_guard = None;
            }
            Ok(())
        })
    }

    async fn relay_credentials(&self) -> Result<RelayCredentials> {
        self.as_account(|state, now, user, _| {
            let Some(max_file_bytes) = state.info.relay_max_file_bytes.filter(|_| state.info.relay_available) else {
                return Err(refused(USIR_RELAY_UNAVAILABLE, json!({})));
            };
            state.require_good_standing(user)?;
            let Some(valid_for) = state.relay else {
                let day = 24 * 3600 * 1000;
                let until_tomorrow = day - now.as_millis().rem_euclid(day);
                return Err(refused(
                    USIR_RELAY_QUOTA_EXCEEDED,
                    json!({ "retry_in_ms": until_tomorrow }),
                ));
            };
            let end = now.saturating_add(valid_for).as_millis() / 1000;
            Ok(RelayCredentials {
                uris: vec![format!("turn:turn.{}:3478?transport=udp", self.address.name)],
                username: format!("{end}:{}", URL_SAFE_NO_PAD.encode(made_up::<16>(self.number()))),
                password: format!("fake_password_{}", self.number()),
                valid_for,
                max_file_bytes,
            })
        })
    }

    async fn preview_community(&self, community: &CommunityRef) -> Result<CommunityPreview> {
        self.preview(community)
    }

    async fn create_community(&self, new: &NewCommunity, request_id: &str) -> Result<CommunityRef> {
        self.create(new, request_id)
    }

    async fn directory_categories(&self) -> Result<Vec<DirectoryCategory>> {
        self.categories()
    }

    async fn search_directory(&self, query: &DirectoryQuery) -> Result<DirectoryPage> {
        self.search(query)
    }

    async fn listing_status(&self, space_id: &RoomId) -> Result<ListingStatus> {
        self.listing(space_id)
    }

    async fn declare_media(&self, declaration: &MediaDeclaration) -> Result<MediaClaim> {
        self.declare(declaration)
    }

    async fn confirm_media(&self, claim_id: &str, shown_by: Option<(&RoomId, &EventId)>) -> Result<()> {
        self.confirm(claim_id, shown_by)
    }

    async fn release_media(&self, claim_id: &str) -> Result<()> {
        self.release(claim_id)
    }

    async fn media_usage(&self, community: Option<&CommunityRef>) -> Result<MediaUsage> {
        self.usage(community)
    }

    async fn community_media(&self, community: &CommunityRef, cursor: Option<&str>) -> Result<CommunityMedia> {
        self.media(community, cursor)
    }

    async fn server_reachability(&self, server_name: &str) -> Result<Reachability> {
        self.reachability(server_name)
    }

    async fn report_operators(&self, target: &ReportTarget, forward: bool) -> Result<Vec<ReportOperator>> {
        self.operators(target, forward)
    }

    async fn submit_report(&self, report: &NewReport) -> Result<ReportReceipt> {
        self.submit(report)
    }

    async fn own_reports(&self, cursor: Option<&str>) -> Result<Option<OwnReports>> {
        self.reported(cursor).map(Some)
    }

    async fn standing(&self) -> Result<Standing> {
        self.as_account(|state, _, user, _| {
            Ok(Standing {
                suspension: state.suspensions.get(user).cloned(),
                report_decided: state.report_decided(user),
            })
        })
    }

    async fn closing(&self, space_id: &RoomId) -> Result<Option<Closing>> {
        self.told(space_id)
    }

    async fn deletion(&self, room_id: &RoomId, event_id: &EventId) -> Result<Option<Deletion>> {
        self.why_deleted(room_id, event_id)
    }

    async fn own_data(&self, cursor: Option<&str>) -> Result<Option<OwnDataPage>> {
        self.copy(cursor).map(Some)
    }
}
