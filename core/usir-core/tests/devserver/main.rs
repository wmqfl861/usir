// SPDX-License-Identifier: AGPL-3.0-only

//! The conformance suite of `ServerApi` on the real client
//! ([`HttpServers`]) and the server modules of the local development server:
//! real puzzles, real signatures, codes from the mail inbox and from the
//! stand-in for text messages, identity tokens from those for Google and
//! Apple, and Matrix devices that log in with the result. And the account on a
//! phone ([`account`]) with that server.
//!
//! Needs the development environment: `tools/dev/env.sh up`, then
//! `cargo test --workspace --features usir-matrix/devserver --test devserver`.
//! `USIR_DEV_HOMESERVER`, `USIR_DEV_FAKES` and `USIR_DEV_MAILPIT` point the
//! tests elsewhere. Every test uses new accounts, because the server keeps
//! its data.

mod account;

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use usir_core::{HttpServers, OsRng, SystemClock, puzzle};
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_security::seed::{IdentityKey, IdentitySeed};
use usir_security::{account_id, b64, declaration, key_login, key_reauth, oidc_nonce, rotation_proof};
use usir_testkit::devlogin::DevServer;
use usir_testkit::server_api::conformance::{ServerHarness, TestKey, TokenNonce};
use usir_types::crypto::ReauthCredential;
use usir_types::error::codes::M_LIMIT_EXCEEDED;
use usir_types::identity::{IdentityPublicKey, ReauthPurpose};
use usir_types::matrix::{Device, Session};
use usir_types::server_api::{
    Challenge, ChallengeAnswer, CodeAddress, CodeSent, CodeSession, KeyChallenge, KeyLogin, LoginGuard, LoginMethod,
    LoginResult, LoginService, ReauthProof, ReauthScope, ReauthSigner, ReauthStarted, Reauthenticated,
    RelayCredentials, ServerAddress, ServerInfo, ServiceLogin, ServiceNonce, Takeover,
};
use usir_types::{Clock, Result, Rng, ServerApi, Servers, Timestamp, UserId};

/// A client that waits as long as the server says when that has had enough:
/// all tests ask from one address, which counts as one phone.
struct Patient(Arc<dyn ServerApi>);

macro_rules! patient {
    ($(async fn $name:ident(&self $(, $argument:ident: $type:ty)*) -> $answer:ty;)*) => {
        #[async_trait]
        impl ServerApi for Patient {
            fn address(&self) -> &ServerAddress {
                self.0.address()
            }

            fn server_time(&self) -> Option<Timestamp> {
                self.0.server_time()
            }

            $(async fn $name(&self $(, $argument: $type)*) -> Result<$answer> {
                loop {
                    match self.0.$name($($argument),*).await {
                        Err(refused) if refused.code == M_LIMIT_EXCEEDED => {
                            let wait = refused.retry_after_ms.expect("the server says how long");
                            SystemClock.sleep(Duration::from_millis(wait)).await;
                        }
                        answer => return answer,
                    }
                }
            })*
        }
    };
}

patient! {
    async fn server_info(&self) -> ServerInfo;
    async fn challenge(&self, method: LoginMethod) -> Challenge;
    async fn send_code(&self, to: &CodeAddress, answer: &ChallengeAnswer, invite_code: Option<&str>) -> CodeSent;
    async fn verify_code(&self, session: &CodeSession, code: &str, login_guard: Option<&str>) -> LoginResult;
    async fn service_nonce(&self, service: LoginService) -> ServiceNonce;
    async fn log_in_with_service(&self, login: &ServiceLogin) -> LoginResult;
    async fn key_challenge(&self, user_id: Option<&UserId>) -> KeyChallenge;
    async fn verify_key(&self, login: &KeyLogin) -> LoginResult;
    async fn rotate_key(&self, proof: &Value) -> ();
    async fn start_code_reauth(
        &self,
        scope: &ReauthScope,
        user_id: &UserId,
        to: &CodeAddress,
        answer: &ChallengeAnswer
    ) -> CodeSent;
    async fn start_signed_reauth(
        &self,
        scope: &ReauthScope,
        user_id: &UserId,
        signer: ReauthSigner
    ) -> ReauthStarted;
    async fn verify_reauth(&self, proof: &ReauthProof) -> Reauthenticated;
    async fn takeover(&self) -> Option<Takeover>;
    async fn keep_takeover(&self) -> Takeover;
    async fn complete_takeover(&self) -> ();
    async fn deactivate(&self, credential: &ReauthCredential) -> ();
    async fn login_guard(&self) -> LoginGuard;
    async fn set_login_guard(&self, passphrase: &str, credential: Option<&ReauthCredential>) -> ();
    async fn remove_login_guard(&self, credential: &ReauthCredential) -> ();
    async fn relay_credentials(&self) -> RelayCredentials;
}

struct SynapseHarness {
    dev: DevServer,
    servers: HttpServers,
    address: ServerAddress,
    /// The stores of the devices, which go with the harness.
    stores: Mutex<Vec<tempfile::TempDir>>,
}

