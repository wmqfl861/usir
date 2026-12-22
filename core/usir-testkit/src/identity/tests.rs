// SPDX-License-Identifier: AGPL-3.0-only

//! Tests of the fake identity provider and its controls. Several turn the
//! scenarios of the security review of the first version around: what they
//! showed must not happen any more.

use std::time::Duration;

use futures::executor::block_on;
use futures::{FutureExt, StreamExt};
use usir_types::Timestamp;
use usir_types::crypto::{CrossSigningReset, OwnCrossSigning, PeerCrossSigning, RecoveryPassphrase, RecoverySecret};
use usir_types::identity::{ContactAction, Registration};

use super::*;
use crate::clock::ManualClock;
use crate::matrix::{FakeMatrix, FakeMatrixClient};
use crate::platform::SeededRng;

pub(super) mod walk;

const SERVER: &str = "hs1.usir.test";
const OTHER_SERVER: &str = "hs2.usir.test";
const START: i64 = 1_797_465_600_000;
const MINUTE: Duration = Duration::from_secs(60);
const CTX: &str = "usir:dm-peer:v1";

struct Setup {
    server: FakeMatrix,
    network: FakeIdentityNetwork,
    clock: Arc<ManualClock>,
}

/// One device: its Matrix client and its identity provider.
struct Phone {
    matrix: FakeMatrixClient,
    identity: FakeIdentity,
    /// The mnemonic of the key identity made on this phone, if any.
    mnemonic: Option<String>,
}

/// The localpart of a regular account: `u` and 16 characters.
fn regular(name: &str) -> String {
    format!("u{name:a<16}")
}

impl Setup {
    fn new() -> Self {
        Self {
            server: FakeMatrix::new(SERVER),
            network: FakeIdentityNetwork::new(),
            clock: Arc::new(ManualClock::new(Timestamp::from_millis(START))),
        }
    }

    fn provider(&self, matrix: &FakeMatrixClient, seed: u64) -> FakeIdentity {
        FakeIdentity::new(
            &self.network,
            Arc::new(matrix.clone()),
            self.clock.clone(),
            Arc::new(SeededRng::new(seed)),
        )
    }

    /// A phone that is not logged in.
    fn phone(&self, seed: u64) -> Phone {
        let matrix = self.server.client();
        let identity = self.provider(&matrix, seed);
        Phone {
            matrix,
            identity,
            mnemonic: None,
        }
    }

    /// A new key identity, logged in with cross-signing and a published
    /// declaration.
    async fn key_account(&self, seed: u64) -> Phone {
        self.key_account_on(&self.server, SERVER, seed).await
    }

    /// The same on `server`, called `server_name`. Phones with the same
    /// `seed` make the same keys.
    async fn key_account_on(&self, server: &FakeMatrix, server_name: &str, seed: u64) -> Phone {
        let matrix = server.client();
        let identity = self.provider(&matrix, seed);
        let new = identity
            .create_key_identity(server_name, MnemonicLanguage::English)
            .await
            .unwrap();
        let phone = Phone {
            matrix,
            identity,
            mnemonic: Some(new.mnemonic.expose().to_owned()),
        };
        phone.log_in(server, &new.identity.user_id).await;
        phone.matrix.bootstrap_cross_signing().await.unwrap();
        phone.identity.publish_declaration().await.unwrap();
        phone
    }

    /// A regular account, logged in with cross-signing.
    async fn regular_account(&self, name: &str, seed: u64) -> Phone {
        let matrix = self.server.logged_in_client(&regular(name)).await;
        matrix.bootstrap_cross_signing().await.unwrap();
        let identity = self.provider(&matrix, seed);
        Phone {
            matrix,
            identity,
            mnemonic: None,
        }
    }

    /// A regular account on this server whose crypto gateway also shows the
    /// accounts of `other`, as federation would.
    async fn federated_account(&self, name: &str, seed: u64, other: &FakeMatrix) -> Phone {
        let matrix = self.server.logged_in_client(&regular(name)).await;
        matrix.bootstrap_cross_signing().await.unwrap();
        let crypto = Federated {
            home: matrix.clone(),
            other: other.logged_in_client(&regular("observer")).await,
        };
        let identity = FakeIdentity::with_gateways(
            &self.network,
            Arc::new(matrix.clone()),
            Arc::new(crypto),
            self.clock.clone(),
            Arc::new(SeededRng::new(seed)),
        );
        Phone {
            matrix,
            identity,
            mnemonic: None,
        }
    }

    /// The account of `phone` resets its cross-signing on a new phone,
    /// which holds the new keys: the key identity is restored there from its
    /// mnemonic and declares the new master key. The old phone is no longer
    /// signed.
    async fn reset_on_new_device(&self, phone: &Phone, seed: u64) -> Phone {
        let matrix = self.server.replace_identity(&phone.user_id()).unwrap();
        let identity = self.provider(&matrix, seed);
        let mnemonic = phone.mnemonic.clone().expect("a key identity made on this phone");
        identity.restore_key_identity(&mnemonic, SERVER).await.unwrap();
        identity.publish_declaration().await.unwrap();
        Phone {
            matrix,
            identity,
            mnemonic: Some(mnemonic),
        }
    }

    /// The phone resets its account's cross-signing itself, after a second
    /// verification: it holds the new keys, and the account's other phones
    /// are no longer signed. Returns the master key it made.
    async fn reset_cross_signing(&self, phone: &Phone) -> MasterKey {
        let CrossSigningReset::NeedsReauth { uia_session } = phone.matrix.start_cross_signing_reset().await.unwrap()
        else {
            panic!("the account has cross-signing");
        };
        let credential = self.server.reauth_credential(&phone.user_id(), &uia_session).unwrap();
        phone.matrix.finish_cross_signing_reset(&credential).await.unwrap();
        phone.master_key().await
    }

    /// Step 5 of a rotation up to the declaration, as the app does it on the
    /// phone that rotated, or on one restored halfway: it resets
    /// cross-signing, puts the new keys under the current seed's key and
    /// declares its chain with the new master key.
    async fn go_on_with_rotation(&self, phone: &Phone) {
        let made = self.reset_cross_signing(phone).await;
        phone.identity.store_cross_signing_keys(&made).await.unwrap();
        phone.identity.publish_declaration().await.unwrap();
    }

    /// The key identity of `phone` rotates its key as the app does: one
    /// longer chain, declared with a new master key. Returns the new
    /// mnemonic.
    async fn rotate(&self, phone: &Phone) -> String {
        let new = phone.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        self.go_on_with_rotation(phone).await;
        new.mnemonic.expose().to_owned()
    }

    /// A phone restored with `mnemonic`, the current one of the account
    /// `user`, and nothing else: it finds its chain on the servers. It holds
    /// no cross-signing keys yet.
    async fn restored(&self, user: &UserId, mnemonic: &str, seed: u64) -> Phone {
        let phone = self.phone(seed);
        phone.log_in(&self.server, user).await;
        let own = phone.identity.restore_rotated_key_identity(mnemonic).unwrap();
        assert_eq!(own.expect("a chain that ends with the mnemonic's key").user_id, *user);
        phone
    }

    /// The key identity of `phone` on a new phone that holds no
    /// cross-signing keys, restored from a backup. For an account whose
    /// phone the server replaced: the fake server never lists that one again.
    async fn on_a_new_phone(&self, phone: &Phone, seed: u64) -> Phone {
        let new = self.phone(seed);
        new.log_in(&self.server, &phone.user_id()).await;
        new.identity.copy_key_identity_from(&phone.identity);
        new
    }

    /// The server gives the account `user` a master key it controls, as it
    /// can: no device of the account holds it or is signed by it.
    async fn server_master_key(&self, user: &UserId) -> MasterKey {
        let impostor = self.server.replace_identity(user).unwrap();
        impostor.own_cross_signing().await.unwrap().master_key.unwrap()
    }

    /// A key that is in no chain of the test: the root key of a stranger.
    async fn stranger_key(&self, seed: u64) -> IdentityPublicKey {
        let stranger = self.phone(seed);
        let new = stranger
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        new.identity.root_key
    }
}

impl Phone {
    async fn log_in(&self, server: &FakeMatrix, user: &UserId) {
        let login = server.login_token(user.localpart().unwrap());
        self.matrix
            .login_with_token(&login.login_token, &login.device_id)
            .await
            .unwrap();
    }

    fn user_id(&self) -> UserId {
        self.matrix.session().unwrap().user_id
    }

    async fn master_key(&self) -> MasterKey {
        self.matrix.own_cross_signing().await.unwrap().master_key.unwrap()
    }

    /// What the user QR code on this phone carries, scanned in person: the
    /// account's master key and, for a key identity, its current key.
    async fn scan(&self) -> ScannedIdentity {
        ScannedIdentity {
            master_key: self.master_key().await,
            current_key: self
                .identity
                .own_key_identity()
                .await
                .unwrap()
                .map(|own| own.current_key),
        }
    }

    async fn check(&self, user: &UserId) -> IdentityCheck {
        self.identity.check_contact(user).await.unwrap()
    }

    /// Confirms what `check` showed the user.
    async fn confirm(&self, check: &IdentityCheck) -> IdentityCheck {
        let shown = check.shown().expect("a master key to confirm");
        self.identity.confirm_contact(&check.user_id, &shown).await.unwrap()
    }
}

/// Cross-signing of a home server account that also sees the accounts of
/// the other server.
struct Federated {
    home: FakeMatrixClient,
    other: FakeMatrixClient,
}

#[async_trait]
impl CryptoGateway for Federated {
    async fn bootstrap_cross_signing(&self) -> Result<()> {
        self.home.bootstrap_cross_signing().await
    }

    async fn own_cross_signing(&self) -> Result<OwnCrossSigning> {
        self.home.own_cross_signing().await
    }

    async fn peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        if user.server_name() == Some(OTHER_SERVER) {
            self.other.peer_cross_signing(user).await
        } else {
            self.home.peer_cross_signing(user).await
        }
    }
}

/// The cross-signing of one device that the test can turn: what the server
/// shows of the account, and which private keys this device holds. `None`
/// shows what `home` shows.
struct Turned {
    home: FakeMatrixClient,
    own: Mutex<Option<OwnCrossSigning>>,
    /// This device's user-signing key signed every other account.
    signed_users: bool,
}

impl Turned {
    fn new(home: &FakeMatrixClient, signed_users: bool) -> Arc<Self> {
        Arc::new(Self {
            home: home.clone(),
            own: Mutex::new(None),
            signed_users,
        })
    }

    /// The server shows `shown` as the account's master key, and this device
    /// holds the private keys of `held` and is signed by it.
    fn turn(&self, shown: &MasterKey, held: Option<&MasterKey>) {
        let holds = held == Some(shown);
        *self.own.lock().unwrap() = Some(OwnCrossSigning {
            master_key: Some(shown.clone()),
            has_private_keys: holds,
            device_signed: holds,
        });
    }
}

#[async_trait]
impl CryptoGateway for Turned {
    async fn bootstrap_cross_signing(&self) -> Result<()> {
        self.home.bootstrap_cross_signing().await
    }

    async fn own_cross_signing(&self) -> Result<OwnCrossSigning> {
        let turned = self.own.lock().unwrap().clone();
        match turned {
            Some(own) => Ok(own),
            None => self.home.own_cross_signing().await,
        }
    }

    async fn peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        let peer = self.home.peer_cross_signing(user).await?;
        Ok(PeerCrossSigning {
            verified: peer.verified || self.signed_users,
            ..peer
        })
    }
}

fn key_part(check: &IdentityCheck) -> &KeyIdentityCheck {
    check.key_identity.as_ref().expect("a key identity")
}

fn valid(check: &IdentityCheck) -> (ChainComparison, MasterKeyBinding) {
    match &key_part(check).declaration {
        DeclarationStatus::Valid { chain, master_key, .. } => (*chain, *master_key),
        other => panic!("not valid: {other:?}"),
    }
}

fn reason(check: &IdentityCheck) -> String {
    match &key_part(check).declaration {
        DeclarationStatus::Invalid { reason } => reason.clone(),
        other => panic!("not invalid: {other:?}"),
    }
}

fn remembered(check: &IdentityCheck) -> Option<ChainEnd> {
    key_part(check).remembered.clone()
}

fn end(length: u32, key: &IdentityPublicKey) -> ChainEnd {
    ChainEnd {
        length,
        key: key.clone(),
    }
}

/// A declaration made by whoever holds the keys of `chain` and the private
/// key of `master_key`.
fn declared(user: &UserId, chain: &[IdentityPublicKey], master_key: &MasterKey, ts: i64) -> Option<FakeDeclaration> {
    Some(FakeDeclaration::Signed {
        user_id: user.clone(),
        chain: chain.to_vec(),
        master_key: master_key.clone(),
        master_signed: true,
        ts,
    })
}

/// A declaration made by whoever holds the keys of `chain` but not the
/// private key of `master_key`: its `master_sig` does not check out.
fn forged(user: &UserId, chain: &[IdentityPublicKey], master_key: &MasterKey, ts: i64) -> Option<FakeDeclaration> {
    Some(FakeDeclaration::Signed {
        user_id: user.clone(),
        chain: chain.to_vec(),
        master_key: master_key.clone(),
        master_signed: false,
        ts,
    })
}

fn declared_ts(declaration: Option<FakeDeclaration>) -> i64 {
    match declaration {
        Some(FakeDeclaration::Signed { ts, .. }) => ts,
        other => panic!("no signed declaration: {other:?}"),
    }
}

fn confirmation(
    user: &UserId,
    master_key: &MasterKey,
    chain_end: Option<ChainEnd>,
    declaration_ts: Option<i64>,
    in_person: bool,
) -> IdentityEvent {
    IdentityEvent::ContactConfirmed {
        user_id: user.clone(),
        master_key: master_key.clone(),
        chain_end,
        declaration_ts,
        in_person,
    }
}

fn code(error: UsirError) -> (ErrorKind, String) {
    (error.kind, error.code)
}

/// What opens secret storage: in the app the passphrase a seed derives.
fn passphrase(text: &str) -> RecoverySecret {
    RecoverySecret::Passphrase(RecoveryPassphrase::new(text.to_owned()).unwrap())
}

/// The events sent so far.
fn drain(events: &mut BoxStream<'static, IdentityEvent>) -> Vec<IdentityEvent> {
    let mut received = Vec::new();
    while let Some(Some(event)) = events.next().now_or_never() {
        received.push(event);
    }
    received
}

#[test]
fn a_new_key_identity_derives_its_account_and_restores_from_its_mnemonic() {
    let setup = Setup::new();
    block_on(async {
        let phone = setup.phone(1);
        assert_eq!(phone.identity.own_key_identity().await.unwrap(), None);
        let new = phone
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        let identity = new.identity.clone();
        assert_eq!(identity.root_key, identity.current_key);
        assert_eq!(identity.rotations, 0);
        assert_eq!(account_kind(&identity.user_id), AccountKind::Key);
        assert_eq!(identity.user_id.server_name(), Some(SERVER));
        assert_eq!(new.mnemonic.expose().split(' ').count(), 12);
        assert_eq!(phone.identity.own_key_identity().await.unwrap(), Some(identity.clone()));

        let again = phone
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap_err();
        assert_eq!(code(again), (ErrorKind::Conflict, codes::KEY_IDENTITY_EXISTS.into()));
        // The same mnemonic again is no conflict.
        let same = phone
            .identity
            .restore_key_identity(new.mnemonic.expose(), SERVER)
            .await
            .unwrap();
        assert_eq!(same, identity);

        let fresh = setup.phone(2);
        let spaced = format!("  {}\n", new.mnemonic.expose().replace(' ', "\t "));
        assert_eq!(
            fresh.identity.restore_key_identity(&spaced, SERVER).await.unwrap(),
            identity
        );

        // The same key on another server: another account, the same root ID.
        fresh.identity.forget_key_identity().await.unwrap();
        assert_eq!(fresh.identity.own_key_identity().await.unwrap(), None);
        let elsewhere = fresh
            .identity
            .restore_key_identity(new.mnemonic.expose(), OTHER_SERVER)
            .await
            .unwrap();
        assert_eq!(elsewhere.root_key, identity.root_key);
        assert_ne!(elsewhere.user_id, identity.user_id);
        assert_eq!(root_id_of(&elsewhere.user_id), root_id_of(&identity.user_id));

        // Server names in lower case, as signatures name them.
        for server_name in ["HS1.usir.test", "", "hs1 usir"] {
            let other = setup.phone(3);
            let error = other
                .identity
                .create_key_identity(server_name, MnemonicLanguage::English)
                .await
                .unwrap_err();
            assert_eq!(error.kind, ErrorKind::InvalidInput, "{server_name:?}");
            let error = other
                .identity
                .restore_key_identity(new.mnemonic.expose(), server_name)
                .await
                .unwrap_err();
            assert_eq!(error.kind, ErrorKind::InvalidInput, "{server_name:?}");
        }
    });
}

