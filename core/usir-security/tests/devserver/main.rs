// SPDX-License-Identifier: AGPL-3.0-only

//! The real [`IdentityProvider`] on the real client (`usir-matrix`) against
//! the local development environment: two Synapse servers with the U社
//! modules, `hs1.usir.test` and `hs2.usir.test`, which federate. The shared
//! suite (`usir_testkit::identity::conformance`) checks the rules on stand-ins;
//! this shows what only real servers and the real encryption can:
//!
//! - the server makes the account that the key identity expects, and takes
//!   its signatures;
//! - an identity declaration published as a profile field reaches the other
//!   server unchanged, and names the master key that the account's
//!   cross-signing has there;
//! - the mnemonic alone gives a new phone the account, its cross-signing keys
//!   and its record key back;
//! - the record key reaches another device of the account, encrypted, and only
//!   one that the account's identity signed;
//! - what a phone does on its own after the login goes on wherever the
//!   connection broke ([`setting_up`]);
//! - an account comes back from the server, with its recovery key, its
//!   recovery password, its mnemonic or the old phone ([`from_server`]);
//! - an account moves to another phone face to face ([`moving`]);
//! - setting a recovery password or starting over breaks off, and the next
//!   phone finds it out ([`changing_phones`]);
//! - a key identity gets another key in the place of the one that somebody
//!   else may have, and everything is made anew with it ([`replacing`]).
//!
//! Needs the development environment: `tools/dev/env.sh up`, then in
//! `core/` `cargo test --workspace --features usir-matrix/devserver --test devserver`.
//! `USIR_DEV_HOMESERVER`, `USIR_DEV_SECOND_HOMESERVER` and `USIR_DEV_FAKES`
//! point the tests at other servers. Every test uses new accounts, because the
//! servers keep their data. Key identities register over C3 directly until
//! WP3's `ServerApi` has the calls.

mod changing_phones;
mod chat;
mod from_server;
mod moving;
mod replacing;
mod setting_up;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_security::provider::{DeviceIdentity, SetUp};
use usir_store::{ArchiveConfig, SqlArchive};
use usir_testkit::devlogin::{DEFAULT_FAKES, DevClock, DevLogin, DevServer, FAKES_ENV};
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_types::crypto::{OwnCrossSigning, RecoveryOutcome, RecoverySecret};
use usir_types::identity::{
    AccountKind, ContactAction, IdentityProvider, IdentityVerdict, MnemonicLanguage, OwnDeclaration, Registration,
    ScannedIdentity, Unsealed,
};
use usir_types::matrix::SyncItem;
use usir_types::{Clock, CryptoGateway, DeviceId, ErrorKind, MatrixGateway, Result, Rng, RoomId, UserId};

/// How long one step may take: federation between the two servers takes a
/// few seconds.
const STEP: Duration = Duration::from_secs(90);

/// How long one sync waits for news.
const SYNC_TIMEOUT: Duration = Duration::from_millis(500);

/// The C3 endpoints of the logins.
const AUTH: &str = "/_usir/client/v1/auth";

/// How often a request that the server put off is sent again.
const ATTEMPTS: u32 = 20;

/// The purpose of the sealed records.
const CTX: &str = "usir:dm-peer:v1";

/// The profile field of the identity declaration.
const DECLARATION: &str = "org.usir.identity";

/// The to-device message that hands the record key over.
const RECORD_KEY_MESSAGE: &str = "org.usir.device.record_key";

