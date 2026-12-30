// SPDX-License-Identifier: AGPL-3.0-only

//! The conformance suite of [`ServerApi`]: what a login goes through, and
//! what a server says about communities, on the fake and on the real client
//! with the server modules behind it.
//!
//! Run it with [`server_conformance_tests!`](crate::server_conformance_tests)
//! and a [`ServerHarness`]. The accounts are new ones in every test. A real
//! server sends one address one code a minute and lets one phone ask only so
//! often, so the suite is sparing with both, and
//! [`ServerHarness::pass`] waits there.

mod communities;
mod media;
mod own_data;
mod reports;

use std::fmt::Debug;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Map, Value, json};
use usir_types::crypto::{CrossSigningReset, ReauthCredential};
use usir_types::error::codes::{M_FORBIDDEN, M_INVALID_PARAM, M_UNKNOWN_TOKEN, NO_SESSION};
use usir_types::error_codes::*;
use usir_types::identity::{IdentityPublicKey, ReauthPurpose};
use usir_types::matrix::{Device, Session};
use usir_types::server_api::{
    Challenge, ChallengeAnswer, CodeAddress, CodeSent, KeyLogin, LoginMethod, LoginResult, LoginService, ReauthProof,
    ReauthScope, ReauthSigner, ServiceLogin, Standing, Takeover,
};
use usir_types::{CommunityRef, DeviceId, ErrorKind, Result, ServerApi, UserId};

pub use self::communities::*;
pub use self::media::*;
pub use self::own_data::*;
pub use self::reports::*;

const TEN_MINUTES: Duration = Duration::from_secs(600);
const FIVE_MINUTES: Duration = Duration::from_secs(300);

/// A little more than a server waits between two codes to one address.
const NEXT_CODE: Duration = Duration::from_secs(61);

/// What the suite needs around a [`ServerApi`].
#[async_trait]
pub trait ServerHarness: Send + Sync {
    /// The server under test, without a login.
    fn server(&self) -> Arc<dyn ServerApi>;

    /// The same server with the login `session`.
    fn with_login(&self, session: &Session) -> Arc<dyn ServerApi>;

    /// A new device on that server, not logged in yet.
    async fn device(&self) -> Device;

    /// What solves `challenge`.
    async fn solve(&self, challenge: &Challenge) -> ChallengeAnswer;

    /// An address for `method`, email or phone, that nobody has used.
    fn new_address(&self, method: LoginMethod) -> CodeAddress;

    /// The last code that arrived at `address`.
    async fn last_code(&self, address: &CodeAddress) -> String;

    /// A name that nobody has used at a login service.
    fn new_person(&self) -> String;

