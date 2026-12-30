// SPDX-License-Identifier: AGPL-3.0-only

//! The user replaces the key of their key identity, because somebody else may
//! have it. Where that can stop, and what a server can make of it, is tested
//! on stand-ins (`src/provider/tests/replacing.rs`), where each step is one
//! request. Here the real client and the real server have many between two
//! steps, and the connection breaks once at every kind of them. In the end
//!
//! - the key from before logs nobody in, and opens nothing of what the server
//!   keeps;
//! - the new one brings everything back on another phone, also what was said
//!   before;
//! - somebody on the other server is asked about the new identity, and the
//!   direct chat with them goes on.

use async_trait::async_trait;
use usir_security::provider::{Replacement, Stages};
use usir_security::stored_key::StoredKey;
use usir_types::crypto::ReauthCredential;
use usir_types::error_codes::USIR_AUTH_KEY_SUPERSEDED;
use usir_types::identity::IdentityVerdict;
use usir_types::matrix::codes as matrix_codes;
use usir_types::server_api::{
    KeyChallenge, KeyLogin, LoginResult, ReauthProof, ReauthScope, ReauthSigner, ReauthStarted, Reauthenticated,
    ServerAddress,
};
use usir_types::{ServerApi, Timestamp};

use super::chat::Chat;
use super::from_server::Left;
use super::setting_up::Road;
use super::*;

/// For a replacement that nobody watches.
const QUIET: Stages<'static> = &|_| {};

/// The least that it writes, in the order of the steps (`identity.md`,
/// "更换密钥的做法").
const REPLACES: [&str; 15] = [
    "PUT /_matrix/client/v3/user/*/account_data/m.secret_storage.key.*",
    "PUT /_matrix/client/v3/user/*/account_data/org.usir.key_rotation",
    "POST /_usir/client/v1/auth/key/rotate",
    "PUT /_matrix/client/v3/user/*/account_data/m.secret_storage.default_key",
    "POST /_matrix/client/v3/keys/device_signing/upload",
    "POST /_usir/client/v1/auth/reauth/start",
    "POST /_usir/client/v1/auth/reauth/verify",
    "POST /_matrix/client/v3/keys/signatures/upload",
    "PUT /_matrix/client/v3/user/*/account_data/m.cross_signing.master",
    "POST /_matrix/client/v3/room_keys/version",
    "PUT /_matrix/client/v3/user/*/account_data/m.megolm_backup.v1",
    "PUT /_matrix/client/v3/profile/*/org.usir.identity",
    "PUT /_matrix/client/v3/user/*/account_data/org.usir.record_key",
    "PUT /_matrix/client/v3/user/*/account_data/org.usir.identity_chain",
    "DELETE /_matrix/client/v3/room_keys/version/*",
];

#[test]
fn requests_that_do_not_get_through_hold_no_replacement_up() {
    usir_testkit::block_on(replaces_its_key(false));
}

#[test]
fn answers_that_do_not_come_back_hold_no_replacement_up() {
    usir_testkit::block_on(replaces_its_key(true));
}