#[test]
fn a_key_identity_registers_and_comes_back_with_its_mnemonic() {
    usir_testkit::block_on(async {
        let world = World::new();
        let alice = world.phone(&world.first).await;
        let created = alice
            .identity
            .create_key_identity(
                &world.server_name(&world.first).await,
                MnemonicLanguage::ChineseSimplified,
            )
            .await
            .expect("create a key identity");
        let id = created.identity.user_id.clone();

        // The server derives the same account ID from the key.
        let registered = world.key_login(&alice, true).await;
        assert_eq!(registered["user_id"], json!(id.as_str()));
        assert_eq!(registered["new_account"], json!(true));
        alice.log_in(&registered).await;
        alice.matrix.bootstrap_cross_signing().await.expect("cross-signing");
        assert_eq!(own_declaration(&alice).await, OwnDeclaration::Outdated);
        alice.identity.publish_declaration().await.expect("publish");
        assert_eq!(own_declaration(&alice).await, OwnDeclaration::Published);
        let master_key = alice.own().await.master_key.expect("a master key");

        // From the other server, an account that never met it sees the same
        // master key and a declaration that names it.
        let bob = world.regular(&world.second).await;
        let check = bob.identity.check_contact(&id).await.expect("check over federation");
        assert_eq!(check.kind, AccountKind::Key);
        assert_eq!(check.master_key.as_ref(), Some(&master_key));
        assert_eq!(check.verdict(), IdentityVerdict::NoObjection, "{check:?}");
        assert_eq!(check.action(Registration::None), ContactAction::Proceed);
        let scanned = ScannedIdentity {
            master_key: master_key.clone(),
            current_key: Some(created.identity.current_key.clone()),
        };
        let check = bob.identity.verify_in_person(&id, &scanned).await.expect("scan");
        assert!(check.verified_in_person);

        alice.identity.set_up_record_key(None).await.expect("a record key");
        let room = RoomId::new("!a:hs1.usir.test");
        let record = json!({ "v": 1, "room_id": room.as_str(), "peer": "somebody" });
        let sealed = alice.identity.seal(CTX, &room, &record).await.expect("seal");

        // A new phone, with nothing but the mnemonic.
        let phone = world.phone(&world.first).await;
        let restored = phone
            .identity
            .restore_key_identity(created.mnemonic.expose(), &world.server_name(&world.first).await)
            .await
            .expect("restore from the mnemonic");
        assert_eq!(restored, created.identity);
        let login = world.key_login(&phone, false).await;
        assert_eq!(login["user_id"], json!(id.as_str()));
        assert_eq!(login["new_account"], json!(false));
        assert_eq!(login["takeover_required"], json!(true));
        phone.log_in(&login).await;
        phone
            .post(&format!("{AUTH}/takeover/complete"), &json!({ "v": 1 }))
            .await;
        assert!(!phone.own().await.has_private_keys);
        let recovery = phone.identity.recovery_secret().await.expect("the seed's passphrase");
        phone.matrix.recover(&recovery).await.expect("recover");
        let own = phone.own().await;
        assert!(own.has_private_keys && own.device_signed, "{own:?}");
        assert_eq!(own.master_key.as_ref(), Some(&master_key));

        phone
            .identity
            .set_up_record_key(None)
            .await
            .expect("the same record key");
        let opened = phone.identity.unseal(CTX, &room, &sealed).await.expect("unseal");
        assert_eq!(opened, Unsealed::Record(record));

        // The declaration of the old phone still counts. When the server
        // drops it, the other server's account is warned, until the new
        // phone signs one itself.
        assert_eq!(own_declaration(&phone).await, OwnDeclaration::Published);
        phone
            .matrix
            .set_profile_field(DECLARATION, None)
            .await
            .expect("drop the declaration");
        let check = bob.identity.check_contact(&id).await.expect("check without it");
        assert_eq!(check.verdict(), IdentityVerdict::Warning, "{check:?}");
        assert_eq!(own_declaration(&phone).await, OwnDeclaration::Outdated);
        phone.identity.publish_declaration().await.expect("publish again");
        assert_eq!(own_declaration(&phone).await, OwnDeclaration::Published);
        let check = bob.identity.check_contact(&id).await.expect("check again");
        assert_eq!(check.verdict(), IdentityVerdict::NoObjection, "{check:?}");
        assert!(check.verified_in_person);
        assert_eq!(bob.declaration(&id).await, phone.declaration(&id).await);
    });
}