    /// `person` signs in at `service`: the identity token, with the nonce
    /// of `contracts/formats/oidc-nonce.md` for this server.
    async fn sign_in(&self, service: LoginService, person: &str, nonce: TokenNonce<'_>) -> String;

    /// A new key identity for the server under test.
    fn new_key(&self) -> Box<dyn TestKey>;

    /// A community called `name` with one member, on another server that the
    /// one under test can reach.
    async fn community_elsewhere(&self, name: &str) -> CommunityRef;

    /// `duration` passes.
    async fn pass(&self, duration: Duration);
}

/// What the nonce of an identity token is made from.
#[derive(Clone, Copy)]
pub enum TokenNonce<'a> {
    /// The server's nonce for a login.
    Login(&'a [u8; 32]),
    /// The `reauth_id` of a second verification.
    Reauth(&'a [u8; 32]),
}

/// A key of a key identity, which signs as the app does.
#[async_trait]
pub trait TestKey: Send + Sync {
    /// The account of the identity.
    fn user_id(&self) -> UserId;

    /// The key.
    fn public_key(&self) -> IdentityPublicKey;

    /// Signs a login.
    async fn sign_login(&self, challenge: &[u8; 32]) -> Value;

    /// Signs a second verification.
    async fn sign_reauth(&self, reauth_id: &[u8; 32], purpose: ReauthPurpose) -> Value;

    /// The next key of the identity, and the proof that it replaces this
    /// one.
    async fn next(&self) -> (Box<dyn TestKey>, Value);
}

/// Runs the suite: one `#[test]` for each case. `$harness` is evaluated
/// inside a tokio runtime.
#[macro_export]
macro_rules! server_conformance_tests {
    ($harness:expr) => {
        $crate::server_conformance_tests!(@cases $harness;
            servers_describe_themselves,
            a_mail_signs_up,
            a_text_message_signs_up,
            wrong_codes_run_out,
            a_solved_puzzle_counts_once,
            login_services_sign_up_and_log_in,
            a_key_signs_up_and_logs_in,
            a_second_phone_takes_over,
            the_next_login_replaces_a_new_phone,
            a_new_phone_can_give_up,
            a_replaced_key_is_over,
            a_key_confirms_the_end_of_an_account,
            a_key_confirms_new_encryption_keys,
            a_login_service_confirms,
            a_login_passphrase_is_asked_for,
            a_login_passphrase_can_be_removed,
            the_relay_has_credentials,
            a_new_account_is_in_good_standing,
            some_calls_need_a_login,
            a_community_is_created_once,
            a_server_says_why_there_is_no_community,
            a_community_shows_itself_to_strangers,
            communities_can_be_on_other_servers,
            servers_know_whom_they_reach,
            the_directory_finds_listed_communities,
            the_owner_learns_what_the_directory_made_of_a_listing,
            communities_need_a_login,
            files_take_space,
            a_file_goes_there_and_back,
            an_encrypted_message_shows_several_files,
            only_its_own_message_confirms_a_file,
            a_file_is_given_up,
            only_the_declared_file_gets_there,
            an_address_is_for_one_file,
            a_server_says_why_it_takes_no_file,
            pictures_are_shown_by_their_events,
            files_need_a_login,
            a_community_is_reported_with_its_messages,
            other_operators_get_a_report_only_if_the_user_wants,
            only_what_is_there_can_be_reported,
            a_message_of_a_chat_opens_with_its_own_key,
            whoever_reported_sees_their_own,
            reports_need_a_login,
            an_account_gets_what_the_server_keeps_about_it,
        );
    };
    (@cases $harness:expr; $($case:ident),* $(,)?) => {
        $(
            #[test]
            fn $case() {
                $crate::block_on(async {
                    let harness = $harness;
                    $crate::server_api::conformance::$case(&harness).await;
                });
            }
        )*
    };
}

/// The code of a refusal.
fn code<T: Debug>(result: Result<T>) -> String {
    result.expect_err("a refusal").code
}

/// Whether something counts for `expected`, but for the time that the
/// request took.
fn about(valid_for: Duration, expected: Duration) -> bool {
    valid_for <= expected + Duration::from_secs(2) && valid_for + Duration::from_secs(60) >= expected
}

/// Solves a puzzle for `method`.
async fn solved(h: &dyn ServerHarness, method: LoginMethod) -> ChallengeAnswer {
    let challenge = h.server().challenge(method).await.expect("a puzzle");
    assert!(challenge.is_bearable() && about(challenge.valid_for, TEN_MINUTES));
    h.solve(&challenge).await
}

/// Has a code sent to `address`.
async fn send_code(h: &dyn ServerHarness, address: &CodeAddress) -> (CodeSent, String) {
    let answer = solved(h, address.method()).await;
    let sent = h.server().send_code(address, &answer, None).await.expect("a code");
    (sent, h.last_code(address).await)
}

/// Logs a new device in.
async fn log_in(h: &dyn ServerHarness, result: &LoginResult) -> (Device, Arc<dyn ServerApi>) {
    let device = h.device().await;
    let session = device.matrix.login_with_token(&result.login_token, &result.device_id);
    let session = session.await.expect("the login token counts");
    assert_eq!(
        (&session.user_id, &session.device_id),
        (&result.user_id, &result.device_id)
    );
    let server = h.with_login(&session);
    (device, server)
}

/// A new account with a new address, on its first device.
async fn sign_up_with_code(h: &dyn ServerHarness, address: &CodeAddress) -> (LoginResult, Arc<dyn ServerApi>) {
    let (sent, right) = send_code(h, address).await;
    let result = h.server().verify_code(&sent.session, &right, None).await;
    let result = result.expect("a new account");
    let (_, server) = log_in(h, &result).await;
    (result, server)
}

/// A login of `key` with a new challenge.
async fn key_login(h: &dyn ServerHarness, key: &dyn TestKey) -> KeyLogin {
    let challenge = h.server().key_challenge(None).await.expect("a challenge");
    assert!(about(challenge.valid_for, FIVE_MINUTES));
    KeyLogin {
        public_key: key.public_key(),
        user_id: None,
        signature: key.sign_login(&challenge.challenge).await,
        login_only: false,
        answer: None,
        invite_code: None,
    }
}

/// Makes the account of `key`.
pub async fn sign_up_with_key(h: &dyn ServerHarness, key: &dyn TestKey) -> LoginResult {
    let login = KeyLogin {
        answer: Some(solved(h, LoginMethod::Key).await),
        ..key_login(h, key).await
    };
    let result = h.server().verify_key(&login).await.expect("a new account");
    assert!(result.new_account && !result.takeover_required);
    result
}

/// Another login to the account of `key`.
pub async fn log_in_with_key(h: &dyn ServerHarness, key: &dyn TestKey) -> LoginResult {
    let login = key_login(h, key).await;
    let result = h.server().verify_key(&login).await.expect("an account");
    assert!(!result.new_account);
    result
}

/// The device behind `server` is logged out, for the server modules and for
/// Matrix.
async fn assert_logged_out(device: &Device, server: &dyn ServerApi) {
    let over = server.takeover().await.expect_err("logged out");
    assert_eq!(
        (over.kind, over.code.as_str()),
        (ErrorKind::Unauthorized, M_UNKNOWN_TOKEN)
    );
    let over = device.matrix.sync_once(Duration::ZERO).await.expect_err("logged out");
    assert_eq!(
        (over.kind, over.code.as_str()),
        (ErrorKind::Unauthorized, M_UNKNOWN_TOKEN)
    );
}

pub async fn servers_describe_themselves<H: ServerHarness>(h: &H) {
    let server = h.server();
    let info = server.server_info().await.unwrap();
    assert_eq!(info.server_name, server.address().name);
    assert!(!info.version.is_empty());
    assert_eq!(info.sign_up_methods, LoginMethod::ALL);
    assert_eq!(info.login_methods, LoginMethod::ALL);
    let retention = info.retention;
    assert!(retention.community_days_min <= retention.community_days_default);
    assert!(retention.community_days_default <= retention.community_days_max);
    assert!(retention.community_days_min.is_some() && info.limits.members.is_some());
    assert!(server.server_time().is_some());
}

/// A new address becomes an account, whose device is the one that the server
/// chose.
async fn a_code_signs_up(h: &dyn ServerHarness, method: LoginMethod) {
    let server = h.server();
    let address = h.new_address(method);
    let (sent, right) = send_code(h, &address).await;
    assert_eq!(sent.session.method, method);
    assert!(about(sent.valid_for, TEN_MINUTES) && sent.resend_after > Duration::ZERO);

    let result = server.verify_code(&sent.session, &right, None).await.unwrap();
    assert!(result.new_account && !result.takeover_required);
    assert!(result.valid_for > Duration::ZERO);
    assert_eq!(result.user_id.server_name(), Some(server.address().name.as_str()));
    let again = server.verify_code(&sent.session, &right, None).await;
    assert_eq!(code(again), USIR_AUTH_CODE_EXPIRED);

    let (_, server) = log_in(h, &result).await;
    assert_eq!(server.takeover().await.unwrap(), None);
}

pub async fn a_mail_signs_up<H: ServerHarness>(h: &H) {
    a_code_signs_up(h, LoginMethod::Email).await;
}

pub async fn a_text_message_signs_up<H: ServerHarness>(h: &H) {
    a_code_signs_up(h, LoginMethod::Phone).await;
}

pub async fn wrong_codes_run_out<H: ServerHarness>(h: &H) {
    let server = h.server();
    let address = h.new_address(LoginMethod::Email);
    let (sent, right) = send_code(h, &address).await;

    // The next one to the same address has to wait.
    let answer = solved(h, LoginMethod::Email).await;
    let too_soon = server.send_code(&address, &answer, None).await.unwrap_err();
    assert_eq!(
        (too_soon.kind, too_soon.code.as_str()),
        (ErrorKind::RateLimited, USIR_AUTH_DELIVERY_LIMIT_EXCEEDED)
    );
    assert!(matches!(too_soon.retry_after_ms, Some(1..=60_000)), "{too_soon:?}");

    // What is no code does not count as a try.
    let no_code = server.verify_code(&sent.session, "12345", None).await;
    assert_eq!(code(no_code), M_INVALID_PARAM);
    let wrong = format!("{:06}", (right.parse::<u32>().unwrap() + 1) % 1_000_000);
    for left in (0..5).rev() {
        let refused = server.verify_code(&sent.session, &wrong, None).await.unwrap_err();
        assert_eq!(refused.code, USIR_AUTH_CODE_INVALID);
        assert_eq!(refused.params.and_then(|params| params.attempts_left), Some(left));
    }
    let late = server.verify_code(&sent.session, &right, None).await;
    assert_eq!(code(late), USIR_AUTH_CODE_EXPIRED);
}

pub async fn a_solved_puzzle_counts_once<H: ServerHarness>(h: &H) {
    let server = h.server();
    let address = h.new_address(LoginMethod::Email);
    let answer = solved(h, LoginMethod::Email).await;

    // What the server looks at first leaves the answer as it is.
    let no_address = CodeAddress::Email("nobody".to_owned());
    let refused = server.send_code(&no_address, &answer, None).await;
    assert_eq!(code(refused), M_INVALID_PARAM);
    let refused = server.send_code(&address, &answer, Some("NO-SUCH-CODE")).await;
    assert_eq!(code(refused), USIR_AUTH_INVITE_CODE_INVALID);

    server.send_code(&address, &answer, None).await.unwrap();
    let another = h.new_address(LoginMethod::Email);
    let refused = server.send_code(&another, &answer, None).await;
    assert_eq!(code(refused), USIR_AUTH_CHALLENGE_INVALID);

    // Nor does the answer to another puzzle.
    let for_a_key = solved(h, LoginMethod::Key).await;
    let refused = server.send_code(&another, &for_a_key, None).await;
    assert_eq!(code(refused), USIR_AUTH_CHALLENGE_INVALID);
}

pub async fn login_services_sign_up_and_log_in<H: ServerHarness>(h: &H) {
    let server = h.server();
    for service in [LoginService::Google, LoginService::Apple] {
        let person = h.new_person();
        let nonce = server.service_nonce(service).await.unwrap();
        assert!(about(nonce.valid_for, TEN_MINUTES));
        let mut login = ServiceLogin {
            service,
            id_token: h
                .sign_in(service, &person, TokenNonce::Login(&nonce.server_nonce))
                .await,
            server_nonce: nonce.server_nonce,
            answer: None,
            invite_code: None,
        };
        // The token stays good for another try with what was missing.
        let refused = server.log_in_with_service(&login).await;
        assert_eq!(code(refused), USIR_AUTH_CHALLENGE_REQUIRED, "{service:?}");
        login.answer = Some(solved(h, service.into()).await);
        let first = server.log_in_with_service(&login).await.unwrap();
        assert!(first.new_account && !first.takeover_required);
        let refused = server.log_in_with_service(&login).await;
        assert_eq!(code(refused), USIR_AUTH_OIDC_NONCE_MISMATCH, "{service:?}");

        // An account that is there takes no puzzle. A token for another
        // login does not count.
        let nonce = server.service_nonce(service).await.unwrap();
        let next = ServiceLogin {
            service,
            id_token: h
                .sign_in(service, &person, TokenNonce::Login(&nonce.server_nonce))
                .await,
            server_nonce: nonce.server_nonce,
            answer: None,
            invite_code: None,
        };
        let mixed = ServiceLogin {
            id_token: login.id_token.clone(),
            ..next.clone()
        };
        let refused = server.log_in_with_service(&mixed).await;
        assert_eq!(code(refused), USIR_AUTH_OIDC_NONCE_MISMATCH, "{service:?}");
        let no_token = ServiceLogin {
            id_token: "no token".to_owned(),
            ..next.clone()
        };
        let refused = server.log_in_with_service(&no_token).await;
        assert_eq!(code(refused), USIR_AUTH_OIDC_TOKEN_INVALID, "{service:?}");
        let again = server.log_in_with_service(&next).await.unwrap();
        assert_eq!(
            (again.user_id, again.new_account),
            (first.user_id, false),
            "{service:?}"
        );
    }
}

pub async fn a_key_signs_up_and_logs_in<H: ServerHarness>(h: &H) {
    let server = h.server();
    let key = h.new_key();
    let login = KeyLogin {
        login_only: true,
        ..key_login(h, &*key).await
    };
    let unknown = server.verify_key(&login).await.unwrap_err();
    assert_eq!(
        (unknown.kind, unknown.code.as_str()),
        (ErrorKind::NotFound, USIR_AUTH_KEY_NOT_REGISTERED)
    );

    // The signature stays good for another try with what was missing or
    // wrong.
    let mut login = key_login(h, &*key).await;
    let refused = server.verify_key(&login).await;
    assert_eq!(code(refused), USIR_AUTH_CHALLENGE_REQUIRED);
    login.answer = Some(solved(h, LoginMethod::Email).await);
    let refused = server.verify_key(&login).await;
    assert_eq!(code(refused), USIR_AUTH_CHALLENGE_INVALID);
    login.answer = Some(solved(h, LoginMethod::Key).await);
    let first = server.verify_key(&login).await.unwrap();
    assert!(first.new_account && !first.takeover_required);
    assert_eq!(first.user_id, key.user_id());

    // An account that is there takes no puzzle, and a signature counts once.
    let login = KeyLogin {
        user_id: Some(key.user_id()),
        login_only: true,
        ..key_login(h, &*key).await
    };
    let again = server.verify_key(&login).await.unwrap();
    assert_eq!((&again.user_id, again.new_account), (&first.user_id, false));
    let refused = server.verify_key(&login).await;
    assert_eq!(code(refused), USIR_AUTH_KEY_SIGNATURE_INVALID);

    // Neither another key nor another account.
    let other = h.new_key();
    let forged = KeyLogin {
        public_key: key.public_key(),
        ..key_login(h, &*other).await
    };
    let refused = server.verify_key(&forged).await;
    assert_eq!(code(refused), USIR_AUTH_KEY_SIGNATURE_INVALID);
    let elsewhere = KeyLogin {
        user_id: Some(key.user_id()),
        ..key_login(h, &*other).await
    };
    let refused = server.verify_key(&elsewhere).await;
    assert_eq!(code(refused), USIR_AUTH_KEY_SIGNATURE_INVALID);
}

pub async fn a_second_phone_takes_over<H: ServerHarness>(h: &H) {
    let key = h.new_key();
    let (old_device, old) = log_in(h, &sign_up_with_key(h, &*key).await).await;
    assert_eq!(old.takeover().await.unwrap(), None);
    assert_eq!(code(old.keep_takeover().await), USIR_AUTH_TAKEOVER_NOT_FOUND);

    let result = log_in_with_key(h, &*key).await;
    assert!(result.takeover_required);
    // Nothing happens before the new device is logged in.
    assert_eq!(old.takeover().await.unwrap(), None);
    let (_, new) = log_in(h, &result).await;
    let new_device_of = |takeover: Option<Takeover>| -> Option<DeviceId> {
        takeover.map(|takeover| {
            assert!(about(takeover.valid_for, TEN_MINUTES));
            takeover.new_device
        })
    };
    let expected = Some(result.device_id.clone());
    assert_eq!(new_device_of(old.takeover().await.unwrap()), expected);
    assert_eq!(new_device_of(new.takeover().await.unwrap()), expected);

    // Only the new one has a say in it.
    assert_eq!(code(old.keep_takeover().await), USIR_AUTH_TAKEOVER_NOT_FOUND);
    assert_eq!(code(old.complete_takeover().await), USIR_AUTH_TAKEOVER_NOT_FOUND);
    assert_eq!(new_device_of(new.keep_takeover().await.ok()), expected);
    new.complete_takeover().await.unwrap();
    assert_eq!(new.takeover().await.unwrap(), None);
    assert_eq!(code(new.complete_takeover().await), USIR_AUTH_TAKEOVER_NOT_FOUND);
    assert_logged_out(&old_device, &*old).await;
}

pub async fn the_next_login_replaces_a_new_phone<H: ServerHarness>(h: &H) {
    let key = h.new_key();
    let (_, old) = log_in(h, &sign_up_with_key(h, &*key).await).await;
    let (second_device, second) = log_in(h, &log_in_with_key(h, &*key).await).await;
    let third = log_in_with_key(h, &*key).await;
    assert!(third.takeover_required);
    log_in(h, &third).await;
    assert_logged_out(&second_device, &*second).await;
    let takeover = old.takeover().await.unwrap().expect("a takeover");
    assert_eq!(takeover.new_device, third.device_id);
}

pub async fn a_new_phone_can_give_up<H: ServerHarness>(h: &H) {
    let key = h.new_key();
    let (_, old) = log_in(h, &sign_up_with_key(h, &*key).await).await;
    let (new_device, new) = log_in(h, &log_in_with_key(h, &*key).await).await;
    assert!(old.takeover().await.unwrap().is_some());
    new_device.matrix.log_out().await.unwrap();
    assert_eq!(old.takeover().await.unwrap(), None);
    assert_logged_out(&new_device, &*new).await;
}

pub async fn a_replaced_key_is_over<H: ServerHarness>(h: &H) {
    let server = h.server();
    let key = h.new_key();
    let (_, old) = log_in(h, &sign_up_with_key(h, &*key).await).await;
    let (second_device, second) = log_in(h, &log_in_with_key(h, &*key).await).await;

    let no_proof = old.rotate_key(&json!({})).await;
    assert_eq!(code(no_proof), USIR_AUTH_KEY_ROTATION_INVALID);
    let (next, proof) = key.next().await;
    old.rotate_key(&proof).await.unwrap();
    // The device that asked stays, alone.
    assert_eq!(old.takeover().await.unwrap(), None);
    assert_logged_out(&second_device, &*second).await;
    let again = old.rotate_key(&proof).await.unwrap_err();
    assert_eq!(
        (again.kind, again.code.as_str()),
        (ErrorKind::Conflict, USIR_AUTH_KEY_ROTATION_CONFLICT)
    );

    let refused = server.verify_key(&key_login(h, &*key).await).await;
    assert_eq!(code(refused), USIR_AUTH_KEY_SUPERSEDED);
    // The new key leads to the account, whose ID it does not give.
    let result = log_in_with_key(h, &*next).await;
    assert_eq!(result.user_id, key.user_id());
}

/// What a key signs for a second verification of its account.
async fn key_proof(h: &dyn ServerHarness, key: &dyn TestKey, scope: &ReauthScope) -> ReauthProof {
    let server = h.server();
    let user = key.user_id();
    let started = server.start_signed_reauth(scope, &user, ReauthSigner::Key).await;
    let started = started.expect("a second verification");
    assert!(about(started.valid_for, FIVE_MINUTES));
    let purpose = scope.purpose().expect("a key can sign it");
    ReauthProof::Key {
        reauth_id: started.reauth_id,
        signature: key.sign_reauth(&started.reauth_id, purpose).await,
    }
}

pub async fn a_key_confirms_the_end_of_an_account<H: ServerHarness>(h: &H) {
    let server = h.server();
    let key = h.new_key();
    let (device, account) = log_in(h, &sign_up_with_key(h, &*key).await).await;
    let made_up = ReauthCredential::new("no-credential".to_owned());
    assert_eq!(code(server.deactivate(&made_up).await), USIR_AUTH_REAUTH_INVALID);

    // Signed for something else, which leaves the verification open.
    let proof = key_proof(h, &*key, &ReauthScope::Deactivate).await;
    let ReauthProof::Key { reauth_id, .. } = &proof else {
        unreachable!("made just now");
    };
    let for_something_else = ReauthProof::Key {
        reauth_id: *reauth_id,
        signature: key.sign_reauth(reauth_id, ReauthPurpose::MatrixUia).await,
    };
    let refused = server.verify_reauth(&for_something_else).await;
    assert_eq!(code(refused), USIR_AUTH_KEY_SIGNATURE_INVALID);
    let confirmed = server.verify_reauth(&proof).await.unwrap();
    assert_eq!(confirmed.user_id, key.user_id());
    assert!(about(confirmed.valid_for, TEN_MINUTES));
    let refused = server.verify_reauth(&proof).await;
    assert_eq!(code(refused), USIR_AUTH_KEY_SIGNATURE_INVALID);

    server.deactivate(&confirmed.credential).await.unwrap();
    assert_logged_out(&device, &*account).await;
    let gone = server.deactivate(&confirmed.credential).await;
    assert_eq!(code(gone), USIR_AUTH_REAUTH_INVALID);
    let gone = server.verify_key(&key_login(h, &*key).await).await;
    assert_eq!(code(gone), "M_USER_DEACTIVATED");
    // It has forgotten the key: here it does not say what became of the
    // account.
    let proof = key_proof(h, &*key, &ReauthScope::Deactivate).await;
    let gone = server.verify_reauth(&proof).await;
    assert_eq!(code(gone), USIR_AUTH_KEY_SIGNATURE_INVALID);
}

pub async fn a_key_confirms_new_encryption_keys<H: ServerHarness>(h: &H) {
    let server = h.server();
    let key = h.new_key();
    let (device, _) = log_in(h, &sign_up_with_key(h, &*key).await).await;
    device.matrix.sync_once(Duration::ZERO).await.unwrap();
    device.crypto.bootstrap_cross_signing().await.unwrap();
    let new_keys = device.crypto.start_cross_signing_reset().await.unwrap();
    let CrossSigningReset::NeedsReauth { uia_session } = device.crypto.submit_cross_signing_reset().await.unwrap()
    else {
        panic!("the server asks for a second verification");
    };
    let scope = ReauthScope::MatrixUia { session: uia_session };
    let proof = key_proof(h, &*key, &scope).await;
    let confirmed = server.verify_reauth(&proof).await.unwrap();
    device
        .crypto
        .finish_cross_signing_reset(&confirmed.credential)
        .await
        .unwrap();
    let own = device.crypto.own_cross_signing().await.unwrap();
    assert_eq!(own.master_key, Some(new_keys));
}

pub async fn a_login_service_confirms<H: ServerHarness>(h: &H) {
    let server = h.server();
    let google = LoginService::Google;
    let person = h.new_person();
    let nonce = server.service_nonce(google).await.unwrap();
    let login = ServiceLogin {
        service: google,
        id_token: h.sign_in(google, &person, TokenNonce::Login(&nonce.server_nonce)).await,
        server_nonce: nonce.server_nonce,
        answer: Some(solved(h, LoginMethod::Google).await),
        invite_code: None,
    };
    let user = server.log_in_with_service(&login).await.unwrap().user_id;

    let start = || server.start_signed_reauth(&ReauthScope::Deactivate, &user, ReauthSigner::Service(google));
    let reauth_id = start().await.unwrap().reauth_id;
    // A token for a login does not confirm anything, and somebody else's
    // ends the verification.
    let proof = |id_token| ReauthProof::Service { reauth_id, id_token };
    let for_a_login = h.sign_in(google, &person, TokenNonce::Login(&reauth_id)).await;
    let refused = server.verify_reauth(&proof(for_a_login)).await;
    assert_eq!(code(refused), USIR_AUTH_OIDC_NONCE_MISMATCH);
    let stranger = h.new_person();
    let theirs = h.sign_in(google, &stranger, TokenNonce::Reauth(&reauth_id)).await;
    let refused = server.verify_reauth(&proof(theirs)).await;
    assert_eq!(code(refused), USIR_AUTH_REAUTH_WRONG_ACCOUNT);
    let own = h.sign_in(google, &person, TokenNonce::Reauth(&reauth_id)).await;
    let refused = server.verify_reauth(&proof(own)).await;
    assert_eq!(code(refused), USIR_AUTH_OIDC_NONCE_MISMATCH);

    let reauth_id = start().await.unwrap().reauth_id;
    let id_token = h.sign_in(google, &person, TokenNonce::Reauth(&reauth_id)).await;
    let confirmed = server
        .verify_reauth(&ReauthProof::Service { reauth_id, id_token })
        .await;
    assert_eq!(confirmed.unwrap().user_id, user);
}

const PASSPHRASE: &str = "correct horse battery";

pub async fn a_login_passphrase_is_asked_for<H: ServerHarness>(h: &H) {
    let server = h.server();
    let address = h.new_address(LoginMethod::Email);
    let (first, account) = sign_up_with_code(h, &address).await;
    let guard = account.login_guard().await.unwrap();
    assert!(guard.available && !guard.enabled && guard.set.is_none());
    assert_eq!(code(account.set_login_guard("short", None).await), "M_WEAK_PASSWORD");
    account.set_login_guard(PASSPHRASE, None).await.unwrap();
    let guard = account.login_guard().await.unwrap();
    assert!(guard.enabled && guard.set.is_some() && guard.wrong_attempts == 0);
    // Changing it takes a second verification.
    let refused = account.set_login_guard("another passphrase", None).await;
    assert_eq!(code(refused), USIR_AUTH_REAUTH_INVALID);

    h.pass(NEXT_CODE).await;
    let (sent, right) = send_code(h, &address).await;
    let refused = server.verify_code(&sent.session, &right, None).await;
    assert_eq!(code(refused), USIR_AUTH_LOGIN_GUARD_REQUIRED);
    let refused = server
        .verify_code(&sent.session, &right, Some("another passphrase"))
        .await;
    let refused = refused.unwrap_err();
    assert_eq!(
        (refused.code.as_str(), refused.retry_after_ms),
        (USIR_AUTH_LOGIN_GUARD_INVALID, Some(0))
    );
    // Whoever has the account learns of it.
    let guard = account.login_guard().await.unwrap();
    assert!(guard.wrong_attempts == 1 && guard.last_wrong.is_some());
    let result = server
        .verify_code(&sent.session, &right, Some(PASSPHRASE))
        .await
        .unwrap();
    assert_eq!((&result.user_id, result.new_account), (&first.user_id, false));
    assert!(result.takeover_required);
}

pub async fn a_login_passphrase_can_be_removed<H: ServerHarness>(h: &H) {
    let server = h.server();
    let address = h.new_address(LoginMethod::Email);
    let (result, account) = sign_up_with_code(h, &address).await;
    account.set_login_guard(PASSPHRASE, None).await.unwrap();
    let made_up = ReauthCredential::new("no-credential".to_owned());
    let refused = account.remove_login_guard(&made_up).await;
    assert_eq!(code(refused), USIR_AUTH_REAUTH_INVALID);

    h.pass(NEXT_CODE).await;
    let answer = solved(h, LoginMethod::Email).await;
    let scope = ReauthScope::LoginGuard;
    let sent = server
        .start_code_reauth(&scope, &result.user_id, &address, &answer)
        .await;
    let sent = sent.unwrap();
    let right = h.last_code(&address).await;
    // A code for this does not log in.
    let refused = server.verify_code(&sent.session, &right, Some(PASSPHRASE)).await;
    assert_eq!(code(refused), USIR_AUTH_CODE_EXPIRED);
    let proof = ReauthProof::Code {
        session: sent.session,
        code: right,
        login_guard: None,
    };
    let confirmed = server.verify_reauth(&proof).await.unwrap();
    assert_eq!(confirmed.user_id, result.user_id);
    account.remove_login_guard(&confirmed.credential).await.unwrap();
    assert!(!account.login_guard().await.unwrap().enabled);
    // Once more does no harm.
    account.remove_login_guard(&confirmed.credential).await.unwrap();
}

pub async fn the_relay_has_credentials<H: ServerHarness>(h: &H) {
    let key = h.new_key();
    let (_, account) = log_in(h, &sign_up_with_key(h, &*key).await).await;
    let info = h.server().server_info().await.unwrap();
    assert!(info.relay_available);
    let credentials = account.relay_credentials().await.unwrap();
    assert!(!credentials.uris.is_empty() && credentials.valid_for > Duration::ZERO);
    assert_eq!(Some(credentials.max_file_bytes), info.relay_max_file_bytes);

    // An account that logs in with a key has no login passphrase.
    assert!(!account.login_guard().await.unwrap().available);
    let refused = account.set_login_guard(PASSPHRASE, None).await;
    assert_eq!(code(refused), M_FORBIDDEN);
}

/// Only the operator can suspend an account or decide about a report, and the
/// suite is none. What the server says then is in `tests/e2e/wp10/`.
pub async fn a_new_account_is_in_good_standing<H: ServerHarness>(h: &H) {
    let key = h.new_key();
    let (_, account) = log_in(h, &sign_up_with_key(h, &*key).await).await;
    assert_eq!(account.standing().await, Ok(Standing::default()));
}

pub async fn some_calls_need_a_login<H: ServerHarness>(h: &H) {
    let server = h.server();
    assert_eq!(code(server.takeover().await), NO_SESSION);
    assert_eq!(code(server.relay_credentials().await), NO_SESSION);
    assert_eq!(code(server.login_guard().await), NO_SESSION);
    assert_eq!(code(server.standing().await), NO_SESSION);
    let over = h.with_login(&Session {
        user_id: UserId::new(format!("@nobody:{}", server.address().name)),
        device_id: DeviceId::new("NOBODY"),
        access_token: "no-token".to_owned(),
        refresh_token: None,
    });
    let refused = over.takeover().await.unwrap_err();
    assert_eq!(
        (refused.kind, refused.code.as_str()),
        (ErrorKind::Unauthorized, M_UNKNOWN_TOKEN)
    );
}