#[test]
fn chinese_mnemonics_read_with_and_without_spaces() {
    let setup = Setup::new();
    block_on(async {
        let phone = setup.phone(4);
        let new = phone
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::ChineseSimplified)
            .await
            .unwrap();
        assert_eq!(new.mnemonic.language(), MnemonicLanguage::ChineseSimplified);
        let words = new.mnemonic.expose();
        assert!(!words.is_ascii());
        for text in [words.to_owned(), words.replace(' ', "")] {
            let fresh = setup.phone(5);
            let restored = fresh.identity.restore_key_identity(&text, SERVER).await.unwrap();
            assert_eq!(restored, new.identity);
        }
    });
}

#[test]
fn wrong_mnemonics_fail_with_their_codes() {
    let setup = Setup::new();
    block_on(async {
        let phone = setup.phone(6);
        let new = phone
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        let words: Vec<&str> = new.mnemonic.expose().split(' ').collect();
        let fresh = setup.phone(7);
        let restore = |text: String| {
            let identity = &fresh.identity;
            async move { code(identity.restore_key_identity(&text, SERVER).await.unwrap_err()) }
        };
        assert_eq!(
            restore(words[..11].join(" ")).await,
            (ErrorKind::InvalidInput, codes::MNEMONIC_WORD_COUNT.into())
        );
        let mut unknown = words.clone();
        unknown[3] = "usir";
        assert_eq!(
            restore(unknown.join(" ")).await,
            (ErrorKind::InvalidInput, codes::MNEMONIC_UNKNOWN_WORD.into())
        );
        let mut mixed = words.clone();
        mixed[0] = "的";
        assert_eq!(
            restore(mixed.join(" ")).await,
            (ErrorKind::InvalidInput, codes::MNEMONIC_UNKNOWN_WORD.into())
        );
        // The last bit of the last word is a checksum bit.
        let mut changed = words.clone();
        let list = word_list(MnemonicLanguage::English);
        let last = list.iter().position(|w| *w == words[11]).unwrap();
        changed[11] = list[last ^ 1];
        assert_eq!(
            restore(changed.join(" ")).await,
            (ErrorKind::InvalidInput, codes::MNEMONIC_CHECKSUM.into())
        );
        assert_eq!(fresh.identity.own_key_identity().await.unwrap(), None);
    });
}

#[test]
fn the_key_identity_of_the_logged_in_account_is_not_forgotten() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(10).await;
        let in_use = alice.identity.forget_key_identity().await.unwrap_err();
        assert_eq!(code(in_use), (ErrorKind::Conflict, codes::KEY_IDENTITY_IN_USE.into()));
        assert!(alice.identity.own_key_identity().await.unwrap().is_some());

        // Logged in to another account, it can go.
        let carol = setup.regular_account("carol", 11).await;
        carol
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        carol.identity.forget_key_identity().await.unwrap();
        assert_eq!(carol.identity.own_key_identity().await.unwrap(), None);
        // Nothing to forget is no error.
        carol.identity.forget_key_identity().await.unwrap();
    });
}

#[test]
fn key_logins_are_signed_for_the_accounts_server_with_the_current_key() {
    let setup = Setup::new();
    block_on(async {
        let phone = setup.phone(12);
        let missing = phone.identity.sign_key_login(&[7; 32]).await.unwrap_err();
        assert_eq!(code(missing), (ErrorKind::NotFound, codes::NO_KEY_IDENTITY.into()));

        // For the server in the account ID, whichever server the app talks to.
        let new = phone
            .identity
            .create_key_identity(OTHER_SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        let login = phone.identity.sign_key_login(&[7; 32]).await.unwrap();
        let mut fields: Vec<&str> = login.as_object().unwrap().keys().map(String::as_str).collect();
        fields.sort_unstable();
        assert_eq!(fields, ["challenge", "ctx", "server_name", "sig", "ts", "v"]);
        assert_eq!(login["v"], 1);
        assert_eq!(login["ctx"], "usir:key-login:v1");
        assert_eq!(login["server_name"], OTHER_SERVER);
        assert_eq!(login["challenge"], b64url(&[7; 32]));
        assert_eq!(login["ts"], START);
        assert_eq!(login["sig"].as_str().unwrap().len(), 86);
        assert!(key_login_is_signed_by(&new.identity.current_key, &login));
        let mut other_server = login.clone();
        other_server["server_name"] = json!(SERVER);
        assert!(!key_login_is_signed_by(&new.identity.current_key, &other_server));

        let rotated = phone.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        assert_eq!(rotated.identity.rotations, 1);
        assert_eq!(rotated.identity.root_key, new.identity.root_key);
        assert_eq!(rotated.identity.user_id, new.identity.user_id);
        assert_ne!(rotated.identity.current_key, new.identity.current_key);
        let after = phone.identity.sign_key_login(&[7; 32]).await.unwrap();
        assert!(key_login_is_signed_by(&rotated.identity.current_key, &after));
        assert!(!key_login_is_signed_by(&new.identity.root_key, &after));
    });
}

#[test]
fn second_verifications_are_signed_apart_from_logins() {
    let setup = Setup::new();
    block_on(async {
        let phone = setup.phone(13);
        let missing = phone
            .identity
            .sign_key_reauth(&[9; 32], ReauthPurpose::MatrixUia)
            .await
            .unwrap_err();
        assert_eq!(code(missing), (ErrorKind::NotFound, codes::NO_KEY_IDENTITY.into()));

        let new = phone
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        let key = new.identity.current_key;
        for purpose in ReauthPurpose::ALL {
            let reauth = phone.identity.sign_key_reauth(&[9; 32], purpose).await.unwrap();
            let mut fields: Vec<&str> = reauth.as_object().unwrap().keys().map(String::as_str).collect();
            fields.sort_unstable();
            assert_eq!(fields, ["ctx", "purpose", "reauth_id", "server_name", "sig", "ts", "v"]);
            assert_eq!(reauth["ctx"], "usir:key-reauth:v1");
            assert_eq!(reauth["server_name"], SERVER);
            assert_eq!(reauth["reauth_id"], b64url(&[9; 32]));
            assert_eq!(reauth["purpose"], purpose.as_str());
            assert!(key_reauth_is_signed_by(&key, &reauth));
            // Never taken for a login, nor a login for a second verification.
            assert!(!key_login_is_signed_by(&key, &reauth));
        }
        let login = phone.identity.sign_key_login(&[9; 32]).await.unwrap();
        assert!(!key_reauth_is_signed_by(&key, &login));

        let mut other_purpose = phone
            .identity
            .sign_key_reauth(&[9; 32], ReauthPurpose::MatrixUia)
            .await
            .unwrap();
        other_purpose["purpose"] = json!(ReauthPurpose::Deactivate.as_str());
        assert!(!key_reauth_is_signed_by(&key, &other_purpose));
    });
}

#[test]
fn a_declaration_needs_a_login_and_cross_signing() {
    let setup = Setup::new();
    block_on(async {
        let phone = setup.phone(14);
        for error in [
            phone.identity.publish_declaration().await.unwrap_err(),
            phone.identity.check_own_declaration().await.unwrap_err(),
        ] {
            assert_eq!(code(error), (ErrorKind::NotFound, codes::NO_KEY_IDENTITY.into()));
        }

        let new = phone
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        let user = new.identity.user_id.clone();
        let logged_out = phone.identity.publish_declaration().await.unwrap_err();
        assert_eq!(
            code(logged_out),
            (ErrorKind::Unauthorized, client_codes::NO_SESSION.into())
        );

        phone.log_in(&setup.server, &user).await;
        let early = phone.identity.publish_declaration().await.unwrap_err();
        assert_eq!(code(early), (ErrorKind::Conflict, codes::NO_CROSS_SIGNING.into()));
        assert_eq!(
            phone.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::NoCrossSigning
        );
        assert_eq!(setup.network.declaration(&user), None);

        phone.matrix.bootstrap_cross_signing().await.unwrap();
        assert_eq!(
            phone.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Outdated
        );
        phone.identity.publish_declaration().await.unwrap();
        let master_key = phone.master_key().await;
        let chain = [new.identity.root_key.clone()];
        assert_eq!(
            setup.network.declaration(&user),
            declared(&user, &chain, &master_key, START)
        );
        assert_eq!(
            phone.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );

        // While the last one still fits, it is written again as it is. With
        // another master key it is a new one, later than the one before even
        // when the clock says otherwise.
        let first = setup.network.declaration(&user);
        setup.network.set_declaration(&user, None);
        phone.identity.publish_declaration().await.unwrap();
        assert_eq!(setup.network.declaration(&user), first);
        setup.clock.set(Timestamp::from_millis(START - 60_000));
        for later in [START + 1, START + 2] {
            setup.reset_cross_signing(&phone).await;
            assert_eq!(
                phone.identity.check_own_declaration().await.unwrap(),
                OwnDeclaration::Outdated
            );
            phone.identity.publish_declaration().await.unwrap();
            assert_eq!(declared_ts(setup.network.declaration(&user)), later);
        }
    });
}

#[test]
fn only_a_device_holding_the_cross_signing_keys_publishes() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(20).await;
        let alice_id = alice.user_id();
        let bob = setup.regular_account("bob", 21).await;
        assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::NoObjection);
        let before = setup.network.declaration(&alice_id);

        // The server replaces Alice's cross-signing identity with its own.
        // Her phone no longer holds the keys of the master key and is not
        // signed by it: it does not declare it, not even after a rotation.
        setup.server.replace_identity(&alice_id).unwrap();
        let own = alice.matrix.own_cross_signing().await.unwrap();
        assert!(!own.has_private_keys && !own.device_signed);
        setup.clock.advance(MINUTE);
        let refused = alice.identity.publish_declaration().await.unwrap_err();
        assert_eq!(
            code(refused),
            (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_HELD.into())
        );
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        let refused = alice.identity.publish_declaration().await.unwrap_err();
        assert_eq!(
            code(refused),
            (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_HELD.into())
        );
        assert_eq!(setup.network.declaration(&alice_id), before);
        // Her phone warns her about her own account.
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::NotHeld
        );

        // Contacts and first contacts see the replacement.
        let bob_sees = bob.check(&alice_id).await;
        assert_eq!(reason(&bob_sees), "master_key_mismatch");
        assert_eq!(bob_sees.action(Registration::None), ContactAction::Refuse);
        let carol = setup.regular_account("carol", 22).await;
        let carol_sees = carol.check(&alice_id).await;
        assert_eq!(reason(&carol_sees), "master_key_mismatch");
        assert_eq!(carol_sees.verdict(), IdentityVerdict::Warning);
    });
}

#[test]
fn a_declaration_is_published_only_in_the_key_identitys_session() {
    let setup = Setup::new();
    block_on(async {
        let phone = setup.phone(25);
        let new = phone
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        // Logged in to another account than the key identity's.
        let other = UserId::new(format!("@{}:{SERVER}", regular("dave")));
        phone.log_in(&setup.server, &other).await;
        phone.matrix.bootstrap_cross_signing().await.unwrap();
        assert_eq!(phone.user_id(), other);
        for error in [
            phone.identity.publish_declaration().await.unwrap_err(),
            phone.identity.check_own_declaration().await.unwrap_err(),
        ] {
            assert_eq!(code(error), (ErrorKind::Conflict, codes::OTHER_ACCOUNT.into()));
        }
        assert_eq!(setup.network.declaration(&other), None);
        assert_eq!(setup.network.declaration(&new.identity.user_id), None);
    });
}

#[test]
fn a_declarations_ts_follows_only_the_key_identitys_own() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(30).await;
        let alice_id = alice.user_id();
        // A new phone whose clock is behind publishes later than the
        // declaration of its chain in the profile.
        setup.clock.set(Timestamp::from_millis(START - 60_000));
        let second = setup.reset_on_new_device(&alice, 31).await;
        assert_eq!(declared_ts(setup.network.declaration(&alice_id)), START + 1);
        setup.rotate(&second).await;
        let rotated = setup.network.declaration(&alice_id);
        assert_eq!(declared_ts(rotated.clone()), START + 2);

        // Whoever holds the retired root key shows a declaration of the
        // shorter chain with the largest ts there is, for a master key they
        // cannot sign with. It does not move the next one: only the current
        // key signs a declaration of the chain.
        let master_key = second.master_key().await;
        let chain = second.identity.chain();
        let shorter = forged(&alice_id, &chain[..1], &master_key, MAX_SAFE_INTEGER - 1);
        setup.network.set_declaration(&alice_id, shorter.clone());
        assert_eq!(
            second.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Outdated
        );
        second.identity.publish_declaration().await.unwrap();
        assert_eq!(setup.network.declaration(&alice_id), rotated);
        setup.network.set_declaration(&alice_id, shorter);
        setup.go_on_with_rotation(&second).await;
        assert_eq!(declared_ts(setup.network.declaration(&alice_id)), START + 3);
        assert_eq!(
            second.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );
    });
}

#[test]
fn a_declaration_the_server_does_not_keep_is_an_error() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(35).await;
        let alice_id = alice.user_id();
        setup.network.set_declaration(&alice_id, None);
        setup.network.keep_declarations(&alice_id, false);
        setup.clock.advance(MINUTE);
        let dropped = alice.identity.publish_declaration().await.unwrap_err();
        assert_eq!(
            code(dropped),
            (ErrorKind::Unavailable, codes::DECLARATION_NOT_KEPT.into())
        );
        // A rotation then leaves the declaration outdated, and the phone
        // that reset cross-signing for it says so.
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        let made = setup.reset_cross_signing(&alice).await;
        alice.identity.store_cross_signing_keys(&made).await.unwrap();
        let dropped = alice.identity.publish_declaration().await.unwrap_err();
        assert_eq!(
            code(dropped),
            (ErrorKind::Unavailable, codes::DECLARATION_NOT_KEPT.into())
        );
        assert_eq!(setup.network.declaration(&alice_id), None);
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Outdated
        );

        // Tried again, it is the same declaration, later than the first one
        // and dated to the day.
        setup.network.keep_declarations(&alice_id, true);
        alice.identity.publish_declaration().await.unwrap();
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );
        assert_eq!(declared_ts(setup.network.declaration(&alice_id)), START + 1);
    });
}

