// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use futures::{FutureExt as _, StreamExt as _, TryStreamExt as _, stream};
use serde_json::{Value, json};
use usir_types::error::codes::M_NOT_FOUND;
use usir_types::identity::{IdentityProvider as _, IdentityPublicKey, MnemonicLanguage, ReauthPurpose};
use usir_types::matrix::{CreateRoom, Device, KeyRule, RoomEvent, Session, StateEvent, TimelineGap};
use usir_types::media::{InCommunity, MediaDeclaration, MediaUri, MediaUse};
use usir_types::server_api::{
    CommunityCard, CommunityPreview, DirectoryCategory, DirectoryQuery, ListingRefusal, ListingState, NewCommunity,
    NewReport, OperatorKind, Removal, ReportOperator, ReportTarget,
};
use usir_types::{Clock as _, CommunityRef, JoinMode, MatrixGateway as _, ReportReason, RoomId};

use super::conformance::{ServerHarness, TestKey, TokenNonce};
use super::*;
use crate::block_on;
use crate::clock::ManualClock;
use crate::identity::{FakeIdentity, FakeIdentityNetwork};
use crate::matrix::{FILES_WAIT, FakeMatrixClient, LARGEST_FILE};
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

    /// What replaces this key by `next`, signed at `ts`.
    fn proof(&self, next: &Self, ts: i64) -> Value {
        let rotation = json!({
            "v": 1,
            "ctx": "usir:key-rotation:v1",
            "prev_key": self.key,
            "new_key": next.key,
            "ts": ts,
        });
        let proof = json!({
            "v": 1,
            "ctx": "usir:key-rotation-proof:v1",
            "server_name": "fake.usir.test",
            "rotation": identity::signed(&self.key, rotation),
            "ts": ts,
        });
        identity::signed(&next.key, proof)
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
        let now = self.server.matrix.clock().now().as_millis();
        let proof = self.proof(&next, now);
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

    async fn device(&self) -> Device {
        Device::new(Arc::new(self.server.matrix.client()))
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

    async fn community_elsewhere(&self, name: &str) -> CommunityRef {
        let community = community_on("elsewhere.usir.test", "!there");
        self.server
            .add_community_elsewhere(&community, Some(small(name, JoinMode::Open)));
        community
    }

    async fn pass(&self, duration: Duration) {
        self.clock.advance(duration);
    }
}

fn community_on(server_name: &str, space: &str) -> CommunityRef {
    CommunityRef {
        server_name: server_name.to_owned(),
        space_id: RoomId::new(space),
    }
}

/// What a community called `name` with one member shows.
fn small(name: &str, join_mode: JoinMode) -> CommunityPreview {
    CommunityPreview {
        name: name.to_owned(),
        avatar: None,
        member_count: 1,
        max_members: Some(5000),
        join_mode,
        join_question: None,
        dissolves: None,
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
fn nobody_comes_into_a_community_that_is_being_closed_unless_invited() {
    block_on(async {
        let h = FakeHarness::new();
        let matrix = h.server.matrix();
        let owner = matrix.logged_in_client("owner").await;
        let (stranger, guest) = (
            matrix.logged_in_client("stranger").await,
            matrix.logged_in_client("guest").await,
        );
        let api = |client: &FakeMatrixClient| h.server.api(Some(&client.session().unwrap().access_token));
        let new = NewCommunity {
            name: "Book club".to_owned(),
            description: None,
            avatar: None,
            join_mode: JoinMode::Open,
            retention_days: None,
        };
        let community = api(&owner).create_community(&new, "request").await.unwrap();
        let listing = json!({ "v": 1, "listed": true, "category": "learning", "tags": [], "lang": "en" });
        let listing = StateEvent::new("org.usir.community.listing", listing);
        owner.send_state(&community.space_id, listing).await.unwrap();
        let shown = async || {
            let preview = api(&stranger).preview_community(&community).await.unwrap();
            let found = api(&stranger)
                .search_directory(&DirectoryQuery::default())
                .await
                .unwrap();
            (preview.join_mode, preview.dissolves, found.items.len())
        };
        assert_eq!(shown().await, (JoinMode::Open, None, 1));

        let guest_id = guest.session().unwrap().user_id;
        owner.invite(&community.space_id, &guest_id).await.unwrap();
        let dissolves = h.clock.now().saturating_add(7 * 24 * 60 * MINUTE);
        h.server.close_community(&community.space_id, Some(dissolves)).unwrap();
        assert_eq!(shown().await, (JoinMode::Open, Some(dissolves), 0));
        let refused = stranger.join_via(&community.space_id, &[]).await;
        assert_eq!(refusal(refused).0, ErrorKind::Forbidden);
        guest.join_via(&community.space_id, &[]).await.unwrap();

        h.server.close_community(&community.space_id, None).unwrap();
        assert_eq!(shown().await, (JoinMode::Open, None, 1));
        stranger.join_via(&community.space_id, &[]).await.unwrap();
        let elsewhere = community_on("elsewhere.usir.test", "!there");
        let refused = h.server.close_community(&elsewhere.space_id, None);
        assert_eq!(refusal(refused).0, ErrorKind::NotFound);
    });
}

#[test]
fn a_dissolved_community_stays_dissolved_once_its_rooms_are_deleted() {
    block_on(async {
        let h = FakeHarness::new();
        let (_, owner) = somebody(&h).await;
        let community = owner.create_community(&open_community("a"), "1").await.unwrap();
        h.server.matrix().delete_room(&community.space_id).unwrap();
        let refused = owner.preview_community(&community).await;
        assert_eq!(refusal(refused).1, USIR_COMMUNITY_DISSOLVED);
    });
}

#[test]
fn the_owner_of_a_community_that_is_being_closed_learns_why() {
    block_on(async {
        let h = FakeHarness::new();
        let ((_, owner), (_, other)) = (somebody(&h).await, somebody(&h).await);
        let space = owner
            .create_community(&open_community("a"), "1")
            .await
            .unwrap()
            .space_id;
        let since = h.clock.now();
        let close = |days: u32| {
            h.server
                .close_community(&space, Some(since.saturating_add(days * 24 * 60 * MINUTE)))
        };
        close(7).unwrap();
        let bare = Closing {
            since,
            reason: None,
            message: None,
        };
        assert_eq!(owner.closing(&space).await, Ok(Some(bare.clone())));

        h.server
            .tell_owner(&space, Some(ReportReason::Scam), Some("words of the operator"));
        // Another time to dissolve it takes none of that back.
        h.clock.advance(MINUTE);
        close(14).unwrap();
        let told = Closing {
            reason: Some(ReportReason::Scam),
            message: Some("words of the operator".to_owned()),
            ..bare
        };
        assert_eq!(owner.closing(&space).await, Ok(Some(told)));
        assert_eq!(other.closing(&space).await, Ok(None));

        h.server.close_community(&space, None).unwrap();
        assert_eq!(owner.closing(&space).await, Ok(None));
    });
}

#[test]
fn whoever_sent_a_message_learns_why_the_operator_deleted_it() {
    block_on(async {
        let h = FakeHarness::new();
        let client = h.server.matrix().logged_in_client("sender").await;
        let sender = h.server.api(Some(&client.session().unwrap().access_token));
        let (_, other) = somebody(&h).await;
        let new = CreateRoom {
            encrypted: false,
            ..Default::default()
        };
        let room = client.create_room(new).await.unwrap();
        client.set_key_rule(&room, KeyRule::Unencrypted).await.unwrap();
        let send = async |body: &str| {
            let content = json!({ "msgtype": "m.text", "body": body });
            client.send_message(&room, "m.room.message", content).await.unwrap()
        };
        let (one, two) = (send("one").await, send("two").await);
        assert_eq!(sender.deletion(&room, &one).await, Ok(None));

        let at = h.clock.now();
        let words = Some("words of the operator");
        h.server
            .delete_message(&room, &one, Some(ReportReason::Scam), words)
            .unwrap();
        let told = Deletion {
            at,
            reason: Some(ReportReason::Scam),
            message: words.map(str::to_owned),
        };
        assert_eq!(sender.deletion(&room, &one).await, Ok(Some(told.clone())));
        assert_eq!(sender.deletion(&room, &two).await, Ok(None));
        assert_eq!(other.deletion(&room, &one).await, Ok(None));

        // Again, it changes what they are told, and nothing else.
        let deletions = async || {
            let all = TimelineGap::whole_timeline();
            let page = client.fill_gap(&room, &all, 100).await.unwrap();
            let is_deletion = |event: &&RoomEvent| event.event_type == "m.room.redaction";
            page.events.iter().filter(is_deletion).count()
        };
        assert_eq!(deletions().await, 1);
        h.clock.advance(MINUTE);
        h.server.delete_message(&room, &one, None, None).unwrap();
        let bare = Deletion {
            reason: None,
            message: None,
            ..told
        };
        assert_eq!(sender.deletion(&room, &one).await, Ok(Some(bare)));
        assert_eq!(deletions().await, 1);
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

/// The checks of a proof go in the order of `identity.md` ("持有证明"): one
/// that starts at a replaced key is a conflict however old it is, so a phone
/// that hears of the time knows that its key was not replaced.
#[test]
fn a_replaced_key_is_a_conflict_before_the_time_counts() {
    block_on(async {
        let h = FakeHarness::new();
        let (first, second, third) = (h.key(), h.key(), h.key());
        let user = h.server.add_key_account(&[first.public_key()]);
        let device = h.server.matrix.logged_in_client(user.localpart().unwrap()).await;
        let server = h.server.api(Some(&device.session().unwrap().access_token));
        let refused = async |proof: &Value| refusal(server.rotate_key(proof).await).1;
        let now = || h.clock.now().as_millis();
        let eleven_minutes = 11 * 60 * 1000;

        for ts in [now() - eleven_minutes, now() + eleven_minutes] {
            let proof = first.proof(&second, ts);
            assert_eq!(refused(&proof).await, USIR_AUTH_KEY_ROTATION_INVALID, "{ts}");
        }
        let mut forged = first.proof(&second, now());
        forged["rotation"] = second.proof(&first, now())["rotation"].clone();
        assert_eq!(refused(&forged).await, USIR_AUTH_KEY_ROTATION_INVALID);
        let proof = first.proof(&second, now());
        server.rotate_key(&proof).await.unwrap();
        h.clock.advance(Duration::from_millis(eleven_minutes as u64));
        for late in [proof, first.proof(&third, now() - eleven_minutes)] {
            assert_eq!(refused(&late).await, USIR_AUTH_KEY_ROTATION_CONFLICT);
        }
        // A key that an account has had does not come back.
        let back = second.proof(&first, now());
        assert_eq!(refused(&back).await, USIR_AUTH_KEY_ROTATION_INVALID);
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

/// The server looks at all that a new account needs before it uses the
/// signature up.
#[test]
fn a_refused_new_key_can_use_its_signature_again() {
    block_on(async {
        let h = FakeHarness::new();
        let server = h.server.api(None);
        h.server.set_info(|info| info.invite_code_required = true);
        h.server.add_invite_code("friends", 1);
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
        assert_eq!(refusal(refused).1, USIR_AUTH_INVITE_CODE_REQUIRED);
        login.invite_code = Some("friends".to_owned());
        let refused = server.verify_key(&login).await;
        assert_eq!(refusal(refused).1, USIR_AUTH_CHALLENGE_INVALID);
        login.answer = Some(solve(&server.challenge(LoginMethod::Key).await.unwrap()));
        assert!(server.verify_key(&login).await.unwrap().new_account);
        // Now it is.
        let refused = server.verify_key(&login).await;
        assert_eq!(refusal(refused).1, USIR_AUTH_KEY_SIGNATURE_INVALID);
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

/// Whoever deletes their own account may use the address for a new one.
#[test]
fn a_stopped_account_keeps_what_it_logged_in_with() {
    block_on(async {
        let h = FakeHarness::new();
        let address = h.new_address(LoginMethod::Email);
        let granted = log_in_by_mail(&h, &address, None).await.unwrap();
        let account = enter(&h, &granted).await;
        h.server.stop_account(&granted.user_id);
        assert_eq!(refusal(account.takeover().await).0, ErrorKind::Unauthorized);
        assert_eq!(
            refusal(log_in_by_mail(&h, &address, None).await).1,
            "M_USER_DEACTIVATED"
        );

        let key = h.key();
        let user = h.server.add_key_account(&[key.public_key()]);
        h.server.stop_account(&user);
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

fn open_community(name: &str) -> NewCommunity {
    NewCommunity {
        name: name.to_owned(),
        description: None,
        avatar: None,
        join_mode: JoinMode::Open,
        retention_days: None,
    }
}

/// Somebody with a new address, logged in.
async fn somebody(h: &FakeHarness) -> (UserId, FakeServerApi) {
    let address = h.new_address(LoginMethod::Email);
    let result = log_in_by_mail(h, &address, None).await.unwrap();
    let client = h.server.matrix().client();
    let session = client.login_with_token(&result.login_token, &result.device_id);
    let session = session.await.unwrap();
    (result.user_id, h.server.api(Some(&session.access_token)))
}

#[test]
fn a_suspended_account_learns_why_and_starts_nothing() {
    block_on(async {
        let h = FakeHarness::new();
        let (user, server) = somebody(&h).await;
        let (_, other) = somebody(&h).await;
        let community = server.create_community(&open_community("a"), "1").await.unwrap();
        let said = Suspension {
            since: h.clock.now(),
            appeal_until: h.clock.now().saturating_add(Duration::from_secs(30 * 24 * 3600)),
            reason: Some(ReportReason::Spam),
            message: Some("words of the operator".to_owned()),
        };
        h.server.set_suspension(&user, Some(said.clone()));
        assert_eq!(server.standing().await.unwrap().suspension, Some(said));
        assert_eq!(other.standing().await.unwrap().suspension, None);

        let suspended = (ErrorKind::Forbidden, M_USER_SUSPENDED.to_owned());
        let refused = server.create_community(&open_community("a"), "2").await;
        assert_eq!(refusal(refused), suspended);
        let report = report_of(&community);
        let refused = server.report_operators(&report.target, true).await;
        assert_eq!(refusal(refused), suspended);
        assert_eq!(refusal(server.submit_report(&report).await), suspended);
        assert_eq!(refusal(server.relay_credentials().await), suspended);
        other.submit_report(&report).await.unwrap();
        // The answer that was lost before still comes, and what is about the
        // login goes on.
        assert_eq!(server.create_community(&open_community("a"), "1").await, Ok(community));
        assert_eq!(server.takeover().await, Ok(None));
        server.set_login_guard("eight words", None).await.unwrap();

        h.server.set_suspension(&user, None);
        assert_eq!(server.standing().await.unwrap().suspension, None);
        server.submit_report(&report).await.unwrap();
        server.create_community(&open_community("a"), "2").await.unwrap();
    });
}

#[test]
fn an_account_owns_and_joins_only_so_many_communities() {
    block_on(async {
        let h = FakeHarness::new();
        h.server.set_info(|info| {
            info.limits.owned_communities = Some(2);
            info.limits.joined_communities = Some(3);
        });
        let (user, server) = somebody(&h).await;
        let mut created = Vec::new();
        for request in ["1", "2"] {
            created.push(server.create_community(&open_community("a"), request).await.unwrap());
        }
        let full = |refused: Result<CommunityRef>, limit: &str, max: i64| {
            let refused = refused.unwrap_err();
            assert_eq!(refused.code, USIR_COMMUNITY_LIMIT_EXCEEDED);
            let params = refused.params.unwrap();
            assert_eq!((params.limit.as_deref(), params.max), (Some(limit), Some(max)));
        };
        full(
            server.create_community(&open_community("a"), "3").await,
            "owned_communities",
            2,
        );
        // The answer that was lost still comes.
        let again = server.create_community(&open_community("a"), "2").await.unwrap();
        assert_eq!(again, created[1]);

        let (_, other) = somebody(&h).await;
        for request in ["1", "2"] {
            let community = other.create_community(&open_community("b"), request).await.unwrap();
            h.server.matrix().force_join(&community.space_id, &user).unwrap();
        }
        h.server.set_info(|info| info.limits.owned_communities = Some(9));
        full(
            server.create_community(&open_community("a"), "3").await,
            "joined_communities",
            3,
        );
    });
}

#[test]
fn an_answer_to_a_creation_can_be_lost() {
    block_on(async {
        let h = FakeHarness::new();
        let (user, server) = somebody(&h).await;
        h.server.lose_next_answer();
        let lost = server.create_community(&open_community("a"), "request").await;
        assert_eq!(refusal(lost).0, ErrorKind::Network);
        assert_eq!(h.server.matrix().communities_of(&user).len(), 1);
        server.create_community(&open_community("a"), "request").await.unwrap();
        assert_eq!(h.server.matrix().communities_of(&user).len(), 1);
    });
}

#[test]
fn a_server_does_not_deal_with_everybody() {
    block_on(async {
        let h = FakeHarness::new();
        let (_, server) = somebody(&h).await;
        let [good, bad, over] = ["!good", "!bad", "!over"].map(|space| community_on("b.usir.test", space));
        let shown = small("b", JoinMode::Approval);
        h.server.add_community_elsewhere(&good, Some(shown.clone()));
        h.server.add_community_elsewhere(&bad, Some(shown.clone()));
        h.server.add_community_elsewhere(&over, None);
        h.server.block_community(&bad.space_id);
        assert_eq!(server.preview_community(&good).await.unwrap(), shown);
        let refused = server.preview_community(&bad).await;
        assert_eq!(refusal(refused).1, USIR_GOVERNANCE_COMMUNITY_BLOCKED);
        let refused = server.preview_community(&over).await;
        assert_eq!(refusal(refused).1, USIR_COMMUNITY_DISSOLVED);

        h.server.block_server("b.usir.test");
        let refused = server.preview_community(&good).await;
        assert_eq!(refusal(refused).1, USIR_GOVERNANCE_SERVER_BLOCKED);
        let refused = server.server_reachability("b.usir.test").await;
        assert_eq!(refusal(refused).1, USIR_GOVERNANCE_SERVER_BLOCKED);
    });
}

#[test]
fn a_server_asks_others_once_a_minute() {
    block_on(async {
        let h = FakeHarness::new();
        let (_, server) = somebody(&h).await;
        let ask = async || server.server_reachability("b.usir.test").await.unwrap();
        assert!(!ask().await.reachable);
        h.server.set_server_answers("b.usir.test", true);
        h.clock.advance(Duration::from_secs(59));
        assert!(!ask().await.reachable, "it has not asked again yet");
        h.clock.advance(Duration::from_secs(1));
        let now = ask().await;
        assert_eq!((now.reachable, now.last_success_ago), (true, Some(Duration::ZERO)));
        assert_eq!(now.last_failure_ago, Some(MINUTE));

        let there = community_on("b.usir.test", "!space");
        assert_eq!(
            refusal(server.preview_community(&there).await).1,
            USIR_COMMUNITY_NOT_FOUND
        );
        h.server.set_server_answers("b.usir.test", false);
        let refused = server.preview_community(&there).await;
        assert_eq!(
            refusal(refused),
            (ErrorKind::Unavailable, USIR_COMMUNITY_REMOTE_UNREACHABLE.to_owned())
        );
    });
}

fn card(space: &str, name: &str, members: u32) -> CommunityCard {
    CommunityCard {
        community: community_on("b.usir.test", space),
        name: name.to_owned(),
        description: Some("Talks about books".to_owned()),
        avatar: None,
        category: "learning".to_owned(),
        tags: vec!["Reading".to_owned()],
        language: "zh-Hans".to_owned(),
        join_mode: JoinMode::Open,
        member_count: members,
        updated: Timestamp::from_millis(0),
    }
}

#[test]
fn the_directory_has_pages() {
    block_on(async {
        let h = FakeHarness::new();
        let (_, server) = somebody(&h).await;
        let directory = |cards: Vec<CommunityCard>| {
            Some(FakeDirectory {
                categories: vec![DirectoryCategory {
                    key: "games".to_owned(),
                    names: BTreeMap::new(),
                }],
                cards,
            })
        };
        let many: Vec<_> = (0..45u32)
            .map(|n| card(&format!("!space{n}"), "Book club", n))
            .collect();
        h.server.set_directory(directory(many));
        assert_eq!(server.directory_categories().await.unwrap()[0].key, "games");
        h.server.block_community(&RoomId::new("!space44"));
        let mut query = DirectoryQuery::default();
        let mut pages = Vec::new();
        loop {
            let page = server.search_directory(&query).await.unwrap();
            pages.push(page.items.len());
            query.cursor = page.next_cursor;
            if query.cursor.is_none() {
                break;
            }
        }
        assert_eq!(pages, [19, 20, 5], "the largest is blocked and left out");

        // Those whose name has the words come first.
        let named = card("!small", "Reading together", 1);
        h.server
            .set_directory(directory(vec![card("!large", "Book club", 90), named.clone()]));
        query.text = Some(" reading ".to_owned());
        let found = server.search_directory(&query).await.unwrap();
        assert_eq!(found.items.first(), Some(&named));
        assert_eq!(found.items.len(), 2);
        query.cursor = Some("made up".to_owned());
        assert_eq!(refusal(server.search_directory(&query).await).1, M_INVALID_PARAM);

        h.server.set_directory(None);
        let refused = server.directory_categories().await;
        assert_eq!(
            refusal(refused),
            (ErrorKind::Unavailable, USIR_DIRECTORY_UNAVAILABLE.to_owned())
        );
    });
}

#[test]
fn a_listing_stands_as_the_test_says() {
    block_on(async {
        let h = FakeHarness::new();
        let owner = h.server.matrix().logged_in_client("owner").await;
        let server = h.server.api(Some(&owner.session().unwrap().access_token));
        let created = server.create_community(&open_community("a"), "request").await;
        let space = created.unwrap().space_id;
        let state = async || server.listing_status(&space).await.map(|status| status.state);
        assert_eq!(state().await.unwrap(), ListingState::NotListed);

        let removed = ListingStatus {
            state: ListingState::Refused(ListingRefusal::Removed),
            since: Some(Timestamp::from_millis(1)),
            answered: Some(Timestamp::from_millis(2)),
            removal: Some(Removal {
                at: Timestamp::from_millis(1),
                reason: Some(ReportReason::Scam),
                message: Some("写给群主的话".to_owned()),
            }),
            directory: Some("directory.example.org".to_owned()),
        };
        h.server.set_listing_status(&space, Some(removed.clone()));
        assert_eq!(server.listing_status(&space).await.unwrap(), removed);
        h.server.set_listing_status(&space, None);

        let listing = json!({ "v": 1, "listed": true, "category": "games", "tags": [], "lang": "en" });
        let listing = StateEvent::new("org.usir.community.listing", listing);
        owner.send_state(&space, listing).await.unwrap();
        assert_eq!(state().await.unwrap(), ListingState::Taken);
        h.server.set_directory(None);
        let unanswered = server.listing_status(&space).await.unwrap();
        assert_eq!((unanswered.state, unanswered.answered), (ListingState::NoAnswer, None));

        h.server.set_info(|info| info.directory = false);
        assert_eq!(
            refusal(state().await),
            (ErrorKind::Unavailable, USIR_DIRECTORY_UNAVAILABLE.to_owned())
        );
    });
}

#[test]
fn files_come_in_pages_with_everybodys_usage() {
    block_on(async {
        let h = FakeHarness::new();
        let (owner, server) = somebody(&h).await;
        let (admin, of_the_admin) = somebody(&h).await;
        let community = server.create_community(&open_community("a"), "request").await.unwrap();
        let space = &community.space_id;
        for n in 0..101 {
            let user = if n == 0 { &admin } else { &owner };
            let file = file_of(user, &format!("{n:03}"), "files", 10, h.clock.now());
            h.server.add_file(space, file);
        }
        let first = server.community_media(&community, None).await.unwrap();
        let usage = [(&admin, 10), (&owner, 1000)];
        let mut members: Vec<_> = first
            .members
            .iter()
            .map(|member| (&member.user_id, member.used))
            .collect();
        members.sort_by_key(|(_, used)| *used);
        assert_eq!((first.files.len(), &members[..]), (100, &usage[..]));
        let second = server
            .community_media(&community, first.next_cursor.as_deref())
            .await
            .unwrap();
        assert_eq!(
            (second.files.len(), second.members.len(), second.next_cursor),
            (1, 2, None)
        );

        h.server.set_file_limits(2000, 1500);
        let taken = of_the_admin.media_usage(Some(&community)).await.unwrap();
        assert_eq!((taken.account.used, taken.account.limit), (10, 2000));
        let of_all = taken.community.unwrap();
        assert_eq!((of_all.used, of_all.limit), (1010, 1500));
        // Being in the community is not enough.
        h.server.matrix().force_join(space, &admin).unwrap();
        assert_eq!(
            refusal(of_the_admin.community_media(&community, None).await).1,
            M_FORBIDDEN
        );
    });
}

/// A file of `size` bytes in a channel of `community`, at a new address.
async fn new_file(device: &FakeMatrixClient, community: &CommunityRef, size: u64) -> MediaDeclaration {
    MediaDeclaration {
        uri: device.reserve_media().await.unwrap(),
        used_for: MediaUse::Community(community.clone(), InCommunity::Channel("files".to_owned())),
        size,
        media_type: None,
    }
}

async fn upload(device: &FakeMatrixClient, uri: &MediaUri, file: &[u8]) -> Result<()> {
    let bytes = stream::iter([Ok(file.to_vec())]).boxed();
    device.upload_media(uri, "image/png", file.len() as u64, bytes).await
}

async fn download(device: &FakeMatrixClient, uri: &MediaUri) -> Result<Vec<u8>> {
    let file = device.download_media(uri).await?;
    file.bytes.try_concat().await
}

#[test]
fn there_is_only_so_much_room_for_files() {
    block_on(async {
        let h = FakeHarness::new();
        let owner = h.server.matrix().logged_in_client("owner").await;
        let server = h.server.api(Some(&owner.session().unwrap().access_token));
        let community = server.create_community(&open_community("a"), "request").await.unwrap();
        h.server.set_file_limits(100, 60);
        let full = async |file: &MediaDeclaration| {
            let refused = server.declare_media(file).await.unwrap_err();
            assert_eq!(
                (refused.kind, refused.code.as_str()),
                (ErrorKind::Forbidden, USIR_MEDIA_QUOTA_EXCEEDED)
            );
            let params = refused.params.unwrap();
            (
                params.scope.unwrap(),
                params.limit_bytes.unwrap(),
                params.used_bytes.unwrap(),
            )
        };
        let first = new_file(&owner, &community, 41).await;
        server.declare_media(&first).await.unwrap();
        // What was declared before is not counted twice.
        server.declare_media(&first).await.unwrap();
        let too_much = new_file(&owner, &community, 20).await;
        assert_eq!(full(&too_much).await, ("community".to_owned(), 60, 41));
        let elsewhere = MediaDeclaration {
            used_for: MediaUse::DirectChat,
            size: 59,
            ..too_much
        };
        server.declare_media(&elsewhere).await.unwrap();
        let one_more = MediaDeclaration {
            used_for: MediaUse::DirectChat,
            ..new_file(&owner, &community, 1).await
        };
        assert_eq!(full(&one_more).await, ("account".to_owned(), 100, 100));

        // Everybody has room of their own, and so has every community.
        let member = h.server.matrix().logged_in_client("member").await;
        let of_the_member = h.server.api(Some(&member.session().unwrap().access_token));
        let other = of_the_member.create_community(&open_community("b"), "request").await;
        let other = other.unwrap();
        let sixty = new_file(&member, &other, 60).await;
        of_the_member.declare_media(&sixty).await.unwrap();
        for (server, community, used) in [(&server, &community, 41), (&of_the_member, &other, 60)] {
            let usage = server.media_usage(Some(community)).await.unwrap();
            assert_eq!(usage.community.unwrap().used, used);
        }

        // Three addresses wait by now.
        for _ in 3..19 {
            owner.reserve_media().await.unwrap();
        }
        member.reserve_media().await.unwrap();
        h.clock.advance(MINUTE);
        owner.reserve_media().await.unwrap();
        let wait = owner.reserve_media().await.unwrap_err();
        let a_day_since = (FILES_WAIT - MINUTE).as_millis() as u64;
        assert_eq!(
            (wait.kind, wait.code.as_str(), wait.retry_after_ms),
            (ErrorKind::RateLimited, M_LIMIT_EXCEEDED, Some(a_day_since))
        );
        h.clock.advance(FILES_WAIT - MINUTE);
        owner.reserve_media().await.unwrap();

        h.server.set_file_limits(LARGEST_FILE, LARGEST_FILE);
        let largest = MediaDeclaration {
            size: LARGEST_FILE,
            ..new_file(&owner, &community, 0).await
        };
        server.declare_media(&largest).await.unwrap();
        let too_large = MediaDeclaration {
            size: LARGEST_FILE + 1,
            ..new_file(&owner, &community, 0).await
        };
        assert_eq!(refusal(server.declare_media(&too_large).await).1, USIR_MEDIA_TOO_LARGE);
    });
}

#[test]
fn a_file_waits_a_day_for_its_message() {
    block_on(async {
        let h = FakeHarness::new();
        let owner = h.server.matrix().logged_in_client("owner").await;
        let server = h.server.api(Some(&owner.session().unwrap().access_token));
        let community = server.create_community(&open_community("a"), "request").await.unwrap();
        owner.sync_once(Duration::ZERO).await.unwrap();
        let used = async || {
            server
                .media_usage(Some(&community))
                .await
                .unwrap()
                .community
                .unwrap()
                .used
        };

        let picture = MediaDeclaration {
            used_for: MediaUse::Community(community.clone(), InCommunity::Picture),
            ..new_file(&owner, &community, 3).await
        };
        let shown = server.declare_media(&picture).await.unwrap();
        upload(&owner, &picture.uri, b"one").await.unwrap();
        let event = StateEvent::new("m.room.avatar", json!({ "url": picture.uri }));
        let event = owner.send_state(&community.space_id, event).await.unwrap();
        let shown_by = (&community.space_id, &event);
        server.confirm_media(&shown.id, Some(shown_by)).await.unwrap();

        let never_used = owner.reserve_media().await.unwrap();
        let sent = new_file(&owner, &community, 3).await;
        let claim = server.declare_media(&sent).await.unwrap();
        upload(&owner, &sent.uri, b"two").await.unwrap();
        let there = h.server.matrix().file_at(&sent.uri);
        assert_eq!(there, Some(("image/png".to_owned(), b"two".to_vec())));
        h.clock.advance(FILES_WAIT - MINUTE);
        assert_eq!(server.declare_media(&sent).await.unwrap().valid_for, MINUTE);
        assert_eq!(
            (download(&owner, &sent.uri).await.unwrap(), used().await),
            (b"two".to_vec(), 6)
        );

        h.clock.advance(MINUTE);
        let late = server.confirm_media(&claim.id, Some(shown_by)).await;
        assert_eq!(
            refusal(late),
            (ErrorKind::NotFound, USIR_MEDIA_CLAIM_EXPIRED.to_owned())
        );
        assert_eq!(refusal(server.declare_media(&sent).await).1, USIR_MEDIA_ADDRESS_INVALID);
        assert_eq!(
            refusal(server.release_media(&claim.id).await).1,
            USIR_MEDIA_CLAIM_NOT_FOUND
        );
        assert_eq!(refusal(download(&owner, &sent.uri).await).0, ErrorKind::NotFound);
        assert_eq!(h.server.matrix().file_at(&sent.uri), None);
        // Nobody can use an address that has waited for so long either.
        let nothing = refusal(upload(&owner, &never_used, b"three").await);
        assert_eq!(nothing, (ErrorKind::NotFound, M_NOT_FOUND.to_owned()));
        assert_eq!(
            (download(&owner, &picture.uri).await.unwrap(), used().await),
            (b"one".to_vec(), 3)
        );
    });
}

#[test]
fn a_server_takes_only_files_it_has_heard_of() {
    block_on(async {
        let h = FakeHarness::new();
        let member = h.server.matrix().logged_in_client("member").await;
        let of_the_member = h.server.api(Some(&member.session().unwrap().access_token));
        let undeclared = member.reserve_media().await.unwrap();
        let refused = refusal(upload(&member, &undeclared, b"photo").await);
        assert_eq!(refused, (ErrorKind::InvalidInput, "M_TOO_LARGE".to_owned()));

        // What is on another server only that one takes.
        let elsewhere = MediaUri::parse("mxc://elsewhere.usir.test/photo").unwrap();
        assert_eq!(refusal(download(&member, &elsewhere).await).0, ErrorKind::NotFound);
        h.server.matrix().put_file(&elsewhere, b"photo");
        assert_eq!(download(&member, &elsewhere).await.unwrap(), b"photo");
        assert_eq!(
            refusal(upload(&member, &elsewhere, b"photo").await).0,
            ErrorKind::NotFound
        );

        // The owner of a community can end what its members put there, and
        // while it is being closed nobody puts up a new picture of theirs.
        let (owner, server) = somebody(&h).await;
        let community = server.create_community(&open_community("a"), "request").await.unwrap();
        let space = &community.space_id;
        h.server
            .matrix()
            .force_join(space, &member.session().unwrap().user_id)
            .unwrap();
        let of_the_owner = file_of(&owner, "of-the-owner", "files", 10, h.clock.now());
        h.server.add_file(space, of_the_owner);
        let picture = MediaDeclaration {
            used_for: MediaUse::Community(community.clone(), InCommunity::MemberPicture),
            ..new_file(&member, &community, 5).await
        };
        let claim = of_the_member.declare_media(&picture).await.unwrap();
        let not_theirs = of_the_member.release_media("of-the-owner").await;
        assert_eq!(refusal(not_theirs).1, USIR_MEDIA_CLAIM_NOT_FOUND);
        server.release_media(&claim.id).await.unwrap();
        assert_eq!(
            refusal(of_the_member.release_media(&claim.id).await).1,
            USIR_MEDIA_CLAIM_NOT_FOUND
        );
        h.server.close_community(space, Some(h.clock.now())).unwrap();
        let picture = MediaDeclaration {
            uri: member.reserve_media().await.unwrap(),
            ..picture
        };
        let too_late = of_the_member.declare_media(&picture).await;
        assert_eq!(
            refusal(too_late),
            (ErrorKind::Forbidden, USIR_MEDIA_NOT_ALLOWED.to_owned())
        );
    });
}

/// So many bytes, of which no two pieces are the same.
fn made_of(length: usize) -> Vec<u8> {
    (0..length).map(|number| (number * number % 251) as u8).collect()
}

#[test]
fn the_network_loses_files() {
    block_on(async {
        let h = FakeHarness::new();
        let owner = h.server.matrix().logged_in_client("owner").await;
        let server = h.server.api(Some(&owner.session().unwrap().access_token));
        let community = server.create_community(&open_community("a"), "request").await.unwrap();
        let lost = |result: Result<()>| assert_eq!(refusal(result).0, ErrorKind::Network);
        h.server.set_reachable(false);
        lost(owner.reserve_media().await.map(drop));
        h.server.set_reachable(true);

        let bytes = made_of(30_000);
        let file = new_file(&owner, &community, 30_000).await;
        server.declare_media(&file).await.unwrap();
        // The way breaks when half of the file is there.
        let halves: Vec<_> = bytes.chunks(15_000).map(<[u8]>::to_vec).enumerate().collect();
        let network = h.server.clone();
        let breaks = stream::iter(halves).map(move |(number, half)| {
            network.set_reachable(number == 0);
            Ok(half)
        });
        lost(owner.upload_media(&file.uri, "image/png", 30_000, breaks.boxed()).await);
        h.server.set_reachable(true);
        assert_eq!(refusal(download(&owner, &file.uri).await).1, "M_NOT_YET_UPLOADED");
        // All of it is there, although nobody has heard of that.
        h.server.lose_next_answer();
        lost(upload(&owner, &file.uri, &bytes).await);
        let again = refusal(upload(&owner, &file.uri, &bytes).await);
        assert_eq!(again.1, "M_CANNOT_OVERWRITE_MEDIA");

        let mut there = owner.download_media(&file.uri).await.unwrap();
        assert_eq!(there.size, Some(30_000));
        let first = there.bytes.try_next().await.unwrap().unwrap();
        assert_eq!(first, bytes[..FakeMatrix::PIECE]);
        h.server.set_reachable(false);
        lost(there.bytes.try_next().await.map(drop));
        lost(download(&owner, &file.uri).await.map(drop));
        h.server.set_reachable(true);
        assert_eq!(download(&owner, &file.uri).await.unwrap(), bytes);
    });
}

#[test]
fn a_file_that_does_not_come_can_be_played() {
    block_on(async {
        let h = FakeHarness::new();
        let matrix = h.server.matrix();
        let member = matrix.logged_in_client("member").await;
        let uri = MediaUri::parse("mxc://elsewhere.usir.test/photo").unwrap();
        let bytes = made_of(30_000);
        matrix.put_file(&uri, &bytes);

        // It stops, and goes on when the test wants it.
        matrix.stop_files_after(Some(0));
        let mut waits = Box::pin(member.download_media(&uri));
        assert!((&mut waits).now_or_never().is_none());
        matrix.stop_files_after(Some(1));
        let mut there = waits.await.unwrap().bytes;
        assert_eq!(there.next().await.unwrap().unwrap().len(), FakeMatrix::PIECE);
        assert!(there.next().now_or_never().is_none());
        matrix.stop_files_after(Some(2));
        assert_eq!(there.next().await.unwrap().unwrap().len(), FakeMatrix::PIECE);
        assert!(there.next().now_or_never().is_none());
        matrix.fail_files(Some(UsirError::new(ErrorKind::RateLimited, M_LIMIT_EXCEEDED, "busy")));
        assert_eq!(refusal(there.next().await.unwrap()).1, M_LIMIT_EXCEEDED);
        assert_eq!(refusal(download(&member, &uri).await).1, M_LIMIT_EXCEEDED);

        matrix.fail_files(None);
        matrix.stop_files_after(None);
        matrix.hide_file_sizes();
        assert_eq!(member.download_media(&uri).await.unwrap().size, None);
        assert_eq!(download(&member, &uri).await.unwrap(), bytes);
        matrix.lose_file(&uri);
        assert_eq!(refusal(download(&member, &uri).await).0, ErrorKind::NotFound);
        assert_eq!(matrix.files_asked_for(), vec![uri; 5]);
    });
}

fn report_of(community: &CommunityRef) -> NewReport {
    NewReport {
        target: ReportTarget::Community(community.clone()),
        reason: ReportReason::Spam,
        comment: None,
        evidence: Vec::new(),
        forward: true,
    }
}

#[test]
fn a_server_takes_twenty_reports_a_day() {
    block_on(async {
        let h = FakeHarness::new();
        let (user, server) = somebody(&h).await;
        let (_, other) = somebody(&h).await;
        let community = server.create_community(&open_community("a"), "request").await.unwrap();
        let report = report_of(&community);
        let first = server.submit_report(&report).await.unwrap();
        h.clock.advance(MINUTE);
        for _ in 1..20 {
            server.submit_report(&report).await.unwrap();
        }
        let refused = server.submit_report(&report).await.unwrap_err();
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::RateLimited, M_LIMIT_EXCEEDED)
        );
        let day = Duration::from_secs(24 * 60 * 60);
        let wait = Duration::from_millis(refused.retry_after_ms.unwrap());
        assert_eq!(wait, day - MINUTE);

        // To ask who would get one is no report, and others have their own.
        server.report_operators(&report.target, true).await.unwrap();
        other.submit_report(&report).await.unwrap();
        h.clock.advance(wait);
        server.submit_report(&report).await.unwrap();
        assert_eq!(refusal(server.submit_report(&report).await).1, M_LIMIT_EXCEEDED);

        let taken = h.server.reports();
        assert_eq!(taken.len(), 22);
        assert_eq!(
            (&taken[0].reporter, &taken[0].report, &taken[0].receipt),
            (&user, &report, &first)
        );
        assert_ne!(taken[1].receipt.report_id, first.report_id);
    });
}

#[test]
fn reports_go_only_to_those_the_server_deals_with() {
    block_on(async {
        let h = FakeHarness::new();
        let client = h.server.matrix().logged_in_client("owner").await;
        let server = h.server.api(Some(&client.session().unwrap().access_token));
        let kinds = async |community: &CommunityRef| -> Vec<OperatorKind> {
            let target = ReportTarget::Community(community.clone());
            let operators: Vec<ReportOperator> = server.report_operators(&target, true).await.unwrap();
            operators.into_iter().map(|operator| operator.kind).collect()
        };
        let there = community_on("b.usir.test", "!space");
        assert_eq!(
            kinds(&there).await,
            [OperatorKind::OwnServer, OperatorKind::CommunityServer]
        );
        h.server.block_server("b.usir.test");
        assert_eq!(kinds(&there).await, [OperatorKind::OwnServer]);

        let listed = server.create_community(&open_community("a"), "request").await.unwrap();
        let listing = json!({ "v": 1, "listed": true, "category": "games", "tags": [], "lang": "en" });
        client.sync_once(Duration::ZERO).await.unwrap();
        let listing = StateEvent::new("org.usir.community.listing", listing);
        client.send_state(&listed.space_id, listing).await.unwrap();
        assert_eq!(kinds(&listed).await, [OperatorKind::OwnServer, OperatorKind::Directory]);
        h.server.set_info(|info| info.directory = false);
        assert_eq!(kinds(&listed).await, [OperatorKind::OwnServer]);
    });
}
