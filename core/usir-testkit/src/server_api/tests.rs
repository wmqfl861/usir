// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use usir_types::MatrixGateway as _;
use usir_types::identity::{IdentityProvider as _, IdentityPublicKey, MnemonicLanguage, ReauthPurpose};
use usir_types::matrix::Session;

use super::conformance::{NewDevice, ServerHarness, TestKey, TokenNonce};
use super::*;
use crate::block_on;
use crate::clock::ManualClock;
use crate::identity::{FakeIdentity, FakeIdentityNetwork};
use crate::platform::SeededRng;

/// The suite on the fake, whose clock moves only when a test says so.
struct FakeHarness {
    server: FakeServer,
    clock: Arc<ManualClock>,
    next: AtomicU64,
}

impl FakeHarness {
    fn new() -> Self {
        let clock = Arc::new(ManualClock::new(Timestamp::from_millis(1_797_465_600_000)));
        let matrix = FakeMatrix::with_clock("fake.usir.test", clock.clone());
        Self {
            server: FakeServer::new(&matrix),
            clock,
            next: AtomicU64::new(0),
        }
    }

    fn next(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    fn key(&self) -> FakeKey {
        let key = IdentityPublicKey::new(URL_SAFE_NO_PAD.encode(made_up::<32>(self.server.matrix.next_number())));
        FakeKey {
            user: identity::account_of_key(&key, "fake.usir.test").expect("a key"),
            key,
            server: self.server.clone(),
        }
    }
}

struct FakeKey {
    user: UserId,
    key: IdentityPublicKey,
    server: FakeServer,
}

impl FakeKey {
    fn sign(&self, ctx: &str, field: &str, bytes: &[u8; 32], purpose: Option<ReauthPurpose>) -> Value {
        let mut object = json!({
            "v": 1,
            "ctx": ctx,
            "server_name": "fake.usir.test",
            field: URL_SAFE_NO_PAD.encode(bytes),
            "ts": self.server.matrix.clock().now().as_millis(),
        });
        if let Some(purpose) = purpose {
            object["purpose"] = json!(purpose.as_str());
        }
        identity::signed(&self.key, object)
    }
}

#[async_trait]
impl TestKey for FakeKey {
    fn user_id(&self) -> UserId {
        self.user.clone()
    }

    fn public_key(&self) -> IdentityPublicKey {
        self.key.clone()
    }

    async fn sign_login(&self, challenge: &[u8; 32]) -> Value {
        self.sign("usir:key-login:v1", "challenge", challenge, None)
    }

    async fn sign_reauth(&self, reauth_id: &[u8; 32], purpose: ReauthPurpose) -> Value {
        self.sign("usir:key-reauth:v1", "reauth_id", reauth_id, Some(purpose))
    }

    async fn next(&self) -> (Box<dyn TestKey>, Value) {
        let next = made_up::<32>(self.server.matrix.next_number());
        let next = FakeKey {
            user: self.user.clone(),
            key: IdentityPublicKey::new(URL_SAFE_NO_PAD.encode(next)),
            server: self.server.clone(),
        };
        let proof = json!({
            "server_name": "fake.usir.test",
            "rotation": { "prev_key": self.key, "new_key": next.key },
            "ts": self.server.matrix.clock().now().as_millis(),
        });
        (Box::new(next), proof)
    }
}

#[async_trait]
impl ServerHarness for FakeHarness {
    fn server(&self) -> Arc<dyn ServerApi> {
        Arc::new(self.server.api(None))
    }

    fn with_login(&self, session: &Session) -> Arc<dyn ServerApi> {
        Arc::new(self.server.api(Some(&session.access_token)))
    }

    async fn device(&self) -> NewDevice {
        NewDevice::new(Arc::new(self.server.matrix.client()))
    }

    async fn solve(&self, challenge: &Challenge) -> ChallengeAnswer {
        solve(challenge)
    }