#[test]
fn the_own_declaration_is_checked_against_the_chain_and_cross_signing() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(40).await;
        let alice_id = alice.user_id();
        let master_key = alice.master_key().await;
        let k0 = alice.identity.chain()[0].clone();
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );

        // Gone, failing, or binding another master key: publish again.
        let other_key = MasterKey::new("fakemasterkey-other");
        for shown in [
            None,
            Some(FakeDeclaration::Invalid {
                reason: "bad_signature".into(),
            }),
            declared(&alice_id, std::slice::from_ref(&k0), &other_key, START + 1),
        ] {
            setup.network.set_declaration(&alice_id, shown);
            assert_eq!(
                alice.identity.check_own_declaration().await.unwrap(),
                OwnDeclaration::Outdated
            );
        }
        alice.identity.publish_declaration().await.unwrap();
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );

        // A rotation this phone did not make, whatever master key it is
        // for: someone holds the current key. Without the master key's
        // signature it is only one that fails.
        let x = setup.stranger_key(41).await;
        let other_rotation = [k0, x];
        for bound in [&master_key, &other_key] {
            setup
                .network
                .set_declaration(&alice_id, declared(&alice_id, &other_rotation, bound, START + 10));
            assert_eq!(
                alice.identity.check_own_declaration().await.unwrap(),
                OwnDeclaration::Leaked
            );
        }
        setup
            .network
            .set_declaration(&alice_id, forged(&alice_id, &other_rotation, &master_key, START + 10));
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Outdated
        );

        // After a rotation, the master key declared with the shorter chain is
        // not declared again, nor put under the new seed's key, also when the
        // server refused the reset: cross-signing is reset first, and the new
        // keys go there.
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        for _ in 0..2 {
            assert_eq!(
                alice.identity.check_own_declaration().await.unwrap(),
                OwnDeclaration::NotReset
            );
            for refused in [
                alice.identity.publish_declaration().await.unwrap_err(),
                alice.identity.store_cross_signing_keys(&other_key).await.unwrap_err(),
            ] {
                assert_eq!(
                    code(refused),
                    (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
                );
            }
        }
        // What someone else signed is said first, also while this phone
        // cannot publish, and after the reset, until it publishes: whoever
        // holds the old seed has the old master key too, and signs another
        // rotation of the old key with both.
        let before = setup.network.declaration(&alice_id);
        let fork = declared(&alice_id, &other_rotation, &master_key, START + 10);
        setup.network.set_declaration(&alice_id, fork.clone());
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Foreign { names_master_key: true }
        );
        let made = setup.reset_cross_signing(&alice).await;
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Foreign {
                names_master_key: false
            }
        );
        setup.network.set_declaration(&alice_id, before);
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::NotReset
        );
        alice.identity.store_cross_signing_keys(&made).await.unwrap();
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Outdated
        );
        alice.identity.publish_declaration().await.unwrap();
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );

        // A chain that forks off at the retired root key, for the new master
        // key: someone holds both.
        let new_master_key = alice.master_key().await;
        setup.network.set_declaration(
            &alice_id,
            declared(&alice_id, &other_rotation, &new_master_key, START + 20),
        );
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Foreign { names_master_key: true }
        );

        // It is said first, too, when the server replaced the account's
        // cross-signing identity.
        setup.server.replace_identity(&alice_id).unwrap();
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Foreign {
                names_master_key: false
            }
        );
        setup.network.set_declaration(&alice_id, None);
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::NotHeld
        );
    });
}

#[test]
fn contacts_are_checked_against_what_is_remembered() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(50).await;
        let alice_id = alice.user_id();
        let master_key = alice.master_key().await;
        let k0 = alice.identity.chain()[0].clone();
        let bob = setup.regular_account("bob", 51).await;
        let mut events = bob.identity.subscribe();

        let first = bob.check(&alice_id).await;
        assert_eq!(first.kind, AccountKind::Key);
        assert_eq!(first.master_key, Some(master_key.clone()));
        assert!(!first.verified);
        assert_eq!(
            key_part(&first).declaration,
            DeclarationStatus::Valid {
                chain: ChainComparison::New,
                presented: end(0, &k0),
                ts: START,
                master_key: MasterKeyBinding::New,
            }
        );
        assert_eq!(remembered(&first), Some(end(0, &k0)));
        assert_eq!(key_part(&first).accounts, KnownAccounts::This { others: vec![] });
        assert_eq!(first.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(first.action(Registration::None), ContactAction::Proceed);
        assert_eq!(first.action(Registration::Key(&master_key)), ContactAction::Proceed);
        let registered_before = MasterKey::new("fakemasterkey-registered");
        assert_eq!(first.action(Registration::Key(&registered_before)), ContactAction::Ask);

        let second = bob.check(&alice_id).await;
        assert_eq!(valid(&second), (ChainComparison::Same, MasterKeyBinding::Accepted));
        assert_eq!(bob.identity.last_check(&alice_id).await.unwrap(), Some(second));

        // Alice rotates, with a new master key. Bob is asked, nothing is
        // remembered before he confirms, and the same declaration reads the
        // same each time.
        setup.clock.advance(MINUTE);
        setup.rotate(&alice).await;
        let rotation_key = alice.master_key().await;
        let k1 = alice.identity.chain()[1].clone();
        let rotated = bob.check(&alice_id).await;
        assert_eq!(valid(&rotated), (ChainComparison::Extended, MasterKeyBinding::Changed));
        assert_eq!(rotated.verdict(), IdentityVerdict::Changed);
        assert_eq!(rotated.action(Registration::Key(&master_key)), ContactAction::Ask);
        assert_eq!(remembered(&rotated), Some(end(0, &k0)));
        assert_eq!(bob.check(&alice_id).await, rotated);
        assert_eq!(bob.identity.remembered(&alice_id), Some(end(0, &k0)));

        let confirmed = bob.confirm(&rotated).await;
        assert_eq!(valid(&confirmed), (ChainComparison::Same, MasterKeyBinding::Accepted));
        assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(remembered(&confirmed), Some(end(1, &k1)));
        assert_eq!(
            confirmed.action(Registration::Key(&rotation_key)),
            ContactAction::Proceed
        );
        assert_eq!(bob.check(&alice_id).await, confirmed);

        // Whoever holds the retired root key and the server show the chain
        // from before the rotation, for a master key the server controls.
        let server_key = setup.server_master_key(&alice_id).await;
        setup.network.set_declaration(
            &alice_id,
            declared(&alice_id, std::slice::from_ref(&k0), &server_key, START + 120_000),
        );
        let shorter = bob.check(&alice_id).await;
        assert_eq!(valid(&shorter), (ChainComparison::Shorter, MasterKeyBinding::Changed));
        assert_eq!(shorter.verdict(), IdentityVerdict::Warning);
        assert_eq!(shorter.action(Registration::Key(&rotation_key)), ContactAction::Refuse);

        // A chain that leaves the accepted one after the root.
        let x = setup.stranger_key(52).await;
        setup
            .network
            .set_declaration(&alice_id, declared(&alice_id, &[k0, x], &server_key, START + 180_000));
        let forked = bob.check(&alice_id).await;
        assert_eq!(valid(&forked), (ChainComparison::Forked, MasterKeyBinding::Changed));
        assert_eq!(forked.verdict(), IdentityVerdict::Warning);
        assert_eq!(bob.identity.remembered(&alice_id), Some(end(1, &k1)));

        assert_eq!(
            drain(&mut events),
            [
                IdentityEvent::ContactChanged(rotated),
                confirmation(&alice_id, &rotation_key, Some(end(1, &k1)), Some(START + 1), false),
                IdentityEvent::ContactChanged(shorter),
                IdentityEvent::ContactChanged(forked),
            ]
        );
    });
}

#[test]
fn an_unconfirmed_extension_moves_nothing_and_a_second_one_is_forked() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(55).await;
        let alice_id = alice.user_id();
        let master_key = alice.master_key().await;
        let k0 = alice.identity.chain()[0].clone();
        let bob = setup.regular_account("bob", 56).await;
        bob.check(&alice_id).await;

        // Alice's root key leaked. Whoever holds it shows Bob a rotation for
        // her real master key, which they cannot sign with: it fails.
        let x = setup.stranger_key(57).await;
        let other_rotation = [k0.clone(), x];
        setup.clock.advance(MINUTE);
        setup
            .network
            .set_declaration(&alice_id, forged(&alice_id, &other_rotation, &master_key, START + 1));
        let failed = bob.check(&alice_id).await;
        assert_eq!(reason(&failed), "bad_master_sig");
        assert_eq!(failed.verdict(), IdentityVerdict::Warning);
        assert_eq!(remembered(&failed), Some(end(0, &k0)));

        // With the server, for a master key it controls, it is a rotation Bob
        // is asked about.
        let server_key = setup.server_master_key(&alice_id).await;
        setup
            .network
            .set_declaration(&alice_id, declared(&alice_id, &other_rotation, &server_key, START + 1));
        let asked = bob.check(&alice_id).await;
        assert_eq!(valid(&asked), (ChainComparison::Extended, MasterKeyBinding::Changed));
        assert_eq!(asked.verdict(), IdentityVerdict::Changed);
        assert_eq!(remembered(&asked), Some(end(0, &k0)));

        // Bob does not confirm. Alice rotates: her own declaration goes
        // another way, so the root key signed two rotations and neither is
        // taken.
        let alice = setup.on_a_new_phone(&alice, 58).await;
        setup.rotate(&alice).await;
        let genuine = setup.network.declaration(&alice_id);
        let real = bob.check(&alice_id).await;
        assert_eq!(valid(&real), (ChainComparison::Forked, MasterKeyBinding::Changed));
        assert_eq!(real.action(Registration::Key(&master_key)), ContactAction::Refuse);
        let refused = bob
            .identity
            .confirm_contact(&alice_id, &real.shown().unwrap())
            .await
            .unwrap_err();
        assert_eq!(code(refused), (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into()));
        assert_eq!(bob.identity.remembered(&alice_id), Some(end(0, &k0)));

        // Only verifying in person ends it, and only on the declaration that
        // ends with the key on Alice's phone: not on one without her master
        // key's signature, nor on one with it from whoever got hold of that
        // too.
        let scanned = alice.scan().await;
        for shown in [
            forged(&alice_id, &other_rotation, &scanned.master_key, START + 2),
            declared(&alice_id, &other_rotation, &scanned.master_key, START + 2),
        ] {
            setup.network.set_declaration(&alice_id, shown);
            let mismatch = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap_err();
            assert_eq!(code(mismatch), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
        }
        assert_eq!(bob.identity.remembered(&alice_id), Some(end(0, &k0)));
        setup.network.set_declaration(&alice_id, genuine);
        let verified = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
        assert_eq!(valid(&verified), (ChainComparison::Same, MasterKeyBinding::Accepted));
        assert_eq!(verified.verdict(), IdentityVerdict::NoObjection);
        assert!(verified.verified_in_person);
        assert_eq!(remembered(&verified), Some(end(1, &alice.identity.chain()[1])));

        // The other rotation, shown again for another master key the server
        // controls, is forked.
        let server_key = setup.server_master_key(&alice_id).await;
        setup
            .network
            .set_declaration(&alice_id, declared(&alice_id, &other_rotation, &server_key, START + 3));
        assert_eq!(valid(&bob.check(&alice_id).await).0, ChainComparison::Forked);
    });
}

#[test]
fn a_new_master_key_needs_a_confirmation_and_an_old_one_warns() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(60).await;
        let alice_id = alice.user_id();
        let k0 = alice.identity.chain()[0].clone();
        let bob = setup.regular_account("bob", 61).await;
        let mut events = bob.identity.subscribe();
        let first = bob.check(&alice_id).await;

        // Alice resets her encryption identity on a new phone, which
        // declares the new master key, later than before.
        setup.clock.advance(MINUTE);
        let alice = setup.reset_on_new_device(&alice, 62).await;
        let reset_key = alice.master_key().await;
        let changed = bob.check(&alice_id).await;
        assert_eq!(valid(&changed), (ChainComparison::Same, MasterKeyBinding::Changed));
        assert_eq!(changed.verdict(), IdentityVerdict::Changed);
        assert_ne!(changed.master_key, first.master_key);
        assert_eq!(bob.check(&alice_id).await, changed);
        let confirmed = bob.confirm(&changed).await;
        assert_eq!(valid(&confirmed), (ChainComparison::Same, MasterKeyBinding::Accepted));

        // A rotation comes with a reset of cross-signing: one change to
        // confirm.
        setup.clock.advance(MINUTE);
        setup.rotate(&alice).await;
        let chain = alice.identity.chain();
        let rotation_key = alice.master_key().await;
        let rotation_ts = declared_ts(setup.network.declaration(&alice_id));
        let rotated = bob.check(&alice_id).await;
        assert_eq!(valid(&rotated), (ChainComparison::Extended, MasterKeyBinding::Changed));
        assert_eq!(rotated.verdict(), IdentityVerdict::Changed);
        let confirmed_rotation = bob.confirm(&rotated).await;
        assert_eq!(confirmed_rotation.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(remembered(&confirmed_rotation), Some(end(1, &chain[1])));

        // The server gives the account a master key it controls and shows a
        // declaration of the chain for it that is not newer than the
        // confirmed one, as if it were one Alice made with a master key she
        // used before (the fake cannot bring an old master key back).
        let server_key = setup.server_master_key(&alice_id).await;
        setup
            .network
            .set_declaration(&alice_id, declared(&alice_id, &chain, &server_key, rotation_ts));
        let replayed = bob.check(&alice_id).await;
        assert_eq!(valid(&replayed), (ChainComparison::Same, MasterKeyBinding::Replayed));
        assert_eq!(replayed.verdict(), IdentityVerdict::Warning);
        let refused = bob
            .identity
            .confirm_contact(&alice_id, &replayed.shown().unwrap())
            .await
            .unwrap_err();
        assert_eq!(code(refused), (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into()));

        assert_eq!(
            drain(&mut events),
            [
                IdentityEvent::ContactChanged(changed),
                confirmation(&alice_id, &reset_key, Some(end(0, &k0)), Some(START + 1), false),
                IdentityEvent::ContactChanged(rotated),
                confirmation(
                    &alice_id,
                    &rotation_key,
                    Some(end(1, &chain[1])),
                    Some(rotation_ts),
                    false
                ),
                IdentityEvent::ContactChanged(replayed),
            ]
        );
    });
}

#[test]
fn the_same_declaration_reads_the_same_each_time() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(65).await;
        let alice_id = alice.user_id();
        let bob = setup.regular_account("bob", 66).await;
        bob.check(&alice_id).await;

        // A rotation with a reset, declared by a phone whose clock is behind:
        // its ts is not later than the accepted one.
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        let reset = setup.server.replace_identity(&alice_id).unwrap();
        let new_key = reset.own_cross_signing().await.unwrap().master_key.unwrap();
        setup.network.set_declaration(
            &alice_id,
            declared(&alice_id, &alice.identity.chain(), &new_key, START - 1),
        );
        let first = bob.check(&alice_id).await;
        assert_eq!(valid(&first), (ChainComparison::Extended, MasterKeyBinding::Changed));
        assert_eq!(bob.check(&alice_id).await, first);
        let confirmed = bob.confirm(&first).await;
        assert_eq!(valid(&confirmed), (ChainComparison::Same, MasterKeyBinding::Accepted));
        assert_eq!(bob.check(&alice_id).await, confirmed);
    });
}

#[test]
fn a_confirmation_is_of_what_the_user_saw() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(70).await;
        let alice_id = alice.user_id();
        let bob = setup.regular_account("bob", 71).await;
        let unchecked = ShownIdentity {
            master_key: alice.master_key().await,
            declaration: None,
        };
        let unchecked = bob.identity.confirm_contact(&alice_id, &unchecked).await.unwrap_err();
        assert_eq!(unchecked.kind, ErrorKind::NotFound);
        bob.check(&alice_id).await;

        // Bob is shown a new master key.
        setup.clock.advance(MINUTE);
        let alice = setup.reset_on_new_device(&alice, 72).await;
        let shown = bob.check(&alice_id).await;
        assert_eq!(shown.verdict(), IdentityVerdict::Changed);
        // Before he taps, a check in the background finds another one.
        setup.clock.advance(MINUTE);
        setup.reset_on_new_device(&alice, 73).await;
        let background = bob.check(&alice_id).await;
        assert_ne!(background.master_key, shown.master_key);

        let stale = bob
            .identity
            .confirm_contact(&alice_id, &shown.shown().unwrap())
            .await
            .unwrap_err();
        assert_eq!(code(stale), (ErrorKind::Conflict, codes::CHECK_CHANGED.into()));
        assert_eq!(
            bob.identity.last_check(&alice_id).await.unwrap(),
            Some(background.clone())
        );
        // He is shown the new one and confirms it.
        let confirmed = bob.confirm(&background).await;
        assert_eq!(confirmed.master_key, background.master_key);
        assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);

        // Without a master key there is nothing to confirm.
        let dave = setup.server.logged_in_client(&regular("dave")).await;
        let dave_id = dave.session().unwrap().user_id;
        let unset = bob.check(&dave_id).await;
        assert_eq!(unset.master_key, None);
        assert_eq!(unset.shown(), None);
        let guess = ShownIdentity {
            master_key: MasterKey::new("fakemasterkey-guess"),
            declaration: None,
        };
        let nothing = bob.identity.confirm_contact(&dave_id, &guess).await.unwrap_err();
        assert_eq!(code(nothing), (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into()));
    });
}