#[test]
fn the_record_key_reaches_the_devices_of_the_identity_only() {
    usir_testkit::block_on(async {
        let world = World::new();
        let phone = world.regular(&world.first).await;
        phone.matrix.bootstrap_cross_signing().await.expect("cross-signing");
        let recovery = RecoverySecret::Key(phone.matrix.generate_recovery_key().expect("a recovery key"));
        phone.matrix.enable_recovery(&recovery).await.expect("secret storage");

        // A tablet that has the account's identity, and a device that only
        // logged in: the server alone can make one of those.
        let tablet = world.another_device(&phone).await;
        let outcome = tablet.matrix.recover(&recovery).await.expect("recover");
        assert_eq!(outcome, RecoveryOutcome::WithoutKeyBackup);
        let login_only = world.another_device(&phone).await;
        for device in [&phone, &tablet, &login_only] {
            device.sync().await;
        }

        phone
            .identity
            .set_up_record_key(Some(&recovery))
            .await
            .expect("a record key");
        let room = RoomId::new("!a:hs1.usir.test");
        let record = json!({ "v": 1, "room_id": room.as_str(), "peer": "somebody" });
        let sealed = phone.identity.seal(CTX, &room, &record).await.expect("seal");
        tablet
            .until("the record key", async || {
                tablet.identity.unseal(CTX, &room, &sealed).await.ok() == Some(Unsealed::Record(record.clone()))
            })
            .await;

        // The device nobody signed got nothing. (The real client does not
        // even send from one, so what a dishonest server makes up in its
        // name is WP3's test: `made_up_devices_are_told_from_real_ones`.)
        for _ in 0..3 {
            let handed = login_only.sync().await;
            assert!(!handed.iter().any(is_record_key), "{handed:?}");
        }

        // Once it has the identity, it takes the record key from secret
        // storage.
        login_only.matrix.recover(&recovery).await.expect("recover");
        login_only
            .identity
            .receive_record_key(&recovery)
            .await
            .expect("the record key");
        let opened = login_only.identity.unseal(CTX, &room, &sealed).await.expect("unseal");
        assert_eq!(opened, Unsealed::Record(record));
    });
}

fn is_record_key(item: &SyncItem) -> bool {
    matches!(item, SyncItem::ToDevice(event) if event.event_type == RECORD_KEY_MESSAGE)
}

async fn own_declaration(phone: &Phone) -> OwnDeclaration {
    phone
        .identity
        .check_own_declaration()
        .await
        .expect("check the own declaration")
}

/// The two servers, the stores of the devices and the stand-ins.
struct World {
    first: DevServer,
    second: DevServer,
    /// The stand-ins, whose helper solves the proof of work that a
    /// registration needs.
    fakes: DevServer,
    dir: tempfile::TempDir,
    next: AtomicU64,
}

impl World {
    fn new() -> Self {
        Self {
            first: DevServer::from_env(),
            second: DevServer::second_from_env(),
            fakes: DevServer::new(std::env::var(FAKES_ENV).unwrap_or_else(|_| DEFAULT_FAKES.to_owned())),
            dir: tempfile::tempdir().expect("temporary directory"),
            next: AtomicU64::new(1),
        }
    }

    /// A device of nobody yet: no account, no key identity.
    async fn phone(&self, server: &DevServer) -> Phone {
        self.phone_by(server.homeserver_url(), server).await
    }

    /// The same, whose client gets to `server` by `url`.
    async fn phone_by(&self, url: &str, server: &DevServer) -> Phone {
        let n = self.next.fetch_add(1, Ordering::SeqCst);
        let dir = |what: &str| self.dir.path().join(format!("{what}{n}"));
        let mut store_key = [0u8; 32];
        getrandom::fill(&mut store_key).expect("random bytes");
        let config = MatrixConfig::new(url, dir("device")).with_clock(Arc::new(DevClock));

        let secrets = Arc::new(MemorySecretStore::new());
        let archive = ArchiveConfig {
            dir: dir("archive"),
            key_name: "archive".to_owned(),
        };
        let archive = SqlArchive::open(&archive, &*secrets, rng()).await;
        let archive = Arc::new(archive.expect("a new archive"));
        Phone::open(server.clone(), (config, store_key), secrets, archive).await
    }