    fn new_address(&self, method: LoginMethod) -> CodeAddress {
        match method {
            LoginMethod::Phone => CodeAddress::Phone(format!("+86138{:08}", self.next())),
            _ => CodeAddress::Email(format!("somebody{}@example.org", self.next())),
        }
    }

    async fn last_code(&self, address: &CodeAddress) -> String {
        self.server.last_code(address).expect("a code")
    }

    fn new_person(&self) -> String {
        format!("person{}", self.next())
    }

    async fn sign_in(&self, service: LoginService, person: &str, nonce: TokenNonce<'_>) -> String {
        let nonce = match nonce {
            TokenNonce::Login(nonce) => token_nonce("usir:oidc-nonce:v1", nonce, "fake.usir.test"),
            TokenNonce::Reauth(reauth_id) => token_nonce("usir:oidc-reauth:v1", reauth_id, "fake.usir.test"),
        };
        self.server.sign_in(service, person, &nonce)
    }

    fn new_key(&self) -> Box<dyn TestKey> {
        Box::new(self.key())
    }

    async fn pass(&self, duration: Duration) {
        self.clock.advance(duration);
    }
}

crate::server_conformance_tests!(FakeHarness::new());

// What only the fake shows: the controls of `FakeServer`.

/// Kind and code of a refusal.
fn refusal<T>(result: Result<T>) -> (ErrorKind, String) {
    let refused = result.err().expect("a refusal");
    (refused.kind, refused.code)
}

/// Whoever reads the mails to `address` logs in, more than a minute after
/// the last time.
async fn log_in_by_mail(h: &FakeHarness, address: &CodeAddress, invite_code: Option<&str>) -> Result<LoginResult> {
    h.clock.advance(MINUTE);
    let server = h.server.api(None);
    let answer = solve(&server.challenge(LoginMethod::Email).await?);
    let sent = server.send_code(address, &answer, invite_code).await?;
    let code = h.server.last_code(address).expect("a code");
    server.verify_code(&sent.session, &code, None).await
}

/// Logs in with `key`, which has an account.
async fn log_in_with_key(h: &FakeHarness, key: &FakeKey) -> Result<LoginResult> {
    let server = h.server.api(None);
    let challenge = server.key_challenge(None).await?;
    let login = KeyLogin {
        public_key: key.public_key(),
        user_id: None,
        signature: key.sign_login(&challenge.challenge).await,
        login_only: true,
        answer: None,
        invite_code: None,
    };
    server.verify_key(&login).await
}

/// The device of a login, and the server as this device asks it.
async fn enter(h: &FakeHarness, result: &LoginResult) -> FakeServerApi {
    let device = h.server.matrix().client();
    let session = device.login_with_token(&result.login_token, &result.device_id);
    h.server.api(Some(&session.await.expect("a login").access_token))
}

#[test]
fn invite_codes_let_new_accounts_in() {
    block_on(async {
        let h = FakeHarness::new();
        h.server.set_info(|info| info.invite_code_required = true);
        h.server.add_invite_code("WELCOME", 1);
        let first = h.new_address(LoginMethod::Email);
        let refused = log_in_by_mail(&h, &first, None).await;
        assert_eq!(refusal(refused).1, USIR_AUTH_INVITE_CODE_REQUIRED);
        assert!(log_in_by_mail(&h, &first, Some("WELCOME")).await.unwrap().new_account);

        let second = h.new_address(LoginMethod::Email);
        let refused = log_in_by_mail(&h, &second, Some("WELCOME")).await;
        assert_eq!(refusal(refused).1, USIR_AUTH_INVITE_CODE_INVALID);
        // An account that is there needs none.
        assert!(!log_in_by_mail(&h, &first, None).await.unwrap().new_account);
    });
}

#[test]
fn a_method_can_be_off() {
    block_on(async {
        let h = FakeHarness::new();
        h.server.set_info(|info| {
            info.sign_up_methods = vec![LoginMethod::Email];
            info.login_methods = vec![LoginMethod::Email, LoginMethod::Key];
        });
        let server = h.server.api(None);
        let off = server.challenge(LoginMethod::Phone).await;
        assert_eq!(refusal(off).1, USIR_AUTH_METHOD_DISABLED);

        // A key logs in, and signs nobody up.
        let known = h.key();
        h.server.add_key_account(&[known.public_key()]);
        log_in_with_key(&h, &known).await.unwrap();
        let new = h.key();
        let challenge = server.key_challenge(None).await.unwrap();
        let login = KeyLogin {
            public_key: new.public_key(),
            user_id: None,
            signature: new.sign_login(&challenge.challenge).await,
            login_only: false,
            answer: None,
            invite_code: None,
        };
        assert_eq!(refusal(server.verify_key(&login).await).1, USIR_AUTH_METHOD_DISABLED);
    });
}

#[test]
fn puzzles_become_harder() {
    block_on(async {
        let h = FakeHarness::new();
        let server = h.server.api(None);
        let easy = solve(&server.challenge(LoginMethod::Email).await.unwrap());
        h.server.set_difficulty(6);
        let address = h.new_address(LoginMethod::Email);
        let refused = server.send_code(&address, &easy, None).await;
        assert_eq!(refusal(refused).1, USIR_AUTH_CHALLENGE_INVALID);

        let hard = server.challenge(LoginMethod::Email).await.unwrap();
        let mut numbers = (0u8..).map(|number| vec![number]);
        let wrong = ChallengeAnswer {
            challenge_id: hard.challenge_id.clone(),
            solution: numbers.find(|solution| !solves(&hard, solution)).unwrap(),
        };
        let refused = server.send_code(&address, &wrong, None).await;
        assert_eq!(refusal(refused).1, USIR_AUTH_CHALLENGE_INVALID);
        // The next one, even if this was solved in the end.
        let refused = server.send_code(&address, &solve(&hard), None).await;
        assert_eq!(refusal(refused).1, USIR_AUTH_CHALLENGE_INVALID);
        let next = solve(&server.challenge(LoginMethod::Email).await.unwrap());
        server.send_code(&address, &next, None).await.unwrap();
    });
}

/// The server looks at the answer to the puzzle after it has used the
/// signature up.
#[test]
fn a_wrong_answer_uses_the_signature_up() {
    block_on(async {
        let h = FakeHarness::new();
        let server = h.server.api(None);
        let key = h.key();
        let challenge = server.key_challenge(None).await.unwrap();
        let mut login = KeyLogin {
            public_key: key.public_key(),
            user_id: None,
            signature: key.sign_login(&challenge.challenge).await,
            login_only: false,
            answer: Some(solve(&server.challenge(LoginMethod::Email).await.unwrap())),
            invite_code: None,
        };
        let refused = server.verify_key(&login).await;
        assert_eq!(refusal(refused).1, USIR_AUTH_CHALLENGE_INVALID);

        login.answer = Some(solve(&server.challenge(LoginMethod::Key).await.unwrap()));
        let refused = server.verify_key(&login).await;
        assert_eq!(refusal(refused).1, USIR_AUTH_KEY_SIGNATURE_INVALID);
        let challenge = server.key_challenge(None).await.unwrap();
        login.signature = key.sign_login(&challenge.challenge).await;
        // The answer was not looked at the second time.
        server.verify_key(&login).await.unwrap();
    });
}

#[test]
fn the_network_loses_requests_and_answers() {
    block_on(async {
        let h = FakeHarness::new();
        let server = h.server.api(None);
        h.server.set_reachable(false);
        let lost = server.server_info().await.unwrap_err();
        assert_eq!(lost.kind, ErrorKind::Network);
        assert_eq!(server.server_time(), None);
        h.server.set_reachable(true);

        h.server.set_deliveries_fail(true);
        let address = h.new_address(LoginMethod::Email);
        let refused = log_in_by_mail(&h, &address, None).await;
        assert_eq!(refusal(refused).1, USIR_AUTH_DELIVERY_FAILED);
        // That one does not count: the next goes out at once.
        h.server.set_deliveries_fail(false);
        let answer = solve(&server.challenge(LoginMethod::Email).await.unwrap());
        let sent = server.send_code(&address, &answer, None).await.unwrap();

        // The account is there, although nobody has heard of it.
        let code = h.server.last_code(&address).unwrap();
        h.server.lose_next_answer();
        let lost = server.verify_code(&sent.session, &code, None).await.unwrap_err();
        assert_eq!(lost.kind, ErrorKind::Network);
        let late = server.verify_code(&sent.session, &code, None).await;
        assert_eq!(refusal(late).1, USIR_AUTH_CODE_EXPIRED);
        let result = log_in_by_mail(&h, &address, None).await.unwrap();
        assert!(!result.new_account && !result.takeover_required);
    });
}

#[test]
fn servers_are_found_by_their_names() {
    block_on(async {
        let h = FakeHarness::new();
        let servers = FakeServers::new();
        let nobody = refusal(servers.find("fake.usir.test").await);
        assert_eq!(nobody.0, ErrorKind::Network);
        servers.add(&h.server);
        let found = servers.find(" Fake.USIR.test ").await.unwrap();
        assert_eq!(found.info.server_name, "fake.usir.test");
        let address = found.api.address().clone();
        assert_eq!(address.name, "fake.usir.test");
        servers.open(&address, None).server_info().await.unwrap();

        let no_name = refusal(servers.find("no name").await);
        assert_eq!(no_name.0, ErrorKind::InvalidInput);
        servers.add_other("matrix.example");
        let other = refusal(servers.find("matrix.example").await);
        assert_eq!(other, (ErrorKind::Unsupported, codes::SERVER_UNSUPPORTED.to_owned()));
        servers.add_at("alias.example", &h.server);
        let alias = refusal(servers.find("alias.example").await);
        assert_eq!(alias, (ErrorKind::Conflict, codes::SERVER_MISMATCH.to_owned()));

        let gone = ServerAddress {
            name: "gone.example".to_owned(),
            url: "https://gone.example".to_owned(),
        };
        let gone = refusal(servers.open(&gone, None).server_info().await);
        assert_eq!(gone.0, ErrorKind::Network);
    });
}

/// The fake key identity signs what the fake server takes.
#[test]
fn a_fake_key_identity_logs_in() {
    block_on(async {
        let h = FakeHarness::new();
        let device = Arc::new(h.server.matrix().client());
        let rng = Arc::new(SeededRng::new(1));
        let identity = FakeIdentity::new(&FakeIdentityNetwork::new(), device.clone(), h.clock.clone(), rng);
        let made = identity.create_key_identity("fake.usir.test", MnemonicLanguage::ChineseSimplified);
        let own = made.await.unwrap().identity;
        let server = h.server.api(None);
        let challenge = server.key_challenge(None).await.unwrap();
        let login = KeyLogin {
            public_key: own.current_key.clone(),
            user_id: None,
            signature: identity.sign_key_login(&challenge.challenge).await.unwrap(),
            login_only: false,
            answer: Some(solve(&server.challenge(LoginMethod::Key).await.unwrap())),
            invite_code: None,
        };
        let result = server.verify_key(&login).await.unwrap();
        assert_eq!((&result.user_id, result.new_account), (&own.user_id, true));
        device
            .login_with_token(&result.login_token, &result.device_id)
            .await
            .unwrap();

        let scope = ReauthScope::Deactivate;
        let started = server
            .start_signed_reauth(&scope, &own.user_id, ReauthSigner::Key)
            .await
            .unwrap();
        let purpose = scope.purpose().unwrap();
        let proof = ReauthProof::Key {
            reauth_id: started.reauth_id,
            signature: identity.sign_key_reauth(&started.reauth_id, purpose).await.unwrap(),
        };
        assert_eq!(server.verify_reauth(&proof).await.unwrap().user_id, own.user_id);
    });
}

#[test]
fn a_key_that_was_replaced_before() {
    block_on(async {
        let h = FakeHarness::new();
        let keys = [h.key(), h.key(), h.key()];
        let user = h.server.add_key_account(&keys.each_ref().map(FakeKey::public_key));
        assert_eq!(user, keys[0].user);
        for old in &keys[..2] {
            let refused = log_in_with_key(&h, old).await;
            assert_eq!(refusal(refused).1, USIR_AUTH_KEY_SUPERSEDED);
        }
        let result = log_in_with_key(&h, &keys[2]).await.unwrap();
        assert_eq!(result.user_id, user);
        assert!(!result.takeover_required);
    });
}

/// A new phone that is not heard of for ten minutes is logged out, and the
/// account stays where it was.
#[test]
fn takeovers_end_in_silence() {
    block_on(async {
        let h = FakeHarness::new();
        let key = h.key();
        h.server.add_key_account(&[key.public_key()]);
        let old = enter(&h, &log_in_with_key(&h, &key).await.unwrap()).await;
        let new = enter(&h, &log_in_with_key(&h, &key).await.unwrap()).await;
        let nine_minutes = Duration::from_secs(540);
        h.clock.advance(nine_minutes);
        assert_eq!(old.takeover().await.unwrap().unwrap().valid_for, MINUTE);
        assert_eq!(new.keep_takeover().await.unwrap().valid_for, TEN_MINUTES);
        h.clock.advance(nine_minutes);
        assert_eq!(new.takeover().await.unwrap().unwrap().valid_for, MINUTE);
        h.clock.advance(MINUTE);
        assert_eq!(refusal(new.takeover().await).0, ErrorKind::Unauthorized);
        assert_eq!(old.takeover().await.unwrap(), None);
    });
}

#[test]
fn the_owner_of_a_community_stays() {
    block_on(async {
        let h = FakeHarness::new();
        let key = h.key();
        let user = h.server.add_key_account(&[key.public_key()]);
        h.server.set_owned_communities(&user, 2);
        let server = h.server.api(None);
        let started = server.start_signed_reauth(&ReauthScope::Deactivate, &user, ReauthSigner::Key);
        let reauth_id = started.await.unwrap().reauth_id;
        let proof = ReauthProof::Key {
            reauth_id,
            signature: key.sign_reauth(&reauth_id, ReauthPurpose::Deactivate).await,
        };
        let credential = server.verify_reauth(&proof).await.unwrap().credential;
        let refused = server.deactivate(&credential).await.unwrap_err();
        assert_eq!(refused.code, USIR_AUTH_OWNS_COMMUNITIES);
        assert_eq!(refused.params.and_then(|params| params.count), Some(2));
        // The credential counts until the account is gone.
        h.server.set_owned_communities(&user, 0);
        server.deactivate(&credential).await.unwrap();
        assert_eq!(refusal(log_in_with_key(&h, &key).await).1, "M_USER_DEACTIVATED");
    });
}

#[test]
fn the_relay_has_a_limit() {
    block_on(async {
        let h = FakeHarness::new();
        let key = h.key();
        h.server.add_key_account(&[key.public_key()]);
        let account = enter(&h, &log_in_with_key(&h, &key).await.unwrap()).await;
        h.server.set_relay_used_up(true);
        h.clock.advance(Duration::from_secs(3600));
        let refused = account.relay_credentials().await.unwrap_err();
        assert_eq!(refused.code, USIR_RELAY_QUOTA_EXCEEDED);
        // Until midnight on the server, which was when the clock started.
        assert_eq!(refused.retry_after_ms, Some(23 * 3600 * 1000));
        h.server.set_relay_used_up(false);
        account.relay_credentials().await.unwrap();
        h.server.set_info(|info| info.relay_available = false);
        assert_eq!(refusal(account.relay_credentials().await).1, USIR_RELAY_UNAVAILABLE);
    });
}