#[test]
fn declarations_fail_with_the_reason_codes() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(75).await;
        let mallory = setup.key_account(76).await;
        let bob = setup.regular_account("bob", 77).await;
        let alice_id = alice.user_id();
        let mallory_id = mallory.user_id();
        let mallory_key = mallory.master_key().await;
        let alice_key = alice.master_key().await;
        assert_eq!(valid(&bob.check(&alice_id).await).0, ChainComparison::New);

        // Mallory's profile shows Alice's declaration.
        setup
            .network
            .set_declaration(&mallory_id, setup.network.declaration(&alice_id));
        assert_eq!(reason(&bob.check(&mallory_id).await), "user_id_mismatch");
        // A declaration naming Mallory with Alice's chain.
        let alice_chain = alice.identity.chain();
        setup
            .network
            .set_declaration(&mallory_id, declared(&mallory_id, &alice_chain, &mallory_key, START));
        assert_eq!(reason(&bob.check(&mallory_id).await), "root_key_mismatch");

        // Mallory's own declaration, made wrong.
        let root = mallory.identity.chain()[0].clone();
        let other = alice_chain[0].clone();
        let too_long = vec![root.clone(); MAX_ROTATIONS as usize + 2];
        let repeating = [root.clone(), other, root.clone()];
        let cases = [
            (declared(&mallory_id, &[], &mallory_key, START), "malformed"),
            (
                declared(&mallory_id, std::slice::from_ref(&root), &mallory_key, -1),
                "malformed",
            ),
            (
                declared(
                    &mallory_id,
                    std::slice::from_ref(&root),
                    &mallory_key,
                    MAX_SAFE_INTEGER + 1,
                ),
                "malformed",
            ),
            (declared(&mallory_id, &too_long, &mallory_key, START), "chain_too_long"),
            (
                declared(&mallory_id, &repeating, &mallory_key, START),
                "chain_repeats_key",
            ),
            (
                forged(&mallory_id, &repeating, &mallory_key, START),
                "chain_repeats_key",
            ),
            (
                forged(&mallory_id, std::slice::from_ref(&root), &mallory_key, START),
                "bad_master_sig",
            ),
            // The master key's signature is checked with the master key the
            // declaration binds, before that is compared with the account's.
            (
                forged(&mallory_id, std::slice::from_ref(&root), &alice_key, START),
                "bad_master_sig",
            ),
            (
                declared(&mallory_id, std::slice::from_ref(&root), &alice_key, START),
                "master_key_mismatch",
            ),
        ];
        for (declaration, expected) in cases {
            setup.network.set_declaration(&mallory_id, declaration);
            assert_eq!(reason(&bob.check(&mallory_id).await), expected);
        }
        setup.network.set_declaration(
            &mallory_id,
            Some(FakeDeclaration::Invalid {
                reason: "bad_signature".into(),
            }),
        );
        let bad = bob.check(&mallory_id).await;
        assert_eq!(reason(&bad), "bad_signature");
        assert_eq!(bad.verdict(), IdentityVerdict::Warning);
        assert_eq!(remembered(&bad), None);

        // The server replaces Alice's cross-signing identity.
        setup.server.replace_identity(&alice_id).unwrap();
        let replaced = bob.check(&alice_id).await;
        assert_eq!(reason(&replaced), "master_key_mismatch");
        assert_eq!(replaced.verdict(), IdentityVerdict::Warning);
        assert_eq!(remembered(&replaced), Some(end(0, &alice_chain[0])));
    });
}

#[test]
fn a_missing_declaration_warns_only_when_the_root_id_is_known() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(80).await;
        let alice_id = alice.user_id();
        let scanned = alice.scan().await;
        let bob = setup.regular_account("bob", 81).await;
        let carol = setup.regular_account("carol", 82).await;
        bob.check(&alice_id).await;
        setup.network.set_declaration(&alice_id, None);

        let removed = bob.check(&alice_id).await;
        assert_eq!(key_part(&removed).declaration, DeclarationStatus::Missing);
        assert_eq!(removed.verdict(), IdentityVerdict::Warning);
        assert_eq!(removed.action(Registration::None), ContactAction::Refuse);
        // Alice's phone publishes it again on its own; verifying in person
        // does not stand in for it.
        let refused = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap_err();
        assert_eq!(code(refused), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));

        // Nothing binds the master key for whoever has not seen the root ID:
        // shown apart, nothing to confirm, and no direct chat or invitation
        // until the user verified the master key in person.
        let unseen = carol.check(&alice_id).await;
        assert_eq!(unseen.verdict(), IdentityVerdict::Unbound);
        assert_eq!(key_part(&unseen).accounts, KnownAccounts::None);
        assert_eq!(remembered(&unseen), None);
        assert!(!unseen.verified);
        assert_eq!(
            unseen.action(Registration::Key(&scanned.master_key)),
            ContactAction::Refuse
        );
        let unconfirmable = carol
            .identity
            .confirm_contact(&alice_id, &unseen.shown().unwrap())
            .await
            .unwrap_err();
        assert_eq!(
            code(unconfirmable),
            (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into())
        );
        // A key identity's QR code carries its current key.
        let without_key = ScannedIdentity {
            current_key: None,
            ..scanned.clone()
        };
        let error = carol
            .identity
            .verify_in_person(&alice_id, &without_key)
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput);
        let other_key = MasterKey::new("fakemasterkey-scanned");
        let wrong = ScannedIdentity {
            master_key: other_key.clone(),
            ..scanned.clone()
        };
        let wrong = carol.identity.verify_in_person(&alice_id, &wrong).await.unwrap_err();
        assert_eq!(code(wrong), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
        let verified = carol.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
        assert_eq!(verified.verdict(), IdentityVerdict::Unbound);
        assert!(verified.verified && verified.verified_in_person);
        assert_eq!(remembered(&verified), None);
        assert_eq!(verified.action(Registration::None), ContactAction::Proceed);
        assert_eq!(verified.action(Registration::Key(&other_key)), ContactAction::Ask);
        assert_eq!(carol.check(&alice_id).await, verified);
        // Only for that master key.
        setup.server.replace_identity(&alice_id).unwrap();
        let replaced = carol.check(&alice_id).await;
        assert!(!replaced.verified);
        assert_eq!(
            replaced.action(Registration::Key(replaced.master_key.as_ref().unwrap())),
            ContactAction::Refuse
        );

        // So is a new key identity before it set up cross-signing, and there
        // is no master key to verify.
        let dave = setup.phone(83);
        let new = dave
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        dave.log_in(&setup.server, &new.identity.user_id).await;
        let early = carol.check(&new.identity.user_id).await;
        assert_eq!(early.master_key, None);
        assert_eq!(early.verdict(), IdentityVerdict::Unbound);
        assert_eq!(early.action(Registration::None), ContactAction::Refuse);
        assert_eq!(early.shown(), None);
        let guess = ScannedIdentity {
            master_key: other_key,
            current_key: Some(new.identity.current_key.clone()),
        };
        let nothing = carol
            .identity
            .verify_in_person(&new.identity.user_id, &guess)
            .await
            .unwrap_err();
        assert_eq!(code(nothing), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));

        // Only a key identity's QR code carries a current key.
        let erin = setup.regular_account("erin", 84).await;
        let regular_scan = ScannedIdentity {
            current_key: scanned.current_key.clone(),
            ..erin.scan().await
        };
        let error = carol
            .identity
            .verify_in_person(&erin.user_id(), &regular_scan)
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput);
    });
}

#[test]
fn account_ids_say_what_kind_of_account_to_check() {
    let setup = Setup::new();
    block_on(async {
        let bob = setup.regular_account("bob", 85).await;
        let carol = setup.regular_account("carol", 86).await;
        let regular_check = bob.check(&carol.user_id()).await;
        assert_eq!(regular_check.kind, AccountKind::Regular);
        assert_eq!(regular_check.key_identity, None);
        assert!(regular_check.master_key.is_some());
        assert_eq!(regular_check.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(
            regular_check.action(Registration::Key(regular_check.master_key.as_ref().unwrap())),
            ContactAction::Proceed
        );
        let registered_before = MasterKey::new("fakemasterkey-registered");
        assert_eq!(
            regular_check.action(Registration::Key(&registered_before)),
            ContactAction::Ask
        );

        // Neither form (`not_a_usir_account_id`): only its server vouches
        // for it.
        let a = |n: usize| "a".repeat(n);
        for id in [
            format!("@k{}:{SERVER}", a(31)),
            format!("@k{}1:{SERVER}", a(31)),
            format!("@K{}:{SERVER}", a(32)),
            format!("@k{}:{SERVER}", "A".repeat(32)),
            format!("@u{}:{SERVER}", a(15)),
            format!("@k{}", a(32)),
            format!("@bob:{SERVER}"),
        ] {
            let check = bob.check(&UserId::new(id.clone())).await;
            assert_eq!(check.kind, AccountKind::Other, "{id}");
            assert_eq!(check.key_identity, None, "{id}");
        }
        // The form of a key identity is only a claim: the check says what
        // the account is.
        let unknown = bob.check(&UserId::new(format!("@k{}:{SERVER}", a(32)))).await;
        assert_eq!(unknown.kind, AccountKind::Key);
        assert_eq!(unknown.verdict(), IdentityVerdict::Unbound);
    });
}

#[test]
fn peer_records_are_compared_in_full() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(90).await;
        let alice_id = alice.user_id();
        let old_master_key = alice.master_key().await;
        setup.clock.advance(MINUTE);
        setup.rotate(&alice).await;
        let master_key = alice.master_key().await;
        let chain = alice.identity.chain();
        let genuine = setup.network.declaration(&alice_id);
        let record = RecordedIdentity {
            master_key: master_key.clone(),
            chain_end: end(1, &chain[1]),
            declaration_ts: declared_ts(genuine.clone()),
            updated_ts: START + 60_000,
        };
        // A rotation shown by whoever holds the retired root key: for the
        // comparisons here, any valid declaration of another chain.
        let x = setup.stranger_key(91).await;
        let other_chain = declared(&alice_id, &[chain[0].clone(), x.clone()], &master_key, START + 5);

        // The record first: the forged rotation is forked.
        let bob = setup.regular_account("bob", 92).await;
        assert_eq!(
            bob.identity.remember_peer_record(&alice_id, &record).await.unwrap(),
            RecordOutcome::Added
        );
        assert_eq!(bob.identity.remembered(&alice_id), Some(end(1, &chain[1])));
        setup.network.set_declaration(&alice_id, other_chain.clone());
        assert_eq!(valid(&bob.check(&alice_id).await).0, ChainComparison::Forked);
        setup.network.set_declaration(&alice_id, genuine.clone());
        let checked = bob.check(&alice_id).await;
        assert_eq!(valid(&checked), (ChainComparison::Same, MasterKeyBinding::Accepted));
        assert_eq!(checked.verdict(), IdentityVerdict::NoObjection);

        // A check first: what was seen first gives way to the record, and
        // the last check reads again.
        let carol = setup.regular_account("carol", 93).await;
        setup.network.set_declaration(&alice_id, other_chain.clone());
        assert_eq!(valid(&carol.check(&alice_id).await).0, ChainComparison::New);
        let mut events = carol.identity.subscribe();
        assert_eq!(
            carol.identity.remember_peer_record(&alice_id, &record).await.unwrap(),
            RecordOutcome::Replaced
        );
        assert_eq!(carol.identity.remembered(&alice_id), Some(end(1, &chain[1])));
        let reread = carol.identity.last_check(&alice_id).await.unwrap().unwrap();
        assert_eq!(valid(&reread).0, ChainComparison::Forked);
        assert_eq!(drain(&mut events), [IdentityEvent::ContactChanged(reread)]);
        setup.network.set_declaration(&alice_id, genuine.clone());
        assert_eq!(carol.check(&alice_id).await.verdict(), IdentityVerdict::NoObjection);

        // What the user confirmed on this phone stays, against a record that
        // disagrees and one that ends earlier: they are out of date.
        let dave = setup.regular_account("dave", 94).await;
        let seen = dave.check(&alice_id).await;
        dave.confirm(&seen).await;
        let other_end = RecordedIdentity {
            chain_end: end(1, &x),
            updated_ts: START + 90_000,
            ..record.clone()
        };
        assert_eq!(
            dave.identity.remember_peer_record(&alice_id, &other_end).await.unwrap(),
            RecordOutcome::Kept
        );
        let shorter = RecordedIdentity {
            chain_end: end(0, &chain[0]),
            ..record.clone()
        };
        assert_eq!(
            dave.identity.remember_peer_record(&alice_id, &shorter).await.unwrap(),
            RecordOutcome::Kept
        );
        assert_eq!(
            dave.identity.remember_peer_record(&alice_id, &record).await.unwrap(),
            RecordOutcome::Agreed
        );
        assert_eq!(dave.identity.remembered(&alice_id), Some(end(1, &chain[1])));

        // Between two records that disagree, the later one counts.
        let erin = setup.regular_account("erin", 95).await;
        let older = RecordedIdentity {
            chain_end: end(1, &x),
            declaration_ts: START + 5,
            updated_ts: START + 10,
            ..record.clone()
        };
        assert_eq!(
            erin.identity.remember_peer_record(&alice_id, &older).await.unwrap(),
            RecordOutcome::Added
        );
        assert_eq!(
            erin.identity.remember_peer_record(&alice_id, &record).await.unwrap(),
            RecordOutcome::Replaced
        );
        assert_eq!(
            erin.identity.remember_peer_record(&alice_id, &older).await.unwrap(),
            RecordOutcome::Kept
        );
        assert_eq!(erin.identity.remembered(&alice_id), Some(end(1, &chain[1])));

        // A record with another master key, registered before a reset, asks.
        let frank = setup.regular_account("frank", 96).await;
        let before_reset = RecordedIdentity {
            master_key: MasterKey::new("fakemasterkey-before"),
            declaration_ts: START,
            ..record.clone()
        };
        frank
            .identity
            .remember_peer_record(&alice_id, &before_reset)
            .await
            .unwrap();
        let asked = frank.check(&alice_id).await;
        assert_eq!(valid(&asked), (ChainComparison::Same, MasterKeyBinding::Changed));
        assert_eq!(asked.verdict(), IdentityVerdict::Changed);

        // A check, then a record from before the rotation: the record's end
        // is accepted and the rotation is one to confirm, as when the record
        // is read first.
        let before_rotation = RecordedIdentity {
            master_key: old_master_key,
            chain_end: end(0, &chain[0]),
            declaration_ts: START,
            updated_ts: START + 30_000,
        };
        let george = setup.regular_account("george", 97).await;
        assert_eq!(valid(&george.check(&alice_id).await).0, ChainComparison::New);
        assert_eq!(
            george
                .identity
                .remember_peer_record(&alice_id, &before_rotation)
                .await
                .unwrap(),
            RecordOutcome::Replaced
        );
        assert_eq!(george.identity.remembered(&alice_id), Some(end(0, &chain[0])));
        let reread = george.identity.last_check(&alice_id).await.unwrap().unwrap();
        assert_eq!(valid(&reread), (ChainComparison::Extended, MasterKeyBinding::Changed));
        assert_eq!(reread.verdict(), IdentityVerdict::Changed);
        assert_eq!(george.check(&alice_id).await, reread);
        let henry = setup.regular_account("henry", 98).await;
        assert_eq!(
            henry
                .identity
                .remember_peer_record(&alice_id, &before_rotation)
                .await
                .unwrap(),
            RecordOutcome::Added
        );
        assert_eq!(
            valid(&henry.check(&alice_id).await),
            (ChainComparison::Extended, MasterKeyBinding::Changed)
        );

        // Only key identities, and no chain longer than there can be.
        let regular_id = bob.user_id();
        let too_long = RecordedIdentity {
            chain_end: end(MAX_ROTATIONS + 1, &chain[1]),
            ..record.clone()
        };
        let far_too_long = RecordedIdentity {
            chain_end: end(u32::MAX, &chain[1]),
            ..record.clone()
        };
        for (user, record) in [
            (&regular_id, &record),
            (&alice_id, &too_long),
            (&alice_id, &far_too_long),
        ] {
            let error = frank.identity.remember_peer_record(user, record).await.unwrap_err();
            assert_eq!(error.kind, ErrorKind::InvalidInput);
        }
    });
}