/// A key identity gets another key over a connection that breaks. `heard` says
/// whether the server still gets the request at which it does.
async fn replaces_its_key(heard: bool) {
    let world = World::new();
    let server = world.server_name(&world.first).await;
    let road = Road::to(&world.first, heard);
    let phone = world.phone_by(&road.url, &world.first).await;
    let created = phone.identity.create_key_identity(&server, MnemonicLanguage::English);
    let created = created.await.expect("create a key identity");
    phone.log_in(&world.key_login(&phone, true).await).await;
    phone.sync().await;
    assert_eq!(phone.identity.set_up().await.expect("set up"), SetUp::Ready);
    let mut chat = Chat::begin(&world, &phone).await;
    let user = phone.id();
    let before = chat.bob.identity.check_contact(&user).await.expect("the first check");
    assert_eq!(before.master_key, phone.own().await.master_key);

    let next = phone.identity.prepare_replacement(MnemonicLanguage::English);
    let next = next.await.expect("a new key");
    let (key, key_file) = (next.public_key(), next.key_file(DevClock.now()));
    let backed_up = phone.identity.next_key_is_backed_up(&key).await;
    backed_up.expect("the user has the key file");
    let api = Api::by(&road, &phone);
    let replaces = async |phone: &Phone| match phone.identity.replacement().await? {
        // The user asks for it, and once more as long as nothing came of it.
        Replacement::Prepared { .. } => phone.identity.replace_key(&api, QUIET).await,
        // The phone goes on by itself.
        Replacement::UnderWay | Replacement::None => phone.identity.set_up_with(&api, QUIET).await,
    };
    let phone = road.is_done(phone, replaces, &REPLACES).await;
    assert_eq!(phone.identity.replacement().await, Ok(Replacement::None));

    // Bob hears of it from his own server.
    let master_key = phone.own().await.master_key.expect("a master key");
    assert_ne!(before.master_key.as_ref(), Some(&master_key));
    let check = async || chat.bob.identity.check_contact(&user).await.expect("check");
    let is_known = async || check().await.master_key.as_ref() == Some(&master_key);
    chat.bob.until("the new identity", is_known).await;
    let seen = check().await;
    assert_eq!(seen.verdict(), IdentityVerdict::Changed, "{seen:?}");
    let shown = seen.shown().expect("something to confirm");
    let confirmed = chat.bob.identity.confirm_contact(&user, &shown).await;
    let confirmed = confirmed.expect("Bob says that it is them");
    assert_eq!(confirmed.action(Registration::Key(&master_key)), ContactAction::Proceed);
    chat.bob.is_with(&chat.room, &user, &master_key).await;

    // The phone has kept whom the user met, and writes again.
    let bob = phone.identity.check_contact(&chat.bob.id()).await.expect("check Bob");
    assert!(bob.verified_in_person, "{bob:?}");
    phone.is_with(&chat.room, &chat.bob.id(), &chat.of_bob).await;
    let event = phone.says(&chat.room, "with the new key").await;
    chat.bob.reads(&chat.room, &event, "with the new key").await;
    chat.said.push((event, "with the new key"));
    chat.room_keys += 1;
    let left = Left::by(phone, &chat).await;

    let former = world.phone(&world.first).await;
    let restored = former.identity.restore_key_identity(created.mnemonic.expose(), &server);
    assert_eq!(restored.await.expect("the mnemonic from before").user_id, user);
    let refused = world.try_key_login(&former, false).await;
    let refused = refused.expect_err("a login with the key from before");
    assert_eq!(refused.code, USIR_AUTH_KEY_SUPERSEDED);

    let new = world.phone(&world.first).await;
    let key = StoredKey::from_backup(&key_file).expect("the key file");
    key.store(&*new.secrets).await.expect("keep the key");
    new.log_in(&world.key_login(&new, false).await).await;
    assert_eq!(new.id(), user);
    new.post(&format!("{AUTH}/takeover/complete"), &json!({ "v": 1 })).await;
    let first_sync = left.first_sync(&new, &chat).await;
    let recovery = former
        .identity
        .recovery_secret()
        .await
        .expect("what the key from before opens");
    let refused = new.matrix.recover(&recovery).await;
    let refused = refused.expect_err("nothing");
    assert_eq!(refused.code, matrix_codes::RECOVERY_SECRET_WRONG);
    assert_eq!(new.identity.set_up().await.expect("set up"), SetUp::Ready);
    left.is_back(&new, first_sync, &mut chat).await;
}

/// The phone stops when everything new is there, and the user goes on with
/// another one. Then they log in on the first one again, which stops once more:
/// it has just taken the new identity from the server. What it has noted at the
/// login before does not keep it from fetching what was said meanwhile.
#[test]
fn an_earlier_phone_that_is_used_again_catches_up() {
    usir_testkit::block_on(async {
        let world = World::new();
        let server = world.server_name(&world.first).await;
        let road = Road::to(&world.first, false);
        let phone = world.phone_by(&road.url, &world.first).await;
        let created = phone.identity.create_key_identity(&server, MnemonicLanguage::English);
        created.await.expect("create a key identity");
        phone.log_in(&world.key_login(&phone, true).await).await;
        phone.sync().await;
        assert_eq!(phone.identity.set_up().await.expect("set up"), SetUp::Ready);
        let mut chat = Chat::begin(&world, &phone).await;
        let next = phone.identity.prepare_replacement(MnemonicLanguage::English);
        let next = next.await.expect("a new key");
        let key_file = next.key_file(DevClock.now());
        let backed_up = phone.identity.next_key_is_backed_up(&next.public_key()).await;
        backed_up.expect("the user has the key file");
        road.breaks_at("DELETE /_matrix/client/v3/room_keys/version/*");
        let replaced = phone.identity.replace_key(&Api::by(&road, &phone), QUIET).await;
        replaced.expect_err("the road broke");
        road.mend();

        let other = world.phone(&world.first).await;
        let key = StoredKey::from_backup(&key_file).expect("the key file");
        key.store(&*other.secrets).await.expect("keep the key");
        other.log_in(&world.key_login(&other, false).await).await;
        other
            .post(&format!("{AUTH}/takeover/complete"), &json!({ "v": 1 }))
            .await;
        other.sync().await;
        let set_up = other.identity.set_up_with(&Api::by(&road, &other), QUIET).await;
        assert_eq!(set_up.expect("set up"), SetUp::Ready);
        other.is_with(&chat.room, &chat.bob.id(), &chat.of_bob).await;
        let event = other.says(&chat.room, "from the other phone").await;
        chat.said.push((event, "from the other phone"));
        chat.room_keys += 1;
        let backup = other.key_backup().await;
        let left = Left::by(other, &chat).await;

        let Phone { secrets, archive, .. } = phone;
        let again = world.phone_by(&road.url, &world.first).await;
        let Phone {
            server,
            store,
            matrix,
            identity,
            ..
        } = again;
        drop((matrix, identity));
        let phone = Phone::open(server, store, secrets, archive).await;
        phone.log_in(&world.key_login(&phone, false).await).await;
        phone
            .post(&format!("{AUTH}/takeover/complete"), &json!({ "v": 1 }))
            .await;
        left.first_sync(&phone, &chat).await;
        road.breaks_at("GET /_matrix/client/v3/profile/*/org.usir.identity");
        let api = Api::by(&road, &phone);
        let set_up = phone.identity.set_up_with(&api, QUIET).await;
        set_up.expect_err("the road broke");
        road.mend();
        assert!(phone.own().await.has_private_keys);

        let set_up = phone.identity.set_up_with(&api, QUIET).await;
        assert_eq!(set_up.expect("set up"), SetUp::Ready);
        assert_eq!(phone.identity.replacement().await, Ok(Replacement::None));
        assert_eq!(phone.key_backup().await["version"], backup["version"]);
        for (event, body) in &chat.said {
            phone.reads(&chat.room, event, body).await;
        }
        let master_key = phone.own().await.master_key.expect("a master key");
        chat.bob.is_with(&chat.room, &phone.id(), &master_key).await;
        chat.goes_on(&phone).await;
    });
}