    /// A new account with an identity of the server's making, logged in.
    async fn regular(&self, server: &DevServer) -> Phone {
        let login = server
            .login()
            .await
            .expect("development login; is the development environment up (tools/dev/env.sh up)?");
        let phone = self.phone(server).await;
        phone.log_in_to(&login).await;
        phone
    }

    /// Another device of the account that `phone` is logged in to.
    async fn another_device(&self, phone: &Phone) -> Phone {
        self.device_of(&phone.server, &phone.id()).await
    }

    /// Another device of the account `user`, which is on `server`.
    async fn device_of(&self, server: &DevServer, user: &UserId) -> Phone {
        let localpart = user.as_str().trim_start_matches('@').split(':').next();
        let login = server
            .login_as(localpart.expect("a local part"))
            .await
            .expect("development login");
        assert_eq!(login.user_id, *user);
        let device = self.phone(server).await;
        device.log_in_to(&login).await;
        device
    }

    /// The name the server gives itself.
    async fn server_name(&self, server: &DevServer) -> String {
        let info = server
            .get_json("/_usir/client/v1/server_info", "")
            .await
            .expect("server_info");
        info["server_name"].as_str().expect("server_name").to_owned()
    }

    /// A login with the key identity on `phone`, a registration when
    /// `register`: C3 `key/challenge` and `key/verify`, the login result.
    async fn key_login(&self, phone: &Phone, register: bool) -> Value {
        let login = self.try_key_login(phone, register).await;
        login.unwrap_or_else(|error| panic!("a login with the key: {error}"))
    }

    /// [`Self::key_login`], and what the server says when it lets nobody in.
    async fn try_key_login(&self, phone: &Phone, register: bool) -> Result<Value> {
        let own = phone.identity.own_key_identity().await.expect("the key identity");
        let key = own.expect("a key identity").current_key;
        let asked = auth(&phone.server, "/key/challenge", "", &json!({ "v": 1 })).await?;
        let challenge = URL_SAFE_NO_PAD.decode(asked["challenge"].as_str().expect("challenge"));
        let challenge = challenge.expect("base64url").try_into().expect("32 bytes");
        let signature = phone.identity.sign_key_login(&challenge).await.expect("sign");
        let mut body = json!({ "v": 1, "public_key": key.as_str(), "signature": signature });
        if register {
            let puzzle = auth(&phone.server, "/challenge", "", &json!({ "v": 1, "method": "key" })).await?;
            let solved = self.fakes.post_json("/_fake/pow", "", &puzzle["params"]).await;
            body["challenge"] = json!({
                "challenge_id": puzzle["challenge_id"],
                "solution": solved.expect("solve the proof of work")["solution"],
            });
        } else {
            body["login_only"] = json!(true);
        }
        auth(&phone.server, "/key/verify", "", &body).await
    }
}

/// Posts to a C3 login endpoint, most of which take no access token, and again
/// after the wait that a refusal names: every test asks from one address, which
/// the server gives a budget.
async fn auth(server: &DevServer, path: &str, access_token: &str, body: &Value) -> Result<Value> {
    let path = format!("{AUTH}{path}");
    for _ in 0..ATTEMPTS {
        match server.post_json(&path, access_token, body).await {
            Err(error) if error.kind == ErrorKind::RateLimited => {
                let wait = error.retry_after_ms.map_or(SYNC_TIMEOUT, Duration::from_millis);
                DevClock.sleep(wait).await;
            }
            answer => return answer,
        }
    }
    panic!("{path}: refused {ATTEMPTS} times");
}