#[test]
fn a_restored_phone_recognises_an_old_declaration_from_the_record() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(100).await;
        let alice_id = alice.user_id();
        let k0 = alice.identity.chain()[0].clone();
        setup.clock.advance(MINUTE);
        let alice = setup.reset_on_new_device(&alice, 101).await;
        // Bob confirmed the new master key before; his peer record keeps it
        // with the declaration's ts. His phone, restored from the server
        // only, reads the record.
        let bob = setup.regular_account("bob", 102).await;
        let record = RecordedIdentity {
            master_key: alice.master_key().await,
            chain_end: end(0, &k0),
            declaration_ts: declared_ts(setup.network.declaration(&alice_id)),
            updated_ts: START + 60_000,
        };
        assert_eq!(
            bob.identity.remember_peer_record(&alice_id, &record).await.unwrap(),
            RecordOutcome::Added
        );
        assert_eq!(
            valid(&bob.check(&alice_id).await),
            (ChainComparison::Same, MasterKeyBinding::Accepted)
        );

        // The server gives the account a master key it controls and shows a
        // declaration for it from before the recorded one, standing for the
        // one Alice made before her reset.
        let server_key = setup.server_master_key(&alice_id).await;
        setup
            .network
            .set_declaration(&alice_id, declared(&alice_id, &[k0], &server_key, START));
        let replayed = bob.check(&alice_id).await;
        assert_eq!(valid(&replayed), (ChainComparison::Same, MasterKeyBinding::Replayed));
        assert_eq!(replayed.verdict(), IdentityVerdict::Warning);
    });
}

#[test]
fn the_root_id_on_another_account_is_only_recognised() {
    let setup = Setup::new();
    block_on(async {
        let hs2 = FakeMatrix::new(OTHER_SERVER);
        let alice = setup.key_account(110).await;
        let alice_id = alice.user_id();
        let k0 = alice.identity.chain()[0].clone();
        let bob = setup.federated_account("bob", 111, &hs2).await;
        bob.check(&alice_id).await;

        // Alice opens an account on another server with the same key.
        // Afterwards another phone of her old account declares it once more.
        setup.clock.advance(MINUTE);
        let moved = setup.key_account_on(&hs2, OTHER_SERVER, 110).await;
        let moved_id = moved.user_id();
        assert_eq!(root_id_of(&moved_id), root_id_of(&alice_id));
        setup.network.set_declaration(
            &alice_id,
            declared(
                &alice_id,
                std::slice::from_ref(&k0),
                &alice.master_key().await,
                START + 1,
            ),
        );
        let mut events = bob.identity.subscribe();

        // Bob's phone checks the old account again first, then recognises
        // the root ID and asks. The old account's later declaration does not
        // matter: master keys and their ts are remembered per account.
        let recognised = bob.check(&moved_id).await;
        assert_eq!(valid(&recognised), (ChainComparison::Same, MasterKeyBinding::New));
        assert_eq!(
            key_part(&recognised).accounts,
            KnownAccounts::Others {
                accounts: vec![alice_id.clone()],
                rechecked: true,
            }
        );
        assert_eq!(recognised.verdict(), IdentityVerdict::Changed);
        let rechecked = bob.identity.last_check(&alice_id).await.unwrap().unwrap();
        assert_eq!(
            key_part(&rechecked).declaration,
            DeclarationStatus::Valid {
                chain: ChainComparison::Same,
                presented: end(0, &k0),
                ts: START + 1,
                master_key: MasterKeyBinding::Accepted,
            }
        );

        let confirmed = bob.confirm(&recognised).await;
        assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(
            key_part(&confirmed).accounts,
            KnownAccounts::This {
                others: vec![alice_id.clone()],
            }
        );
        // The old account is unchanged, and also one the root ID is known
        // from.
        let old = bob.check(&alice_id).await;
        assert_eq!(valid(&old), (ChainComparison::Same, MasterKeyBinding::Accepted));
        assert_eq!(old.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(
            key_part(&old).accounts,
            KnownAccounts::This {
                others: vec![moved_id.clone()],
            }
        );

        assert_eq!(
            drain(&mut events),
            [
                IdentityEvent::ContactChanged(rechecked),
                confirmation(
                    &moved_id,
                    &moved.master_key().await,
                    Some(end(0, &k0)),
                    Some(START),
                    false
                ),
                IdentityEvent::ContactChanged(old),
            ]
        );

        // When the old account's server cannot be reached, Carol's phone
        // says that it could not check it again.
        let carol = setup.federated_account("carol", 112, &hs2).await;
        carol.check(&alice_id).await;
        setup.network.set_reachable(SERVER, false);
        let unsure = carol.check(&moved_id).await;
        assert_eq!(
            key_part(&unsure).accounts,
            KnownAccounts::Others {
                accounts: vec![alice_id.clone()],
                rechecked: false,
            }
        );
        assert_eq!(unsure.verdict(), IdentityVerdict::Changed);

        // Nor when the old account's check is a warning: the server withholds
        // its declaration from Dave's phone.
        setup.network.set_reachable(SERVER, true);
        let dave = setup.federated_account("dave", 113, &hs2).await;
        dave.check(&alice_id).await;
        setup.network.set_declaration(&alice_id, None);
        let withheld = dave.check(&moved_id).await;
        assert_eq!(
            key_part(&withheld).accounts,
            KnownAccounts::Others {
                accounts: vec![alice_id.clone()],
                rechecked: false,
            }
        );
        assert_eq!(withheld.verdict(), IdentityVerdict::Changed);
        let old_for_dave = dave.identity.last_check(&alice_id).await.unwrap().unwrap();
        assert_eq!(old_for_dave.verdict(), IdentityVerdict::Warning);
    });
}

#[test]
fn a_retired_key_on_another_account_warns_whoever_saw_the_rotation() {
    let setup = Setup::new();
    block_on(async {
        let hs2 = FakeMatrix::new(OTHER_SERVER);
        let alice = setup.key_account(120).await;
        let alice_id = alice.user_id();
        let k0 = alice.identity.chain()[0].clone();
        let bob = setup.federated_account("bob", 121, &hs2).await;
        let carol = setup.federated_account("carol", 122, &hs2).await;
        let dave = setup.federated_account("dave", 123, &hs2).await;
        for contact in [&bob, &carol, &dave] {
            contact.check(&alice_id).await;
        }

        // Alice rotates because her root key leaked. Bob confirms the
        // rotation; Carol and Dave have not looked since.
        setup.clock.advance(MINUTE);
        setup.rotate(&alice).await;
        let rotated = bob.check(&alice_id).await;
        bob.confirm(&rotated).await;

        // Whoever holds the root key registers it on another server.
        let mallory = setup.key_account_on(&hs2, OTHER_SERVER, 120).await;
        let mallory_id = mallory.user_id();
        let bob_sees = bob.check(&mallory_id).await;
        assert_eq!(valid(&bob_sees).0, ChainComparison::Shorter);
        assert_eq!(bob_sees.verdict(), IdentityVerdict::Warning);
        // Carol's phone checks Alice's account again first and sees the
        // rotation there, so the retired key is shorter for her too.
        let carol_sees = carol.check(&mallory_id).await;
        assert_eq!(valid(&carol_sees).0, ChainComparison::Shorter);
        assert_eq!(carol_sees.verdict(), IdentityVerdict::Warning);
        let alice_for_carol = carol.identity.last_check(&alice_id).await.unwrap().unwrap();
        assert_eq!(alice_for_carol.verdict(), IdentityVerdict::Changed);

        // There they rotate to a key of their own (put into the profile: the
        // fake's phones with the same seed draw the same next key). For Dave,
        // who has not confirmed Alice's rotation, one look at that account
        // makes the two rotations a dispute: Alice's own account is refused
        // until he verifies her in person.
        let x = setup.stranger_key(125).await;
        setup.network.set_declaration(
            &mallory_id,
            declared(&mallory_id, &[k0, x], &mallory.master_key().await, START + 5),
        );
        let dave_sees = dave.check(&mallory_id).await;
        assert_eq!(valid(&dave_sees).0, ChainComparison::Forked);
        let alice_for_dave = dave.check(&alice_id).await;
        assert_eq!(valid(&alice_for_dave).0, ChainComparison::Forked);
        assert_eq!(alice_for_dave.action(Registration::None), ContactAction::Refuse);
        let refused = dave
            .identity
            .confirm_contact(&alice_id, &alice_for_dave.shown().unwrap())
            .await
            .unwrap_err();
        assert_eq!(code(refused), (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into()));
        let verified = dave
            .identity
            .verify_in_person(&alice_id, &alice.scan().await)
            .await
            .unwrap();
        assert_eq!(verified.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(dave.check(&mallory_id).await.verdict(), IdentityVerdict::Warning);
        // Bob, who confirmed, sees only that account forked.
        assert_eq!(valid(&bob.check(&mallory_id).await).0, ChainComparison::Forked);
        assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::NoObjection);
    });
}

#[test]
fn a_profile_that_cannot_be_fetched_is_not_a_missing_declaration() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(130).await;
        let alice_id = alice.user_id();
        let bob = setup.regular_account("bob", 131).await;
        let carol = setup.regular_account("carol", 132).await;
        let first = bob.check(&alice_id).await;
        let mut events = bob.identity.subscribe();

        setup.network.set_reachable(SERVER, false);
        let error = bob.identity.check_contact(&alice_id).await.unwrap_err();
        assert_eq!(code(error), (ErrorKind::Network, client_codes::NETWORK.into()));
        let last = bob.identity.last_check(&alice_id).await.unwrap().unwrap();
        assert_eq!(last.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(remembered(&last), remembered(&first));
        // Alice's phone can neither check nor publish its declaration.
        for error in [
            alice.identity.check_own_declaration().await.unwrap_err(),
            alice.identity.publish_declaration().await.unwrap_err(),
        ] {
            assert_eq!(error.kind, ErrorKind::Network);
        }
        // Regular accounts have no declaration to fetch.
        assert_eq!(bob.check(&carol.user_id()).await.kind, AccountKind::Regular);

        setup.network.set_reachable(SERVER, true);
        assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::NoObjection);
        assert!(drain(&mut events).is_empty());
    });
}

#[test]
fn verifying_in_person_is_the_way_past_a_wrong_memory() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(140).await;
        let alice_id = alice.user_id();
        let k0 = alice.identity.chain()[0].clone();
        // Bob first sees a rotation shown by whoever holds Alice's root key,
        // with the server, for a master key it controls: at a first sight
        // nothing can tell.
        let server_key = setup.server_master_key(&alice_id).await;
        let x = setup.stranger_key(141).await;
        let other_rotation = [k0.clone(), x];
        setup
            .network
            .set_declaration(&alice_id, declared(&alice_id, &other_rotation, &server_key, START + 1));
        let bob = setup.regular_account("bob", 142).await;
        assert_eq!(valid(&bob.check(&alice_id).await).0, ChainComparison::New);

        // Alice's phone holds the account's master key no longer, but says
        // first that her key has leaked. She rotates, with a new master key:
        // her declaration is forked, and cannot be confirmed.
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Leaked
        );
        let alice = setup.on_a_new_phone(&alice, 143).await;
        setup.rotate(&alice).await;
        let genuine = setup.network.declaration(&alice_id);
        let real = bob.check(&alice_id).await;
        assert_eq!(valid(&real).0, ChainComparison::Forked);
        let refused = bob
            .identity
            .confirm_contact(&alice_id, &real.shown().unwrap())
            .await
            .unwrap_err();
        assert_eq!(code(refused), (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into()));

        // Scanning another master key, or without a valid declaration, ends
        // nothing.
        let scanned = alice.scan().await;
        let other_key = ScannedIdentity {
            master_key: MasterKey::new("fakemasterkey-scanned"),
            ..scanned.clone()
        };
        let mismatch = bob.identity.verify_in_person(&alice_id, &other_key).await.unwrap_err();
        assert_eq!(code(mismatch), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
        setup.network.set_declaration(&alice_id, None);
        let missing = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap_err();
        assert_eq!(code(missing), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
        assert_eq!(bob.identity.remembered(&alice_id), Some(end(1, &other_rotation[1])));

        // On Alice's own declaration, what is remembered starts again from
        // what was verified.
        setup.network.set_declaration(&alice_id, genuine);
        let verified = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
        assert_eq!(valid(&verified), (ChainComparison::Same, MasterKeyBinding::Accepted));
        assert_eq!(remembered(&verified), Some(end(1, &alice.identity.chain()[1])));
        // The other rotation, shown again for another master key the server
        // controls, warns now.
        let server_key = setup.server_master_key(&alice_id).await;
        setup
            .network
            .set_declaration(&alice_id, declared(&alice_id, &other_rotation, &server_key, START + 2));
        assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::Warning);
    });
}

#[test]
fn a_rotation_is_declared_only_after_cross_signing_is_reset() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(165).await;
        let alice_id = alice.user_id();
        let master_key = alice.master_key().await;
        let k0 = alice.identity.chain()[0].clone();
        let bob = setup.regular_account("bob", 166).await;
        let carol = setup.regular_account("carol", 167).await;
        bob.check(&alice_id).await;
        carol.check(&alice_id).await;
        let before = setup.network.declaration(&alice_id);

        // Halfway through a rotation: the key is rotated, cross-signing is
        // not reset yet, and contacts still see the shorter chain.
        setup.clock.advance(MINUTE);
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::NotReset
        );
        let refused = alice.identity.publish_declaration().await.unwrap_err();
        assert_eq!(
            code(refused),
            (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
        );
        assert_eq!(setup.network.declaration(&alice_id), before);
        assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::NoObjection);

        // Whoever holds the retired root key and, from the same leak, the
        // master key's private key can sign a longer chain for it then: never
        // one Alice's app declares, so it warns Carol and cannot be
        // confirmed.
        let x = setup.stranger_key(168).await;
        let other_rotation = [k0.clone(), x];
        setup
            .network
            .set_declaration(&alice_id, declared(&alice_id, &other_rotation, &master_key, START + 1));
        let not_reset = carol.check(&alice_id).await;
        assert_eq!(
            valid(&not_reset),
            (ChainComparison::Extended, MasterKeyBinding::Accepted)
        );
        assert_eq!(not_reset.verdict(), IdentityVerdict::Warning);
        assert_eq!(not_reset.action(Registration::Key(&master_key)), ContactAction::Refuse);
        let unconfirmable = carol
            .identity
            .confirm_contact(&alice_id, &not_reset.shown().unwrap())
            .await
            .unwrap_err();
        assert_eq!(
            code(unconfirmable),
            (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into())
        );

        // Alice's app resets cross-signing and declares the longer chain with
        // the new master key: one change Bob is asked about. The old master
        // key binds nothing any more.
        setup.go_on_with_rotation(&alice).await;
        let k1 = alice.identity.chain()[1].clone();
        let rotated = bob.check(&alice_id).await;
        assert_eq!(valid(&rotated), (ChainComparison::Extended, MasterKeyBinding::Changed));
        assert_eq!(rotated.verdict(), IdentityVerdict::Changed);
        let confirmed = bob.confirm(&rotated).await;
        assert_eq!(remembered(&confirmed), Some(end(1, &k1)));
        setup
            .network
            .set_declaration(&alice_id, declared(&alice_id, &other_rotation, &master_key, START + 2));
        assert_eq!(reason(&bob.check(&alice_id).await), "master_key_mismatch");
    });
}