/// The modules of the server as a phone reaches them that is logged in. The
/// app's own way there is in `usir-core`, which this crate cannot use.
struct Api {
    server: DevServer,
    address: ServerAddress,
    access_token: String,
}

impl Api {
    fn by(road: &Road, phone: &Phone) -> Self {
        let session = phone.matrix.session().expect("logged in");
        let name = session.user_id.server_name().expect("a server name").to_owned();
        Self {
            server: DevServer::new(road.url.clone()),
            address: ServerAddress {
                name,
                url: road.url.clone(),
            },
            access_token: session.access_token,
        }
    }
}

#[async_trait]
impl ServerApi for Api {
    fn address(&self) -> &ServerAddress {
        &self.address
    }

    /// It is the clock of this machine.
    fn server_time(&self) -> Option<Timestamp> {
        None
    }

    async fn key_challenge(&self, _: Option<&UserId>) -> Result<KeyChallenge> {
        let asked = auth(&self.server, "/key/challenge", "", &json!({ "v": 1 })).await?;
        Ok(KeyChallenge {
            challenge: bytes(&asked["challenge"]),
            valid_for: STEP,
        })
    }

    async fn verify_key(&self, login: &KeyLogin) -> Result<LoginResult> {
        let body = json!({
            "v": 1,
            "public_key": login.public_key.as_str(),
            "signature": login.signature,
            "login_only": login.login_only,
        });
        let granted = auth(&self.server, "/key/verify", "", &body).await?;
        Ok(LoginResult {
            login_token: text(&granted["login_token"]),
            user_id: UserId::new(text(&granted["user_id"])),
            device_id: DeviceId::new(text(&granted["device_id"])),
            new_account: granted["new_account"] == json!(true),
            takeover_required: granted["takeover_required"] == json!(true),
            valid_for: STEP,
        })
    }

    async fn rotate_key(&self, proof: &Value) -> Result<()> {
        let body = json!({ "v": 1, "proof": proof });
        auth(&self.server, "/key/rotate", &self.access_token, &body)
            .await
            .map(drop)
    }

    async fn start_signed_reauth(
        &self,
        scope: &ReauthScope,
        user_id: &UserId,
        signer: ReauthSigner,
    ) -> Result<ReauthStarted> {
        assert_eq!(signer, ReauthSigner::Key);
        let ReauthScope::MatrixUia { session } = scope else {
            panic!("a replacement has no use for {scope:?}");
        };
        let body = json!({
            "v": 1,
            "purpose": scope.as_str(),
            "uia_session": session,
            "method": "key",
            "user_id": user_id,
        });
        let started = auth(&self.server, "/reauth/start", "", &body).await?;
        Ok(ReauthStarted {
            reauth_id: bytes(&started["reauth_id"]),
            valid_for: STEP,
        })
    }

    async fn verify_reauth(&self, proof: &ReauthProof) -> Result<Reauthenticated> {
        let ReauthProof::Key { reauth_id, signature } = proof else {
            panic!("the key signs");
        };
        let body = json!({ "v": 1, "reauth_id": URL_SAFE_NO_PAD.encode(reauth_id), "signature": signature });
        let verified = auth(&self.server, "/reauth/verify", "", &body).await?;
        Ok(Reauthenticated {
            user_id: UserId::new(text(&verified["user_id"])),
            credential: ReauthCredential::new(text(&verified["credential"])),
            valid_for: STEP,
        })
    }
}

fn text(field: &Value) -> String {
    field.as_str().expect("a text in the answer").to_owned()
}

fn bytes(field: &Value) -> [u8; 32] {
    let bytes = URL_SAFE_NO_PAD.decode(text(field)).expect("base64url");
    bytes.try_into().expect("32 bytes")
}