/// Seeded from the system: the servers keep every key identity that was
/// registered.
fn rng() -> Arc<dyn Rng> {
    let mut seed = [0u8; 8];
    getrandom::fill(&mut seed).expect("random bytes");
    Arc::new(SeededRng::new(u64::from_le_bytes(seed)))
}

/// One device: the real client, a real archive and the provider on them.
struct Phone {
    server: DevServer,
    /// What opens the stores of its client.
    store: (MatrixConfig, [u8; 32]),
    secrets: Arc<MemorySecretStore>,
    matrix: Arc<MatrixClient>,
    archive: Arc<SqlArchive>,
    identity: Arc<DeviceIdentity>,
}

impl Phone {
    async fn open(
        server: DevServer,
        store: (MatrixConfig, [u8; 32]),
        secrets: Arc<MemorySecretStore>,
        archive: Arc<SqlArchive>,
    ) -> Self {
        let (config, store_key) = &store;
        let matrix = MatrixClient::new(config.clone(), store_key).await;
        let matrix = Arc::new(matrix.expect("open the client"));
        let clock = Arc::new(DevClock);
        let (secret_store, rng) = (secrets.clone(), rng());
        let identity = DeviceIdentity::new(
            matrix.clone(),
            matrix.clone(),
            secret_store,
            archive.clone(),
            clock,
            rng,
        );
        Self {
            server,
            store,
            secrets,
            matrix,
            archive,
            identity: Arc::new(identity),
        }
    }

    /// The app is closed and opened again.
    async fn restarted(self) -> Self {
        let session = self.matrix.session().expect("logged in");
        let Self {
            server,
            store,
            secrets,
            matrix,
            archive,
            identity,
        } = self;
        drop((matrix, identity));
        let phone = Self::open(server, store, secrets, archive).await;
        let restored = phone.matrix.restore_session(session).await;
        restored.expect("restore the session");
        phone
    }

    async fn log_in_to(&self, account: &DevLogin) {
        let session = self
            .matrix
            .login_with_token(&account.login_token, &account.device_id)
            .await;
        assert_eq!(session.expect("log in").user_id, account.user_id);
    }

    async fn log_in(&self, login: &Value) {
        let field = |name: &str| login[name].as_str().expect("a login result").to_owned();
        let session = self
            .matrix
            .login_with_token(&field("login_token"), &DeviceId::new(field("device_id")))
            .await
            .expect("log in");
        assert_eq!(session.user_id.as_str(), field("user_id"));
    }

    fn id(&self) -> UserId {
        self.matrix.session().expect("logged in").user_id
    }

    async fn own(&self) -> OwnCrossSigning {
        self.matrix.own_cross_signing().await.expect("the own cross-signing")
    }

    /// The identity declaration of `user` as this device's server shows it.
    async fn declaration(&self, user: &UserId) -> Option<Value> {
        self.matrix
            .profile_field(user, DECLARATION)
            .await
            .expect("the profile field")
    }

    /// Posts to the server as this device.
    async fn post(&self, path: &str, body: &Value) {
        let token = self.matrix.session().expect("logged in").access_token;
        let answer = self.server.post_json(path, &token, body).await;
        answer.unwrap_or_else(|error| panic!("{path}: {error}"));
    }

    /// Syncs once and hands every item to the provider, as the app's sync
    /// loop does.
    async fn sync(&self) -> Vec<SyncItem> {
        let items = self.matrix.sync_once(SYNC_TIMEOUT).await.expect("sync");
        for item in &items {
            self.identity.handle(item).await.expect("handle an item");
        }
        items
    }

    /// Syncs until `done`.
    async fn until(&self, what: &str, done: impl AsyncFn() -> bool) {
        let deadline = DevClock.now().saturating_add(STEP);
        while !done().await {
            assert!(DevClock.now() < deadline, "{} waited {STEP:?} for {what}", self.id());
            self.sync().await;
        }
    }
}