/// A phone lost between steps 3 and 5 of a rotation. One restored with the
/// new mnemonic finds its chain in the transition secret and nothing else
/// under its seed's key: it takes no old key over, reads no record that
/// whoever holds the old seed could have sealed, and finishes the rotation
/// with keys of its own.
#[test]
fn a_phone_restored_halfway_finishes_the_rotation() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(185).await;
        let alice_id = alice.user_id();
        alice.identity.set_up_record_key().await.unwrap();
        // Whoever holds the old seed has the old record key too: in the
        // fake, another phone with that seed.
        let holder = setup.phone(186);
        holder.log_in(&setup.server, &alice_id).await;
        holder.identity.copy_key_identity_from(&alice.identity);
        let room = RoomId::new("!dm:hs1.usir.test");
        let record = json!({ "v": 1, "room_id": room.as_str(), "forged": true });
        let forged_record = holder.identity.seal(CTX, &room, &record).await.unwrap();
        assert_eq!(
            alice.identity.unseal(CTX, &room, &forged_record).await.unwrap(),
            Unsealed::Record(record.clone())
        );

        let new = alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        let chain = alice.identity.chain();
        let restored = setup.restored(&alice_id, new.mnemonic.expose(), 187).await;
        assert_eq!(restored.identity.chain(), chain);
        assert_eq!(
            restored.identity.own_key_identity().await.unwrap(),
            Some(new.identity.clone())
        );
        assert_eq!(
            restored.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::NotHeld
        );
        let unread = restored.identity.unseal(CTX, &room, &forged_record).await.unwrap_err();
        assert_eq!(code(unread), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
        let early = restored.identity.set_up_record_key().await.unwrap_err();
        assert_eq!(
            code(early),
            (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
        );

        setup.go_on_with_rotation(&restored).await;
        restored.identity.set_up_record_key().await.unwrap();
        restored.identity.finish_rotation().unwrap();
        assert_eq!(
            restored.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );
        assert_eq!(
            setup.network.declaration(&alice_id),
            declared(&alice_id, &chain, &restored.master_key().await, START)
        );
        assert_eq!(
            restored.identity.unseal(CTX, &room, &forged_record).await.unwrap(),
            Unsealed::Unreadable
        );
        let resealed = restored.identity.seal(CTX, &room, &record).await.unwrap();
        assert_eq!(
            restored.identity.unseal(CTX, &room, &resealed).await.unwrap(),
            Unsealed::Record(record)
        );

        // The lost phone turns up again: another one reset cross-signing.
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::NotHeld
        );
    });
}

/// Where a phone restored with the current mnemonic finds its chain, in
/// this order: the secret of a finished rotation and the transition secret
/// of one under way, both under its own seed's key, and the declaration that
/// its key signed, whatever master key that binds. What does not read counts
/// as missing. The root key needs none of them.
#[test]
fn a_restored_phone_finds_its_chain() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(188).await;
        let alice_id = alice.user_id();
        let root_mnemonic = alice.mnemonic.clone().unwrap();
        let phone = setup.phone(189);
        phone.log_in(&setup.server, &alice_id).await;
        let restore = |mnemonic: &str| {
            let identity = setup.provider(&phone.matrix, 1);
            let own = identity.restore_rotated_key_identity(mnemonic).unwrap();
            assert_eq!(own.is_some(), !identity.chain().is_empty());
            own.map(|_| identity.chain())
        };
        let shorter = setup.network.declaration(&alice_id);
        setup.network.set_declaration(&alice_id, None);
        assert_eq!(restore(&root_mnemonic), Some(alice.identity.chain()));

        let mnemonic = setup.rotate(&alice).await;
        let chain = alice.identity.chain();
        let key = seed_key(&chain);
        let kept = Some(FakeSecret::Chain(chain.clone()));
        let spoiled = Some(FakeSecret::Unreadable);
        let current = setup.network.declaration(&alice_id);
        let for_another_key = declared(&alice_id, &chain, &MasterKey::new("fakemasterkey-other"), START + 5);
        let not_a_chain = Some(FakeDeclaration::Invalid {
            reason: "chain_broken".into(),
        });
        for (identity_chain, key_rotation, declaration, found) in [
            (&kept, &None, &None, true),
            (&kept, &spoiled, &shorter, true),
            (&None, &kept, &None, true),
            (&spoiled, &kept, &shorter, true),
            (&None, &None, &current, true),
            (&spoiled, &spoiled, &for_another_key, true),
            (&None, &None, &shorter, false),
            (&spoiled, &spoiled, &not_a_chain, false),
            (&None, &None, &None, false),
        ] {
            let show = |name, secret: &Option<FakeSecret>| {
                setup.network.show_secret(&alice_id, &key, name, secret.clone());
            };
            show(FakeSecretName::IdentityChain, identity_chain);
            show(FakeSecretName::KeyRotation, key_rotation);
            setup.network.set_declaration(&alice_id, declaration.clone());
            assert_eq!(
                restore(&mnemonic),
                found.then(|| chain.clone()),
                "{identity_chain:?} {key_rotation:?} {declaration:?}"
            );
        }

        // A phone that already holds a key identity is not restored over.
        let held = alice.identity.restore_rotated_key_identity(&mnemonic).unwrap_err();
        assert_eq!(code(held), (ErrorKind::Conflict, codes::KEY_IDENTITY_EXISTS.into()));
    });
}

/// The first steps of a rotation write nothing under the key in use: until
/// the server accepts it, the account's other phones go on as before, and
/// what they publish does not touch the new chain.
#[test]
fn a_rotation_under_way_changes_nothing_for_the_phones_on_the_old_key() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(250).await;
        let alice_id = alice.user_id();
        let mnemonic = setup.rotate(&alice).await;
        alice.identity.set_up_record_key().await.unwrap();
        alice.identity.finish_rotation().unwrap();
        let secret = passphrase("the passphrase of the second seed");
        alice.matrix.enable_recovery(&secret).await.unwrap();
        let second = setup.restored(&alice_id, &mnemonic, 251).await;
        second.matrix.recover(&secret).await.unwrap();
        assert_eq!(
            second.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );
        let old_key = seed_key(&alice.identity.chain());
        let under_the_old_key = || FakeSecretName::ALL.map(|name| setup.network.secret(&alice_id, &old_key, name));
        let before = under_the_old_key();

        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        assert_eq!(under_the_old_key(), before);
        let new_key = seed_key(&alice.identity.chain());
        let transition = setup.network.secret(&alice_id, &new_key, FakeSecretName::KeyRotation);
        assert_eq!(transition, Some(FakeSecret::Chain(alice.identity.chain())));
        assert_eq!(
            second.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );
        // It never signed a declaration itself, and still signs one.
        setup.network.set_declaration(&alice_id, None);
        assert_eq!(
            second.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Outdated
        );
        second.identity.publish_declaration().await.unwrap();
        assert_eq!(
            second.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );
        assert_eq!(under_the_old_key(), before);
        assert_eq!(
            setup.network.secret(&alice_id, &new_key, FakeSecretName::KeyRotation),
            transition
        );
    });
}

/// A server that hides the declaration and everything in secret storage
/// does not make a phone in use reset cross-signing, which every contact
/// would be asked about: the phone writes the declaration it signed last
/// again. A phone that signed none cannot tell this from a rotation that
/// stopped halfway.
#[test]
fn hiding_everything_makes_no_phone_in_use_reset() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(252).await;
        let alice_id = alice.user_id();
        let shorter = setup.network.declaration(&alice_id);
        let mnemonic = setup.rotate(&alice).await;
        let secret = passphrase("the passphrase of the second seed");
        alice.matrix.enable_recovery(&secret).await.unwrap();
        let restored = setup.restored(&alice_id, &mnemonic, 253).await;
        restored.matrix.recover(&secret).await.unwrap();
        let genuine = setup.network.declaration(&alice_id);

        let key = seed_key(&alice.identity.chain());
        for name in FakeSecretName::ALL {
            setup.network.show_secret(&alice_id, &key, name, None);
        }
        let failing = Some(FakeDeclaration::Invalid {
            reason: "malformed".into(),
        });
        for shown in [None, shorter, failing] {
            setup.network.set_declaration(&alice_id, shown.clone());
            assert_eq!(
                restored.identity.check_own_declaration().await.unwrap(),
                OwnDeclaration::NotReset,
                "{shown:?}"
            );
            let refused = restored.identity.publish_declaration().await.unwrap_err();
            assert_eq!(
                code(refused),
                (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
            );
            assert_eq!(
                alice.identity.check_own_declaration().await.unwrap(),
                OwnDeclaration::Outdated,
                "{shown:?}"
            );
            alice.identity.publish_declaration().await.unwrap();
            assert_eq!(setup.network.declaration(&alice_id), genuine);
            assert_eq!(
                restored.identity.check_own_declaration().await.unwrap(),
                OwnDeclaration::Published
            );
        }
    });
}

/// The record key from before a rotation counts as none, in secret storage
/// and on the phone that kept it: it seals and opens nothing any more, and
/// never goes back into secret storage (important 2 of the review of the
/// rotation's design).
#[test]
fn the_record_key_from_before_a_rotation_counts_as_none() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(260).await;
        let alice_id = alice.user_id();
        let room = RoomId::new("!dm:hs1.usir.test");
        let record = json!({ "v": 1, "room_id": room.as_str() });
        alice.identity.set_up_record_key().await.unwrap();
        let old = alice.identity.seal(CTX, &room, &record).await.unwrap();

        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        for error in [
            alice.identity.seal(CTX, &room, &record).await.unwrap_err(),
            alice.identity.unseal(CTX, &room, &old).await.unwrap_err(),
        ] {
            assert_eq!(code(error), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
        }
        // The new one comes after the reset: the devices signed with the old
        // keys would get it.
        let early = alice.identity.set_up_record_key().await.unwrap_err();
        assert_eq!(
            code(early),
            (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
        );
        setup.go_on_with_rotation(&alice).await;
        alice.identity.set_up_record_key().await.unwrap();
        let new = alice.identity.seal(CTX, &room, &record).await.unwrap();
        assert_ne!(new["kid"], old["kid"]);
        assert_eq!(
            alice.identity.unseal(CTX, &room, &old).await.unwrap(),
            Unsealed::Unreadable
        );

        // The server hides the new one. Set up again, the phone writes back
        // the one it kept, which is of this key.
        let key = seed_key(&alice.identity.chain());
        setup
            .network
            .show_secret(&alice_id, &key, FakeSecretName::RecordKey, None);
        let hidden = alice.identity.unseal(CTX, &room, &new).await.unwrap_err();
        assert_eq!(code(hidden), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
        alice.identity.set_up_record_key().await.unwrap();
        assert_eq!(
            alice.identity.unseal(CTX, &room, &new).await.unwrap(),
            Unsealed::Record(record.clone())
        );

        // The next rotation, whose record key another phone makes. A phone
        // that could not open secret storage would wait for it, not use the
        // one it kept from before.
        setup.rotate(&alice).await;
        let second = setup.phone(261);
        second.log_in(&setup.server, &alice_id).await;
        second.identity.copy_key_identity_from(&alice.identity);
        second.identity.set_up_record_key().await.unwrap();
        alice.identity.set_record_key_available(false);
        for error in [
            alice.identity.seal(CTX, &room, &record).await.unwrap_err(),
            alice.identity.unseal(CTX, &room, &new).await.unwrap_err(),
        ] {
            assert_eq!(code(error), (ErrorKind::NotFound, codes::RECORD_KEY_PENDING.into()));
        }
    });
}

/// From when the server accepts a rotation until the reset, whoever holds
/// the old seed has the user-signing key of the phone that rotates too: what
/// it signed does not count then. What the user verified in person on that
/// phone does.
#[test]
fn no_user_signature_counts_halfway_through_a_rotation() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(262).await;
        let crypto = Turned::new(&alice.matrix, true);
        let identity = FakeIdentity::with_gateways(
            &setup.network,
            Arc::new(alice.matrix.clone()),
            crypto,
            setup.clock.clone(),
            Arc::new(SeededRng::new(263)),
        );
        identity.copy_key_identity_from(&alice.identity);
        let bob_id = setup.regular_account("bob", 264).await.user_id();
        let carol = setup.regular_account("carol", 265).await;
        let carol_id = carol.user_id();
        identity.verify_in_person(&carol_id, &carol.scan().await).await.unwrap();
        let signed = identity.check_contact(&bob_id).await.unwrap();
        assert!(signed.verified && !signed.verified_in_person);
        assert_eq!(signed.action(Registration::Lost), ContactAction::Proceed);

        identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        for check in [
            identity.last_check(&bob_id).await.unwrap().unwrap(),
            identity.check_contact(&bob_id).await.unwrap(),
        ] {
            assert!(!check.verified);
            assert_eq!(check.action(Registration::Lost), ContactAction::Ask);
        }
        assert!(identity.check_contact(&carol_id).await.unwrap().verified);

        let made = setup.reset_cross_signing(&alice).await;
        identity.store_cross_signing_keys(&made).await.unwrap();
        assert!(identity.check_contact(&bob_id).await.unwrap().verified);
    });
}

/// The phone in use that rotates its key, with the account as the server
/// shows it, and all that the server ever saw of the account.
struct Replay {
    setup: Setup,
    user_id: UserId,
    identity: FakeIdentity,
    crypto: Arc<Turned>,
    /// The session of a phone restored with the current mnemonic.
    restored: FakeMatrixClient,
    mnemonic: String,
    /// Every master key the account had, with the number of keys of the
    /// chain it was made for. The phone in use holds the last one.
    master_keys: Vec<(MasterKey, usize)>,
    /// Every declaration the profile showed.
    declarations: Vec<Option<FakeDeclaration>>,
    /// Records sealed with every record key the account had, with the number
    /// of keys of its chain then.
    sealed: Vec<(Value, usize)>,
    /// A key of whoever holds the retired keys.
    stranger: IdentityPublicKey,
    /// How many combinations were looked at.
    looked_at: usize,
}

const DM: &str = "!dm:hs1.usir.test";

impl Replay {
    async fn new() -> Self {
        let setup = Setup::new();
        let stranger = setup.stranger_key(270).await;
        let phone = setup.key_account(271).await;
        let user_id = phone.user_id();
        let crypto = Turned::new(&phone.matrix, false);
        let identity = FakeIdentity::with_gateways(
            &setup.network,
            Arc::new(phone.matrix.clone()),
            crypto.clone(),
            setup.clock.clone(),
            Arc::new(SeededRng::new(272)),
        );
        identity.copy_key_identity_from(&phone.identity);
        let restored = setup.phone(273);
        restored.log_in(&setup.server, &user_id).await;
        let mut replay = Self {
            master_keys: vec![(phone.master_key().await, 1)],
            declarations: vec![None, setup.network.declaration(&user_id)],
            sealed: Vec::new(),
            setup,
            user_id,
            identity,
            crypto,
            restored: restored.matrix,
            mnemonic: phone.mnemonic.clone().unwrap(),
            stranger,
            looked_at: 0,
        };
        replay.set_up_record_key().await;
        replay
    }

    async fn rotate(&mut self) {
        let new = self.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        self.mnemonic = new.mnemonic.expose().to_owned();
    }

    /// The phone resets the account's cross-signing, and has written down
    /// the master key it made.
    fn reset_cross_signing(&mut self) -> MasterKey {
        let new = MasterKey::new(format!("fakemasterkey-reset{}", self.master_keys.len()));
        self.crypto.turn(&new, Some(&new));
        self.master_keys.push((new.clone(), self.identity.chain().len()));
        new
    }

    async fn publish(&mut self) {
        self.identity.publish_declaration().await.unwrap();
        self.declarations.push(self.setup.network.declaration(&self.user_id));
    }

    async fn set_up_record_key(&mut self) {
        self.identity.set_up_record_key().await.unwrap();
        let record = json!({ "v": 1, "room_id": DM });
        let sealed = self.identity.seal(CTX, &RoomId::new(DM), &record).await.unwrap();
        self.sealed.push((sealed, self.identity.chain().len()));
    }

    /// Everything the server can show under the key of the current seed:
    /// for each secret none, a spoiled one, or any value ever written there.
    fn shows(&self) -> Vec<Vec<(FakeSecretName, Option<FakeSecret>)>> {
        let key = seed_key(&self.identity.chain());
        let written = self.setup.network.written_secrets(&self.user_id);
        let mut shows = vec![Vec::new()];
        for name in FakeSecretName::ALL {
            let mut values = vec![None, Some(FakeSecret::Unreadable)];
            for (_, _, secret) in written.iter().filter(|(k, n, _)| *k == key && *n == name) {
                if !values.contains(&Some(secret.clone())) {
                    values.push(Some(secret.clone()));
                }
            }
            shows = shows
                .iter()
                .flat_map(|show| {
                    values
                        .iter()
                        .map(|value| [show.clone(), vec![(name, value.clone())]].concat())
                })
                .collect();
        }
        shows
    }