impl SynapseHarness {
    async fn new() -> Self {
        let dev = DevServer::from_env();
        let address = ServerAddress {
            name: dev
                .server_name()
                .await
                .expect("the development server runs: tools/dev/env.sh up"),
            url: dev.homeserver_url().to_owned(),
        };
        Self {
            dev,
            servers: HttpServers::new(Arc::new(SystemClock)).expect("a client"),
            address,
            stores: Mutex::default(),
        }
    }

    fn open(&self, access_token: Option<&str>) -> Arc<dyn ServerApi> {
        Arc::new(Patient(self.servers.open(&self.address, access_token)))
    }
}

/// `N` letters and digits that no other test gets.
fn random_name<const N: usize>() -> String {
    let mut bytes = [0u8; N];
    OsRng.fill_bytes(&mut bytes);
    account_id::base32_lower(&bytes)
}

#[async_trait]
impl ServerHarness for SynapseHarness {
    fn server(&self) -> Arc<dyn ServerApi> {
        self.open(None)
    }

    fn with_login(&self, session: &Session) -> Arc<dyn ServerApi> {
        self.open(Some(&session.access_token))
    }

    async fn device(&self) -> Device {
        let store = tempfile::tempdir().expect("a directory");
        let config = MatrixConfig::new(&self.address.url, store.path()).with_clock(Arc::new(SystemClock));
        let client = MatrixClient::new(config, &[7u8; 32]).await.expect("open the client");
        self.stores.lock().unwrap().push(store);
        Device::new(Arc::new(client))
    }

    async fn solve(&self, challenge: &Challenge) -> ChallengeAnswer {
        let tries = Arc::new(AtomicU64::new(0));
        puzzle::solve(challenge, &tries).await.expect("a solution")
    }

    fn new_address(&self, method: LoginMethod) -> CodeAddress {
        match method {
            LoginMethod::Phone => {
                let mut bytes = [0u8; 8];
                OsRng.fill_bytes(&mut bytes);
                let digits: String = bytes.iter().map(|byte| char::from(b'0' + byte % 10)).collect();
                CodeAddress::Phone(format!("+86138{digits}"))
            }
            _ => CodeAddress::Email(format!("{}@usir.test", random_name::<10>())),
        }
    }

    async fn last_code(&self, address: &CodeAddress) -> String {
        let code = match address {
            CodeAddress::Email(address) => self.dev.mail_code(address).await,
            CodeAddress::Phone(number) => self.dev.sms_code(number).await,
        };
        code.expect("a code")
    }

    fn new_person(&self) -> String {
        format!("usir-test-{}", random_name::<10>())
    }

    async fn sign_in(&self, service: LoginService, person: &str, nonce: TokenNonce<'_>) -> String {
        let nonce = match nonce {
            TokenNonce::Login(nonce) => oidc_nonce::login_nonce(nonce, &self.address.name),
            TokenNonce::Reauth(reauth_id) => oidc_nonce::reauth_nonce(reauth_id, &self.address.name),
        };
        let nonce = nonce.expect("the name of a server");
        self.dev.id_token(service, person, &nonce).await.expect("a token")
    }

    fn new_key(&self) -> Box<dyn TestKey> {
        let key = IdentitySeed::generate(&OsRng).identity_key();
        let localpart = account_id::key_localpart(&key.public_key());
        let user = account_id::user_id(&localpart, &self.address.name).expect("an account ID");
        Box::new(Key {
            key,
            user: UserId::new(user),
            server: self.address.name.clone(),
        })
    }

    async fn pass(&self, duration: Duration) {
        SystemClock.sleep(duration).await;
    }
}

/// A key as the app has it, with its real signatures.
struct Key {
    key: IdentityKey,
    user: UserId,
    server: String,
}

#[async_trait]
impl TestKey for Key {
    fn user_id(&self) -> UserId {
        self.user.clone()
    }

    fn public_key(&self) -> IdentityPublicKey {
        IdentityPublicKey::new(b64::encode(&self.key.public_key()))
    }

    async fn sign_login(&self, challenge: &[u8; 32]) -> Value {
        let signature = key_login::key_login(&self.key, &self.server, challenge, SystemClock.now());
        signature.expect("a signature").to_json()
    }

    async fn sign_reauth(&self, reauth_id: &[u8; 32], purpose: ReauthPurpose) -> Value {
        let signature = key_reauth::key_reauth(&self.key, &self.server, reauth_id, purpose, SystemClock.now());
        signature.expect("a signature").to_json()
    }

    async fn next(&self) -> (Box<dyn TestKey>, Value) {
        let next = IdentitySeed::generate(&OsRng).identity_key();
        let now = SystemClock.now();
        let statement = declaration::rotation_statement(&self.key, &next.public_key(), now).expect("a statement");
        let proof = rotation_proof::rotation_proof(&next, &self.server, &statement, now).expect("a proof");
        let next = Self {
            key: next,
            user: self.user.clone(),
            server: self.server.clone(),
        };
        (Box::new(next), proof.to_json())
    }
}

usir_testkit::server_conformance_tests!(SynapseHarness::new().await);
