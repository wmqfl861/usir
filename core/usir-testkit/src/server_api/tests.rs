// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use usir_types::identity::{IdentityPublicKey, ReauthPurpose};
use usir_types::matrix::Session;

use super::conformance::{NewDevice, ServerHarness, TestKey, TokenNonce};
use super::*;
use crate::clock::ManualClock;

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