    /// The server shows every combination of what it has, to the phone in
    /// use and to one restored with the current mnemonic. What each does
    /// then has to hold what the test says. Leaves everything as it was.
    async fn look_at_every_replay(&mut self, step: &str) {
        let network = self.setup.network.lock().clone();
        let (own, kept) = {
            let device = self.identity.lock();
            (device.own.clone(), device.kept_record_key.clone())
        };
        let chain = self.identity.chain();
        let held = self.master_keys.last().unwrap().0.clone();
        for show in self.shows() {
            for (master_key, _) in self.master_keys.clone() {
                // Whoever holds a retired key and that master key signed a
                // chain of their own.
                let mut declarations = self.declarations.clone();
                if let Some((_, retired)) = chain.split_last().filter(|(_, retired)| !retired.is_empty()) {
                    let fork = [retired, std::slice::from_ref(&self.stranger)].concat();
                    declarations.push(declared(&self.user_id, &fork, &master_key, START + 1));
                }
                for declaration in declarations {
                    for in_use in [true, false] {
                        *self.setup.network.lock() = network.clone();
                        for (name, secret) in &show {
                            self.setup
                                .network
                                .show_secret(&self.user_id, &seed_key(&chain), *name, secret.clone());
                        }
                        self.setup.network.set_declaration(&self.user_id, declaration.clone());
                        let context = format!("{step}: {show:?} {master_key:?} {declaration:?} in use: {in_use}");
                        if in_use {
                            self.crypto.turn(&master_key, Some(&held));
                            self.use_phone(&self.identity, &master_key, &context).await;
                            let mut device = self.identity.lock();
                            (device.own, device.kept_record_key) = (own.clone(), kept.clone());
                        } else {
                            self.use_restored_phone(&show, &master_key, &context).await;
                        }
                        self.looked_at += 1;
                    }
                }
            }
        }
        *self.setup.network.lock() = network;
        self.crypto.turn(&held, Some(&held));
    }

    /// A phone restored with the current mnemonic, which takes what the
    /// server shows: its chain, or nothing, and the private keys that are
    /// under its seed's key.
    async fn use_restored_phone(
        &self,
        show: &[(FakeSecretName, Option<FakeSecret>)],
        master_key: &MasterKey,
        context: &str,
    ) {
        let crypto = Turned::new(&self.restored, false);
        let held = show.iter().find_map(|(_, secret)| match secret {
            Some(FakeSecret::MasterKey(held)) => Some(held),
            _ => None,
        });
        crypto.turn(master_key, held);
        let identity = FakeIdentity::with_gateways(
            &self.setup.network,
            Arc::new(self.restored.clone()),
            crypto,
            self.setup.clock.clone(),
            Arc::new(SeededRng::new(274)),
        );
        if identity.restore_rotated_key_identity(&self.mnemonic).unwrap().is_some() {
            assert_eq!(identity.chain(), self.identity.chain(), "{context}");
            self.use_phone(&identity, master_key, context).await;
        }
    }

    /// What a phone does by itself with what the server shows: it checks its
    /// declaration, publishes, sets up the record key, and reads and writes
    /// a record.
    async fn use_phone(&self, identity: &FakeIdentity, master_key: &MasterKey, context: &str) {
        let chain = identity.chain();
        let room = RoomId::new(DM);
        let made_for = |master_key: &MasterKey| self.master_keys.iter().find(|(key, _)| key == master_key).unwrap().1;
        // Whether cross-signing was reset for this chain, and the new keys
        // put under its key.
        let was_reset = self
            .setup
            .network
            .written_secrets(&self.user_id)
            .iter()
            .any(|(key, name, _)| *key == seed_key(&chain) && *name == FakeSecretName::MasterKey);

        // The declaration of whoever holds a retired key is said to be one,
        // whether this phone can publish or not.
        let own = identity.check_own_declaration().await.unwrap();
        let fork = match self.setup.network.declaration(&self.user_id) {
            Some(FakeDeclaration::Signed {
                chain: declared,
                master_key: bound,
                ..
            }) if declared.contains(&self.stranger) => Some(OwnDeclaration::Foreign {
                names_master_key: bound == *master_key,
            }),
            _ => None,
        };
        let published = identity.publish_declaration().await;
        match (&fork, &own) {
            (Some(foreign), _) => assert_eq!(own, *foreign, "{context}"),
            (None, OwnDeclaration::NotReset | OwnDeclaration::NotHeld) => {
                assert!(published.is_err(), "{context}: {own:?}");
            }
            (None, OwnDeclaration::Published | OwnDeclaration::Outdated) => {
                assert!(published.is_ok(), "{context}: {own:?} {published:?}");
            }
            (None, _) => panic!("{context}: {own:?}"),
        }
        assert!(was_reset || published.is_err(), "{context}: {own:?}");
        if published.is_ok() {
            // No master key from before the chain is ever declared with it.
            assert_eq!(made_for(master_key), chain.len(), "{context}");
            let shown = self.setup.network.declaration(&self.user_id);
            let Some(FakeDeclaration::Signed {
                chain: declared,
                master_key: bound,
                ..
            }) = shown
            else {
                panic!("{context}: {shown:?}");
            };
            assert_eq!((&declared, &bound), (&chain, master_key), "{context}");
        }

        let set_up = identity.set_up_record_key().await;
        assert!(was_reset || set_up.is_err(), "{context}");
        let record = json!({ "v": 1, "room_id": DM });
        let sealed = identity.seal(CTX, &room, &record).await;
        assert_eq!(sealed.is_ok(), set_up.is_ok(), "{context}: {set_up:?} {sealed:?}");
        for (old, _) in self.sealed.iter().filter(|(_, keys)| *keys < chain.len()) {
            // A record key from before the chain seals and opens nothing.
            assert!(
                sealed.as_ref().is_ok_and(|sealed| sealed["kid"] != old["kid"]) || sealed.is_err(),
                "{context}"
            );
            assert!(
                !matches!(
                    identity.unseal(CTX, &room, old).await,
                    Ok(Unsealed::Record(_) | Unsealed::OtherRecordKey)
                ),
                "{context}"
            );
        }

        // Nothing goes from under one key to under another.
        let written = self.setup.network.written_secrets(&self.user_id);
        for (key, name, secret) in &written {
            let twice = written
                .iter()
                .any(|(other_key, _, other)| other == secret && other_key != key);
            assert!(!twice, "{context}: {name:?} {secret:?}");
        }
    }
}

/// What the server can do with account data: show any earlier value of a
/// secret again, spoil it, or hide it, name by name, with any master key the
/// account had and any declaration its profile had. After every step of two
/// rotations, also where the reset is made twice, neither the phone that
/// rotates nor one restored with the new mnemonic declares its chain with a
/// master key from before it, uses a record key from before it, or puts
/// either under its seed's key (T12 and T28 of the threat model).
#[test]
fn whatever_the_server_shows_nothing_from_before_a_rotation_is_used() {
    block_on(async {
        let mut replay = Replay::new().await;
        for _ in 0..2 {
            replay.rotate().await;
            replay.look_at_every_replay("rotated").await;
            // The second time after the answer of the first got lost.
            for time in ["first", "second"] {
                let made = replay.reset_cross_signing();
                replay.look_at_every_replay(&format!("{time} reset")).await;
                replay.identity.store_cross_signing_keys(&made).await.unwrap();
                replay.look_at_every_replay(&format!("{time} reset, keys stored")).await;
            }
            replay.publish().await;
            replay.look_at_every_replay("published").await;
            replay.set_up_record_key().await;
            replay.look_at_every_replay("record key made").await;
            replay.identity.finish_rotation().unwrap();
            replay.look_at_every_replay("finished").await;
        }
        assert!(replay.looked_at > 10_000, "{}", replay.looked_at);
    });
}

/// Probe f1 of the review of WP4's follow-up, kept as a regression test: the
/// replay of important 1 of the #294 re-review, halfway through a rotation
/// (the server accepted it, cross-signing is not reset yet). Neither the
/// fork of whoever holds the old root key nor the one also signed with the
/// old master key is accepted in person; after the rotation Bob, who saw the
/// fork, needs to meet Alice.
#[test]
fn the_fork_is_not_accepted_in_person() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(190).await;
        let alice_id = alice.user_id();
        let old_master_key = alice.master_key().await;
        let k0 = alice.identity.chain()[0].clone();
        let bob = setup.regular_account("bob", 191).await;
        assert_eq!(remembered(&bob.check(&alice_id).await), Some(end(0, &k0)));

        // Halfway: Alice's phone does not declare the longer chain with the
        // old master key, and the profile keeps the shorter one.
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        let k1 = alice.identity.chain()[1].clone();
        let before = setup.network.declaration(&alice_id);
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::NotReset
        );
        let refused = alice.identity.publish_declaration().await.unwrap_err();
        assert_eq!(
            code(refused),
            (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
        );
        assert_eq!(setup.network.declaration(&alice_id), before);
        let halfway = alice.scan().await;
        assert_eq!(halfway.current_key.as_ref(), Some(&k1));

        // Whoever holds only the old root key shows a fork for the old
        // master key: its master_sig does not check out.
        let x = setup.stranger_key(192).await;
        let fork = [k0.clone(), x];
        setup
            .network
            .set_declaration(&alice_id, forged(&alice_id, &fork, &old_master_key, START + 1));
        let unsigned = bob.check(&alice_id).await;
        assert_eq!(reason(&unsigned), "bad_master_sig");
        assert_eq!(unsigned.verdict(), IdentityVerdict::Warning);
        assert_eq!(
            unsigned.action(Registration::Key(&old_master_key)),
            ContactAction::Refuse
        );
        let mismatch = bob.identity.verify_in_person(&alice_id, &halfway).await.unwrap_err();
        assert_eq!(code(mismatch), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));

        // Whoever also holds the old master key signs the fork with it: a
        // longer chain with the same master key warns and cannot be
        // confirmed, and the scan of Alice's phone does not take it either.
        setup
            .network
            .set_declaration(&alice_id, declared(&alice_id, &fork, &old_master_key, START + 1));
        let signed = bob.check(&alice_id).await;
        assert_eq!(valid(&signed), (ChainComparison::Extended, MasterKeyBinding::Accepted));
        assert_eq!(signed.verdict(), IdentityVerdict::Warning);
        let unconfirmable = bob
            .identity
            .confirm_contact(&alice_id, &signed.shown().unwrap())
            .await
            .unwrap_err();
        assert_eq!(
            code(unconfirmable),
            (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into())
        );
        let mismatch = bob.identity.verify_in_person(&alice_id, &halfway).await.unwrap_err();
        assert_eq!(code(mismatch), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
        assert_eq!(bob.identity.remembered(&alice_id), Some(end(0, &k0)));

        // Alice finishes the rotation. Bob, who saw the fork, finds her chain
        // forked from it: a warning by design, which verifying in person
        // ends.
        setup.go_on_with_rotation(&alice).await;
        let after = bob.check(&alice_id).await;
        assert_eq!(valid(&after).0, ChainComparison::Forked);
        assert_eq!(after.verdict(), IdentityVerdict::Warning);
        assert_eq!(after.action(Registration::None), ContactAction::Refuse);
        let verified = bob
            .identity
            .verify_in_person(&alice_id, &alice.scan().await)
            .await
            .unwrap();
        assert_eq!(valid(&verified), (ChainComparison::Same, MasterKeyBinding::Accepted));
        assert_eq!(verified.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(remembered(&verified), Some(end(1, &k1)));
    });
}

/// Probe f2 of the review of WP4's follow-up: an unbound key identity
/// scanned in person keeps the current key scanned for the declarations seen
/// later. Scanned halfway through Alice's rotation (the app shows no QR code
/// then any more, the review's suggestion 1, but the core stays safe if one
/// was scanned), a fork signed with the old master key is forked, not a
/// first sight; Alice's own chain then asks once, for her new master key.
#[test]
fn an_unbound_scan_keeps_the_key_scanned() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(195).await;
        let alice_id = alice.user_id();
        let old_master_key = alice.master_key().await;
        let k0 = alice.identity.chain()[0].clone();
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        let k1 = alice.identity.chain()[1].clone();
        // The server withholds Alice's declaration from Dave, who never saw
        // her: unbound until he scans her phone.
        setup.network.set_declaration(&alice_id, None);
        let dave = setup.regular_account("dave", 196).await;
        let unbound = dave.check(&alice_id).await;
        assert_eq!(unbound.verdict(), IdentityVerdict::Unbound);
        assert_eq!(unbound.action(Registration::None), ContactAction::Refuse);
        let scanned = dave
            .identity
            .verify_in_person(&alice_id, &alice.scan().await)
            .await
            .unwrap();
        assert_eq!(scanned.verdict(), IdentityVerdict::Unbound);
        assert_eq!(scanned.action(Registration::None), ContactAction::Proceed);

        // A fork signed with the old master key, without the key scanned.
        let x = setup.stranger_key(197).await;
        setup
            .network
            .set_declaration(&alice_id, declared(&alice_id, &[k0, x], &old_master_key, START + 1));
        let forked = dave.check(&alice_id).await;
        assert_eq!(valid(&forked).0, ChainComparison::Forked);
        assert_eq!(forked.verdict(), IdentityVerdict::Warning);
        assert_eq!(forked.action(Registration::None), ContactAction::Refuse);
        assert_eq!(remembered(&forked), None);

        // Alice finishes the rotation: her chain ends with the key scanned,
        // her master key is a new one. One question, then k1.
        setup.go_on_with_rotation(&alice).await;
        let rotated = dave.check(&alice_id).await;
        assert_eq!(valid(&rotated), (ChainComparison::Same, MasterKeyBinding::Changed));
        assert_eq!(rotated.verdict(), IdentityVerdict::Changed);
        assert_eq!(rotated.action(Registration::None), ContactAction::Ask);
        let confirmed = dave.confirm(&rotated).await;
        assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(remembered(&confirmed), Some(end(1, &k1)));
    });
}

/// Probe f3 of the review of WP4's follow-up: a first contact that comes
/// halfway through a rotation, without a scan, takes a fork signed with the
/// old master key as its first sight. That is the residual risk of a first
/// contact; once Alice finishes, her own declaration is forked, and
/// verifying in person ends it.
#[test]
fn a_first_sight_of_the_fork_halfway() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(200).await;
        let alice_id = alice.user_id();
        let old_master_key = alice.master_key().await;
        let k0 = alice.identity.chain()[0].clone();
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        let k1 = alice.identity.chain()[1].clone();
        let x = setup.stranger_key(201).await;
        setup.network.set_declaration(
            &alice_id,
            declared(&alice_id, &[k0, x.clone()], &old_master_key, START + 1),
        );
        let erin = setup.regular_account("erin", 202).await;
        let first = erin.check(&alice_id).await;
        assert_eq!(valid(&first), (ChainComparison::New, MasterKeyBinding::New));
        assert_eq!(first.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(remembered(&first), Some(end(1, &x)));

        setup.go_on_with_rotation(&alice).await;
        let own = erin.check(&alice_id).await;
        assert_eq!(valid(&own).0, ChainComparison::Forked);
        assert_eq!(own.verdict(), IdentityVerdict::Warning);
        assert_eq!(own.action(Registration::None), ContactAction::Refuse);
        let verified = erin
            .identity
            .verify_in_person(&alice_id, &alice.scan().await)
            .await
            .unwrap();
        assert_eq!(valid(&verified), (ChainComparison::Same, MasterKeyBinding::Accepted));
        assert_eq!(verified.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(remembered(&verified), Some(end(1, &k1)));
    });
}

#[test]
fn the_key_scanned_from_an_unbound_key_identity_waits_for_its_first_declaration() {
    let setup = Setup::new();
    block_on(async {
        // The server withholds Alice's declaration: whoever has not seen her
        // root ID cannot tell, and verifies her in person.
        let alice = setup.key_account(170).await;
        let alice_id = alice.user_id();
        let k0 = alice.identity.chain()[0].clone();
        let genuine = setup.network.declaration(&alice_id);
        setup.network.set_declaration(&alice_id, None);
        let scanned = alice.scan().await;
        let bob = setup.regular_account("bob", 171).await;
        let carol = setup.regular_account("carol", 172).await;
        let dave = setup.regular_account("dave", 173).await;
        for contact in [&bob, &carol, &dave] {
            assert_eq!(contact.check(&alice_id).await.verdict(), IdentityVerdict::Unbound);
            let verified = contact.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
            assert_eq!(verified.verdict(), IdentityVerdict::Unbound);
            assert_eq!(verified.action(Registration::None), ContactAction::Proceed);
            assert_eq!(remembered(&verified), None);
        }

        // The first declaration Bob sees ends with the key scanned: what is
        // remembered starts from it.
        setup.network.set_declaration(&alice_id, genuine);
        let bound = bob.check(&alice_id).await;
        assert_eq!(valid(&bound), (ChainComparison::Same, MasterKeyBinding::Accepted));
        assert_eq!(bound.verdict(), IdentityVerdict::NoObjection);
        assert!(bound.verified_in_person);
        assert_eq!(remembered(&bound), Some(end(0, &k0)));

        // Carol is first shown a longer chain for the master key scanned, by
        // whoever holds the root key and that master key's private key: never
        // one Alice's app declares.
        let x = setup.stranger_key(174).await;
        setup.network.set_declaration(
            &alice_id,
            declared(&alice_id, &[k0.clone(), x], &scanned.master_key, START + 1),
        );
        let not_reset = carol.check(&alice_id).await;
        assert_eq!(
            valid(&not_reset),
            (ChainComparison::Extended, MasterKeyBinding::Accepted)
        );
        assert_eq!(not_reset.verdict(), IdentityVerdict::Warning);
        assert_eq!(not_reset.action(Registration::None), ContactAction::Refuse);
        assert_eq!(remembered(&not_reset), Some(end(0, &k0)));

        // Alice rotates before Dave sees a declaration: he is asked about the
        // rotation, as if he had seen the chain that ends with the key
        // scanned.
        setup.rotate(&alice).await;
        let k1 = alice.identity.chain()[1].clone();
        let extended = dave.check(&alice_id).await;
        assert_eq!(valid(&extended), (ChainComparison::Extended, MasterKeyBinding::Changed));
        assert_eq!(extended.verdict(), IdentityVerdict::Changed);
        assert_eq!(remembered(&extended), Some(end(0, &k0)));
        let confirmed = dave.confirm(&extended).await;
        assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(remembered(&confirmed), Some(end(1, &k1)));

        // Erin scans Alice's phone after the rotation, while the server
        // withholds the declaration. The server and whoever holds the retired
        // root key then show another rotation: the key scanned is not in it.
        let erin = setup.regular_account("erin", 176).await;
        setup.network.set_declaration(&alice_id, None);
        erin.identity
            .verify_in_person(&alice_id, &alice.scan().await)
            .await
            .unwrap();
        let server_key = setup.server_master_key(&alice_id).await;
        let y = setup.stranger_key(177).await;
        setup
            .network
            .set_declaration(&alice_id, declared(&alice_id, &[k0, y], &server_key, START + 2));
        let forked = erin.check(&alice_id).await;
        assert_eq!(valid(&forked).0, ChainComparison::Forked);
        assert_eq!(forked.verdict(), IdentityVerdict::Warning);
        assert_eq!(remembered(&forked), None);
    });
}

#[test]
fn sealed_records_open_only_for_the_same_account_room_purpose_and_key() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.regular_account("alice", 150).await;
        let bob = setup.regular_account("bob", 151).await;
        let room = RoomId::new("!room:hs1.usir.test");
        let other_room = RoomId::new("!other:hs1.usir.test");
        let record = json!({ "v": 1, "room_id": room.as_str(), "peer": bob.user_id().as_str() });

        // Only where secret storage is set up is a record key made.
        let none = alice.identity.seal(CTX, &room, &record).await.unwrap_err();
        assert_eq!(code(none), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
        assert!(!setup.network.has_record_key(&alice.user_id()));
        alice.identity.set_up_record_key().await.unwrap();
        bob.identity.set_up_record_key().await.unwrap();

        let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();
        let mut fields: Vec<&str> = sealed.as_object().unwrap().keys().map(String::as_str).collect();
        fields.sort_unstable();
        assert_eq!(fields, ["ciphertext", "format", "kid", "nonce", "v"]);
        assert_eq!(sealed["v"], 1);
        assert_eq!(sealed["format"], "usir-sealed-v1");
        assert_eq!(sealed["kid"].as_str().unwrap().len(), 11);
        assert_eq!(sealed["nonce"].as_str().unwrap().len(), 32);
        assert!(!sealed.to_string().contains(bob.user_id().as_str()));
        let opened = Unsealed::Record(record.clone());
        assert_eq!(alice.identity.unseal(CTX, &room, &sealed).await.unwrap(), opened);

        // Setting it up again keeps it; another phone of the account has it.
        alice.identity.set_up_record_key().await.unwrap();
        let second = setup.server.logged_in_client(&regular("alice")).await;
        let second = setup.provider(&second, 152);
        assert_eq!(second.unseal(CTX, &room, &sealed).await.unwrap(), opened);

        // Changed, moved, sealed for another purpose or not a sealed record:
        // unreadable, and may be rewritten.
        let mut changed = sealed.clone();
        let ciphertext = changed["ciphertext"].as_str().unwrap().to_owned();
        let flipped = if ciphertext.starts_with('A') { "B" } else { "A" };
        changed["ciphertext"] = json!(format!("{flipped}{}", &ciphertext[1..]));
        let mut no_kid = sealed.clone();
        no_kid.as_object_mut().unwrap().remove("kid");
        let mut short_kid = sealed.clone();
        short_kid["kid"] = json!(b64url(&[1; 7]));
        let mut other_format = sealed.clone();
        other_format["format"] = json!("other-sealed-v1");
        let mut not_this_family = sealed.clone();
        not_this_family["format"] = json!("usir-sealed-x1");
        let mut extra_field = sealed.clone();
        extra_field["key_id"] = json!("x");
        let text = json!("text");
        for (ctx, room, sealed) in [
            (CTX, &other_room, &sealed),
            ("usir:other:v1", &room, &sealed),
            (CTX, &room, &changed),
            (CTX, &room, &no_kid),
            (CTX, &room, &short_kid),
            (CTX, &room, &other_format),
            (CTX, &room, &not_this_family),
            (CTX, &room, &extra_field),
            (CTX, &room, &text),
        ] {
            assert_eq!(
                alice.identity.unseal(ctx, room, sealed).await.unwrap(),
                Unsealed::Unreadable,
                "{sealed}"
            );
        }
        // A newer format, from a newer app on another phone: never rewritten.
        let mut newer = sealed.clone();
        newer["v"] = json!(2);
        let mut newer_format = sealed.clone();
        newer_format["format"] = json!("usir-sealed-v2");
        for sealed in [&newer, &newer_format] {
            assert_eq!(
                alice.identity.unseal(CTX, &room, sealed).await.unwrap(),
                Unsealed::NewerFormat
            );
        }
        // Another account's record, moved here: with the key of the current
        // secret storage nobody can read it, so it may be rewritten.
        assert_eq!(
            bob.identity.unseal(CTX, &room, &sealed).await.unwrap(),
            Unsealed::Unreadable
        );

        // The account's record key replaced on another device. A phone that
        // cannot open the new secret storage still uses the key it kept, and
        // never rewrites a record of the new key with it; the key ID is
        // looked at before the nonce.
        setup.network.reset_record_key(&alice.user_id(), &SeededRng::new(153));
        second.set_record_key_available(false);
        let resealed = alice.identity.seal(CTX, &room, &record).await.unwrap();
        assert_ne!(resealed["kid"], sealed["kid"]);
        let mut bad_nonce = resealed.clone();
        bad_nonce["nonce"] = json!(b64url(&[0; 23]));
        for sealed in [&resealed, &bad_nonce] {
            assert_eq!(
                second.unseal(CTX, &room, sealed).await.unwrap(),
                Unsealed::OtherRecordKey
            );
        }
        // But a nonce that is no string is malformed (step 3), before the key
        // ID is looked at: unreadable, and it may be rewritten.
        let mut nonce_not_a_string = resealed.clone();
        nonce_not_a_string["nonce"] = json!([0, 1, 2]);
        assert_eq!(
            second.unseal(CTX, &room, &nonce_not_a_string).await.unwrap(),
            Unsealed::Unreadable
        );
        assert_eq!(second.unseal(CTX, &room, &sealed).await.unwrap(), opened);
        let stale = second.seal(CTX, &room, &record).await.unwrap();
        assert_eq!(stale["kid"], sealed["kid"]);
        // With the key of the current secret storage, the records of the
        // earlier key are left over: nobody can read them any more, and they
        // may be rewritten.
        for sealed in [&sealed, &stale, &bad_nonce] {
            assert_eq!(
                alice.identity.unseal(CTX, &room, sealed).await.unwrap(),
                Unsealed::Unreadable
            );
        }
        // Once the phone can open the secret storage again, it moves on.
        second.set_record_key_available(true);
        assert_eq!(second.unseal(CTX, &room, &resealed).await.unwrap(), opened);
        assert_eq!(second.unseal(CTX, &room, &stale).await.unwrap(), Unsealed::Unreadable);

        for bad in [
            json!({ "v": 1 }),
            json!({ "v": 1, "room_id": other_room.as_str() }),
            json!({ "v": 1.5, "room_id": room.as_str() }),
            json!({ "v": 1, "room_id": room.as_str(), "n": MAX_SAFE_INTEGER + 1 }),
            json!({ "v": 1, "room_id": room.as_str(), "deep": nested(MAX_DEPTH) }),
            json!([1, 2]),
        ] {
            let error = alice.identity.seal(CTX, &room, &bad).await.unwrap_err();
            assert_eq!(error.kind, ErrorKind::InvalidInput, "{bad}");
        }

        // A new phone that has not received the record key and cannot open
        // the secret storage yet: it waits.
        let third = setup.server.logged_in_client(&regular("alice")).await;
        let third = setup.provider(&third, 155);
        third.set_record_key_available(false);
        for error in [
            third.seal(CTX, &room, &record).await.unwrap_err(),
            third.unseal(CTX, &room, &sealed).await.unwrap_err(),
        ] {
            assert_eq!(code(error), (ErrorKind::NotFound, codes::RECORD_KEY_PENDING.into()));
        }

        let logged_out = setup.phone(154);
        for error in [
            logged_out.identity.seal(CTX, &room, &record).await.unwrap_err(),
            logged_out.identity.set_up_record_key().await.unwrap_err(),
        ] {
            assert_eq!(error.kind, ErrorKind::Unauthorized);
        }
    });
}

/// `levels` arrays, one inside the other.
fn nested(levels: usize) -> Value {
    (1..levels).fold(json!([]), |inner, _| json!([inner]))
}

#[test]
fn sealed_envelopes_are_read_within_the_limits_of_canonical_json() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.regular_account("alice", 156).await;
        alice.identity.set_up_record_key().await.unwrap();
        let room = RoomId::new("!room:hs1.usir.test");
        let record = json!({ "v": 1, "room_id": room.as_str() });
        let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();
        let with = |field: &str, value: Value| {
            let mut changed = sealed.clone();
            changed[field] = value;
            changed
        };
        // A larger version within the limits is a newer format. As a float,
        // or beyond the limits, as parsed account data can hold it, it is
        // malformed: unreadable, and it may be rewritten.
        let newer = with("v", json!(2));
        assert_eq!(
            alice.identity.unseal(CTX, &room, &newer).await.unwrap(),
            Unsealed::NewerFormat
        );
        for v in [
            json!(2.0),
            json!(1.0),
            json!(MAX_SAFE_INTEGER + 1),
            json!(9_223_372_036_854_775_808_u64),
        ] {
            assert_eq!(
                alice.identity.unseal(CTX, &room, &with("v", v.clone())).await.unwrap(),
                Unsealed::Unreadable,
                "{v}"
            );
        }
        // A newer format keeps to the limits too.
        let newer_format = json!({ "v": 2, "format": "usir-sealed-v2" });
        assert_eq!(
            alice.identity.unseal(CTX, &room, &newer_format).await.unwrap(),
            Unsealed::NewerFormat
        );
        for beyond in [json!(1.5), json!(MAX_SAFE_INTEGER + 1), nested(MAX_DEPTH)] {
            let mut changed = newer_format.clone();
            changed["box"] = beyond;
            assert_eq!(
                alice.identity.unseal(CTX, &room, &changed).await.unwrap(),
                Unsealed::Unreadable,
                "{changed}"
            );
        }
        assert_eq!(
            alice.identity.unseal(CTX, &room, &sealed).await.unwrap(),
            Unsealed::Record(record)
        );
    });
}

/// The cases of `contracts/testvectors/sealed/sealed.json` that end in the
/// first three steps, before the key ID: there the fake's made-up key ID and
/// cipher do not matter yet, and it answers what the format gives.
#[test]
fn sealed_envelopes_are_read_like_the_test_vectors() {
    let path = format!(
        "{}/../../contracts/testvectors/sealed/sealed.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let data: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let key = [7; KEY_BYTES];
    let (mut malformed, mut newer) = (0, 0);
    for case in data["open"].as_array().unwrap() {
        let expected = match case["result"].as_str().unwrap() {
            "malformed" => {
                malformed += 1;
                Unsealed::Unreadable
            }
            "newer_format" => {
                newer += 1;
                Unsealed::NewerFormat
            }
            _ => continue,
        };
        let user = UserId::new(case["user_id"].as_str().unwrap());
        let room = RoomId::new(case["room_id"].as_str().unwrap());
        let got = open(&key, &user, case["ctx"].as_str().unwrap(), &room, &case["sealed"]);
        assert_eq!(got, expected, "{}", case["id"]);
    }
    assert!(malformed > 0 && newer > 0, "{malformed} {newer}");
}

#[test]
fn confirmations_and_device_changes_are_events() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(160).await;
        let alice_id = alice.user_id();
        let k0 = alice.identity.chain()[0].clone();
        let bob = setup.regular_account("bob", 161).await;
        let carol = setup.regular_account("carol", 162).await;
        let carol_id = carol.user_id();
        let carol_key = carol.master_key().await;
        let mut events = bob.identity.subscribe();

        let check = bob.check(&alice_id).await;
        bob.confirm(&check).await;
        let regular_check = bob.check(&carol_id).await;
        bob.confirm(&regular_check).await;
        bob.identity.devices_changed(&alice_id);
        let wrong = ScannedIdentity {
            master_key: MasterKey::new("fakemasterkey-scanned"),
            current_key: None,
        };
        let wrong = bob.identity.verify_in_person(&carol_id, &wrong).await.unwrap_err();
        assert_eq!(code(wrong), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
        bob.identity
            .verify_in_person(&carol_id, &carol.scan().await)
            .await
            .unwrap();

        assert_eq!(
            drain(&mut events),
            [
                confirmation(
                    &alice_id,
                    &alice.master_key().await,
                    Some(end(0, &k0)),
                    Some(START),
                    false
                ),
                confirmation(&carol_id, &carol_key, None, None, false),
                IdentityEvent::DevicesChanged { user_id: alice_id },
                confirmation(&carol_id, &carol_key, None, None, true),
            ]
        );
    });
}

#[test]
fn encodings_round_trip() {
    for len in 0..40usize {
        let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
        let text = b64url(&bytes);
        assert_eq!(text.len(), (len * 4).div_ceil(3));
        assert_eq!(b64url_decode(&text), Some(bytes));
    }
    // Not canonical: bits beyond the last byte, or padding.
    assert_eq!(b64url_decode("AB"), None);
    assert_eq!(b64url_decode("A"), None);
    assert_eq!(b64url_decode("AA=="), None);
    assert_eq!(base32_lower(&[0; 20]).len(), 32);
    assert_eq!(base32_lower(b"foobar"), "mzxw6ytboi");
    for seed in [[0u8; 16], [0xff; 16], *b"0123456789abcdef"] {
        for language in [MnemonicLanguage::English, MnemonicLanguage::ChineseSimplified] {
            assert_eq!(parse_mnemonic(mnemonic_of(&seed, language).expose()).unwrap(), seed);
        }
    }
}
