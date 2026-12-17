// SPDX-License-Identifier: AGPL-3.0-only

//! Tests of the fake identity provider and its controls.

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use futures::executor::block_on;
use serde_json::json;
use usir_types::crypto::{OwnCrossSigning, PeerCrossSigning};
use usir_types::identity::IdentityVerdict;
use usir_types::{CryptoGateway, ErrorKind, MatrixGateway, Timestamp};

use super::*;
use crate::clock::ManualClock;
use crate::matrix::{FakeMatrix, FakeMatrixClient};
use crate::platform::SeededRng;

const SERVER: &str = "hs1.usir.test";
const OTHER_SERVER: &str = "hs2.usir.test";
const START: i64 = 1_797_465_600_000;

struct Setup {
    server: FakeMatrix,
    network: FakeIdentityNetwork,
    clock: Arc<ManualClock>,
}

struct Device {
    matrix: FakeMatrixClient,
    identity: FakeIdentity,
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

    /// A device that is not logged in.
    fn device(&self, seed: u64) -> Device {
        let matrix = self.server.client();
        let identity = self.provider(&matrix, seed);
        Device { matrix, identity }
    }

    /// A new key identity, logged in with cross-signing and a published
    /// declaration.
    async fn key_account(&self, seed: u64) -> Device {
        self.key_account_on(&self.server, SERVER, seed).await
    }

    /// The same on another server, `server_name`. Devices with the same
    /// `seed` make the same keys.
    async fn key_account_on(&self, server: &FakeMatrix, server_name: &str, seed: u64) -> Device {
        let matrix = server.client();
        let device = Device {
            identity: self.provider(&matrix, seed),
            matrix,
        };
        let new = device
            .identity
            .create_key_identity(server_name, MnemonicLanguage::English)
            .await
            .unwrap();
        device.log_in(server, &new.identity.user_id).await;
        device.matrix.bootstrap_cross_signing().await.unwrap();
        device.identity.publish_declaration().await.unwrap();
        device
    }

    /// A regular account on this server whose crypto gateway also shows the
    /// accounts of `other`, as federation would.
    async fn federated_account(&self, localpart: &str, seed: u64, other: &FakeMatrix) -> Device {
        let matrix = self.server.logged_in_client(localpart).await;
        matrix.bootstrap_cross_signing().await.unwrap();
        let crypto = Federated {
            home: matrix.clone(),
            other: other.logged_in_client("observer").await,
        };
        let identity = FakeIdentity::with_gateways(
            &self.network,
            Arc::new(matrix.clone()),
            Arc::new(crypto),
            self.clock.clone(),
            Arc::new(SeededRng::new(seed)),
        );
        Device { matrix, identity }
    }

    /// A regular account, logged in with cross-signing.
    async fn regular_account(&self, localpart: &str, seed: u64) -> Device {
        let matrix = self.server.logged_in_client(localpart).await;
        matrix.bootstrap_cross_signing().await.unwrap();
        let identity = self.provider(&matrix, seed);
        Device { matrix, identity }
    }
}

impl Device {
    async fn log_in(&self, server: &FakeMatrix, user: &UserId) {
        let localpart = user.as_str()[1..].split(':').next().unwrap();
        let login = server.login_token(localpart);
        self.matrix
            .login_with_token(&login.login_token, &login.device_id)
            .await
            .unwrap();
    }

    fn user_id(&self) -> UserId {
        self.matrix.session().unwrap().user_id
    }

    async fn check(&self, user: &UserId) -> IdentityCheck {
        self.identity.check_contact(user).await.unwrap()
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
        if user.as_str().ends_with(&format!(":{OTHER_SERVER}")) {
            self.other.peer_cross_signing(user).await
        } else {
            self.home.peer_cross_signing(user).await
        }
    }
}

fn declaration(check: &IdentityCheck) -> &DeclarationStatus {
    &check.key_identity.as_ref().unwrap().declaration
}

fn comparison(check: &IdentityCheck) -> ChainComparison {
    match declaration(check) {
        DeclarationStatus::Valid { chain, .. } => *chain,
        other => panic!("not valid: {other:?}"),
    }
}

fn binding(check: &IdentityCheck) -> MasterKeyBinding {
    match declaration(check) {
        DeclarationStatus::Valid { master_key, .. } => *master_key,
        other => panic!("not valid: {other:?}"),
    }
}

fn remembered_from(check: &IdentityCheck) -> Option<UserId> {
    check.key_identity.as_ref().unwrap().remembered_from.clone()
}

fn reason(check: &IdentityCheck) -> String {
    match declaration(check) {
        DeclarationStatus::Invalid { reason } => reason.clone(),
        other => panic!("not invalid: {other:?}"),
    }
}

fn remembered_length(check: &IdentityCheck) -> Option<u32> {
    check
        .key_identity
        .as_ref()
        .unwrap()
        .remembered
        .as_ref()
        .map(|end| end.length)
}

fn code(error: UsirError) -> (ErrorKind, String) {
    (error.kind, error.code)
}

#[test]
fn a_new_key_identity_derives_its_account_and_restores_from_its_mnemonic() {
    let setup = Setup::new();
    block_on(async {
        let device = setup.device(1);
        assert_eq!(device.identity.own_key_identity().await.unwrap(), None);
        let new = device
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        let identity = new.identity.clone();
        assert_eq!(identity.root_key, identity.current_key);
        assert_eq!(identity.rotations, 0);
        assert!(root_id_of(&identity.user_id).is_some(), "{}", identity.user_id);
        assert!(identity.user_id.as_str().ends_with(":hs1.usir.test"));
        assert_eq!(new.mnemonic.expose().split(' ').count(), 12);
        assert_eq!(
            device.identity.own_key_identity().await.unwrap(),
            Some(identity.clone())
        );

        let again = device
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap_err();
        assert_eq!(code(again), (ErrorKind::Conflict, codes::KEY_IDENTITY_EXISTS.into()));
        // The same mnemonic again is no conflict.
        let same = device
            .identity
            .restore_key_identity(new.mnemonic.expose(), SERVER)
            .await
            .unwrap();
        assert_eq!(same, identity);

        let fresh = setup.device(2);
        let restored = fresh
            .identity
            .restore_key_identity(&format!("  {}\n", new.mnemonic.expose().replace(' ', "\t ")), SERVER)
            .await
            .unwrap();
        assert_eq!(restored, identity);

        fresh.identity.forget_key_identity().await.unwrap();
        assert_eq!(fresh.identity.own_key_identity().await.unwrap(), None);
        let elsewhere = fresh
            .identity
            .restore_key_identity(new.mnemonic.expose(), "hs2.usir.test")
            .await
            .unwrap();
        assert_eq!(elsewhere.root_key, identity.root_key);
        assert_eq!(
            elsewhere.user_id.as_str().split(':').next(),
            identity.user_id.as_str().split(':').next()
        );
    });
}

#[test]
fn chinese_mnemonics_read_with_and_without_spaces() {
    let setup = Setup::new();
    block_on(async {
        let device = setup.device(3);
        let new = device
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::ChineseSimplified)
            .await
            .unwrap();
        assert_eq!(new.mnemonic.language(), MnemonicLanguage::ChineseSimplified);
        let words = new.mnemonic.expose();
        assert!(!words.is_ascii());
        for text in [words.to_owned(), words.replace(' ', "")] {
            let fresh = setup.device(4);
            let restored = fresh.identity.restore_key_identity(&text, SERVER).await.unwrap();
            assert_eq!(restored, new.identity);
        }
    });
}

#[test]
fn wrong_mnemonics_fail_with_their_codes() {
    let setup = Setup::new();
    block_on(async {
        let device = setup.device(5);
        let new = device
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        let words: Vec<&str> = new.mnemonic.expose().split(' ').collect();
        let fresh = setup.device(6);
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
fn key_logins_are_signed_with_the_current_key() {
    let setup = Setup::new();
    block_on(async {
        let device = setup.device(7);
        let missing = device.identity.sign_key_login(SERVER, &[7; 32]).await.unwrap_err();
        assert_eq!(code(missing), (ErrorKind::NotFound, codes::NO_KEY_IDENTITY.into()));

        let new = device
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        let signed = device.identity.sign_key_login(SERVER, &[7; 32]).await.unwrap();
        assert_eq!(signed["v"], 1);
        assert_eq!(signed["ctx"], "usir:key-login:v1");
        assert_eq!(signed["server_name"], SERVER);
        assert_eq!(signed["challenge"], b64url(&[7; 32]));
        assert_eq!(signed["ts"], START);
        assert_eq!(signed["sig"].as_str().unwrap().len(), 86);
        assert!(key_login_is_signed_by(&new.identity.current_key, &signed));

        let mut other_server = signed.clone();
        other_server["server_name"] = json!(OTHER_SERVER);
        assert!(!key_login_is_signed_by(&new.identity.current_key, &other_server));
        let bad_name = device.identity.sign_key_login("hs1 usir", &[7; 32]).await.unwrap_err();
        assert_eq!(bad_name.kind, ErrorKind::InvalidInput);

        let rotated = device.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        assert_eq!(rotated.identity.rotations, 1);
        assert_eq!(rotated.identity.root_key, new.identity.root_key);
        assert_eq!(rotated.identity.user_id, new.identity.user_id);
        let after = device.identity.sign_key_login(SERVER, &[7; 32]).await.unwrap();
        assert!(key_login_is_signed_by(&rotated.identity.current_key, &after));
        assert!(!key_login_is_signed_by(&new.identity.root_key, &after));
    });
}

#[test]
fn second_verifications_are_signed_apart_from_logins() {
    let setup = Setup::new();
    block_on(async {
        let device = setup.device(9);
        let missing = device
            .identity
            .sign_key_reauth(SERVER, &[9; 32], "matrix_uia")
            .await
            .unwrap_err();
        assert_eq!(code(missing), (ErrorKind::NotFound, codes::NO_KEY_IDENTITY.into()));

        let new = device
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        let key = new.identity.current_key;
        for purpose in ["matrix_uia", "deactivate"] {
            let signed = device
                .identity
                .sign_key_reauth(SERVER, &[9; 32], purpose)
                .await
                .unwrap();
            let mut fields: Vec<&str> = signed.as_object().unwrap().keys().map(String::as_str).collect();
            fields.sort_unstable();
            assert_eq!(fields, ["ctx", "purpose", "reauth_id", "server_name", "sig", "ts", "v"]);
            assert_eq!(signed["ctx"], "usir:key-reauth:v1");
            assert_eq!(signed["reauth_id"], b64url(&[9; 32]));
            assert_eq!(signed["purpose"], purpose);
            assert!(key_reauth_is_signed_by(&key, &signed));
            // Never taken for a login, nor a login for a second verification.
            assert!(!key_login_is_signed_by(&key, &signed));
        }
        let login = device.identity.sign_key_login(SERVER, &[9; 32]).await.unwrap();
        assert!(!key_reauth_is_signed_by(&key, &login));

        let mut other_purpose = device
            .identity
            .sign_key_reauth(SERVER, &[9; 32], "matrix_uia")
            .await
            .unwrap();
        other_purpose["purpose"] = json!("deactivate");
        assert!(!key_reauth_is_signed_by(&key, &other_purpose));
        for (server_name, purpose) in [(SERVER, "login"), (SERVER, ""), ("", "deactivate")] {
            let error = device
                .identity
                .sign_key_reauth(server_name, &[9; 32], purpose)
                .await
                .unwrap_err();
            assert_eq!(error.kind, ErrorKind::InvalidInput, "{server_name} {purpose}");
        }
    });
}

#[test]
fn a_declaration_needs_a_login_and_cross_signing() {
    let setup = Setup::new();
    block_on(async {
        let device = setup.device(8);
        let none = device.identity.publish_declaration().await.unwrap_err();
        assert_eq!(code(none), (ErrorKind::NotFound, codes::NO_KEY_IDENTITY.into()));

        let new = device
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        let logged_out = device.identity.publish_declaration().await.unwrap_err();
        assert_eq!(logged_out.kind, ErrorKind::Unauthorized);

        device.log_in(&setup.server, &new.identity.user_id).await;
        let early = device.identity.publish_declaration().await.unwrap_err();
        assert_eq!(code(early), (ErrorKind::Conflict, codes::NO_CROSS_SIGNING.into()));
        assert_eq!(setup.network.declaration(&new.identity.user_id), None);

        device.matrix.bootstrap_cross_signing().await.unwrap();
        device.identity.publish_declaration().await.unwrap();
        let master_key = device.matrix.own_cross_signing().await.unwrap().master_key.unwrap();
        let published = |ts| {
            Some(FakeDeclaration::Signed {
                user_id: new.identity.user_id.clone(),
                chain: vec![new.identity.root_key.clone()],
                master_key: master_key.clone(),
                ts,
            })
        };
        assert_eq!(setup.network.declaration(&new.identity.user_id), published(START));

        // Each declaration is later than the one it replaces, even when the
        // clock says otherwise.
        device.identity.publish_declaration().await.unwrap();
        assert_eq!(setup.network.declaration(&new.identity.user_id), published(START + 1));
        setup.clock.set(Timestamp::from_millis(START - 60_000));
        device.identity.publish_declaration().await.unwrap();
        assert_eq!(setup.network.declaration(&new.identity.user_id), published(START + 2));
    });
}

#[test]
fn contacts_are_checked_against_the_remembered_chain() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(10).await;
        let bob = setup.regular_account("bob", 11).await;
        let alice_id = alice.user_id();
        let mut events = bob.identity.subscribe();

        let first = bob.check(&alice_id).await;
        assert_eq!(comparison(&first), ChainComparison::New);
        assert_eq!(first.verdict(), IdentityVerdict::Consistent);
        assert_eq!(
            first.master_key,
            alice.matrix.own_cross_signing().await.unwrap().master_key
        );
        assert_eq!(remembered_length(&first), Some(0));
        assert_eq!(remembered_from(&first), Some(alice_id.clone()));
        assert_eq!(binding(&first), MasterKeyBinding::Accepted);
        assert_eq!(comparison(&bob.check(&alice_id).await), ChainComparison::Same);

        // Alice rotates and publishes the longer chain.
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        let rotated = bob.check(&alice_id).await;
        assert_eq!(comparison(&rotated), ChainComparison::Extended);
        assert_eq!(rotated.verdict(), IdentityVerdict::Consistent);
        assert_eq!(remembered_length(&rotated), Some(1));
        assert_eq!(
            bob.identity.remembered(&alice_id).unwrap().key,
            alice.identity.chain()[1]
        );

        // The server shows the declaration from before the rotation.
        let chain = alice.identity.chain();
        let master_key = rotated.master_key.clone().unwrap();
        let older = FakeDeclaration::Signed {
            user_id: alice_id.clone(),
            chain: chain[..1].to_vec(),
            master_key: master_key.clone(),
            ts: START,
        };
        setup.network.set_declaration(&alice_id, Some(older));
        let shorter = bob.check(&alice_id).await;
        assert_eq!(comparison(&shorter), ChainComparison::Shorter);
        assert_eq!(shorter.verdict(), IdentityVerdict::Warning);
        assert_eq!(remembered_length(&shorter), Some(1));

        // A chain that leaves the remembered one after the root.
        let stranger = setup.device(12);
        let other_key = {
            let new = stranger
                .identity
                .create_key_identity(SERVER, MnemonicLanguage::English)
                .await
                .unwrap();
            new.identity.root_key
        };
        let forked = FakeDeclaration::Signed {
            user_id: alice_id.clone(),
            chain: vec![chain[0].clone(), other_key],
            master_key,
            ts: START + 10,
        };
        setup.network.set_declaration(&alice_id, Some(forked));
        let forked = bob.check(&alice_id).await;
        assert_eq!(comparison(&forked), ChainComparison::Forked);
        assert_eq!(forked.verdict(), IdentityVerdict::Warning);
        assert_eq!(bob.identity.remembered(&alice_id).unwrap().key, chain[1]);

        let changes: Vec<IdentityEvent> = events.by_ref().take(3).collect().await;
        assert_eq!(
            changes,
            vec![
                IdentityEvent::ContactChanged(rotated),
                IdentityEvent::ContactChanged(shorter),
                IdentityEvent::ContactChanged(forked),
            ]
        );
    });
}

#[test]
fn another_master_key_needs_a_confirmation_and_an_old_one_warns() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(15).await;
        let bob = setup.regular_account("bob", 16).await;
        let alice_id = alice.user_id();
        let mut events = bob.identity.subscribe();
        let first = bob.check(&alice_id).await;
        assert_eq!(binding(&first), MasterKeyBinding::Accepted);

        // Alice resets her encryption identity and declares the new master
        // key, later than before.
        setup.server.replace_identity(&alice_id).unwrap();
        setup.clock.advance(Duration::from_secs(60));
        alice.identity.publish_declaration().await.unwrap();
        let changed = bob.check(&alice_id).await;
        assert_eq!(comparison(&changed), ChainComparison::Same);
        assert_eq!(binding(&changed), MasterKeyBinding::Changed);
        assert_eq!(changed.verdict(), IdentityVerdict::Changed);
        assert_ne!(changed.master_key, first.master_key);
        // It stays changed until Bob confirms it.
        assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::Changed);
        bob.identity.confirm_contact(&alice_id).unwrap();
        let confirmed = bob.check(&alice_id).await;
        assert_eq!(confirmed.verdict(), IdentityVerdict::Consistent);
        assert_eq!(confirmed.master_key, changed.master_key);

        // A rotation that comes with a reset is one change to confirm.
        setup.server.replace_identity(&alice_id).unwrap();
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        let rotated = bob.check(&alice_id).await;
        assert_eq!(comparison(&rotated), ChainComparison::Extended);
        assert_eq!(binding(&rotated), MasterKeyBinding::Changed);
        assert_eq!(rotated.verdict(), IdentityVerdict::Changed);
        assert_eq!(remembered_length(&rotated), Some(1));
        bob.identity.confirm_contact(&alice_id).unwrap();
        assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::Consistent);

        // The server shows a declaration older than the confirmed one, for a
        // master key it controls.
        setup.server.replace_identity(&alice_id).unwrap();
        let impostor_key = bob
            .matrix
            .peer_cross_signing(&alice_id)
            .await
            .unwrap()
            .master_key
            .unwrap();
        let old = FakeDeclaration::Signed {
            user_id: alice_id.clone(),
            chain: alice.identity.chain(),
            master_key: impostor_key,
            ts: START,
        };
        setup.network.set_declaration(&alice_id, Some(old));
        let replayed = bob.check(&alice_id).await;
        assert_eq!(comparison(&replayed), ChainComparison::Same);
        assert_eq!(binding(&replayed), MasterKeyBinding::Replayed);
        assert_eq!(replayed.verdict(), IdentityVerdict::Warning);
        let refused = bob.identity.confirm_contact(&alice_id).unwrap_err();
        assert_eq!(
            code(refused),
            (ErrorKind::InvalidInput, client_codes::INVALID_INPUT.into())
        );

        let received: Vec<IdentityEvent> = events.by_ref().take(5).collect().await;
        let confirmation = |check: &IdentityCheck| IdentityEvent::ContactConfirmed {
            user_id: alice_id.clone(),
            master_key: check.master_key.clone().unwrap(),
            chain_end: check.key_identity.as_ref().unwrap().remembered.clone(),
        };
        assert_eq!(
            received,
            vec![
                IdentityEvent::ContactChanged(changed.clone()),
                confirmation(&changed),
                IdentityEvent::ContactChanged(rotated.clone()),
                confirmation(&rotated),
                IdentityEvent::ContactChanged(replayed),
            ]
        );
    });
}

#[test]
fn declarations_fail_with_the_reason_codes() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(20).await;
        let mallory = setup.key_account(21).await;
        let bob = setup.regular_account("bob", 22).await;
        let alice_id = alice.user_id();
        let mallory_id = mallory.user_id();
        let mallory_own = setup.network.declaration(&mallory_id);
        assert_eq!(comparison(&bob.check(&alice_id).await), ChainComparison::New);

        // Mallory's profile shows Alice's declaration.
        let copied = setup.network.declaration(&alice_id);
        setup.network.set_declaration(&mallory_id, copied.clone());
        assert_eq!(reason(&bob.check(&mallory_id).await), "user_id_mismatch");

        // A declaration naming Mallory with Alice's chain.
        let Some(FakeDeclaration::Signed { chain, master_key, .. }) = copied else {
            panic!("alice published a declaration");
        };
        let borrowed = FakeDeclaration::Signed {
            user_id: mallory_id.clone(),
            chain,
            master_key,
            ts: START,
        };
        setup.network.set_declaration(&mallory_id, Some(borrowed));
        assert_eq!(reason(&bob.check(&mallory_id).await), "root_key_mismatch");

        // Mallory's own declaration, made wrong.
        let Some(FakeDeclaration::Signed {
            master_key: mallory_key,
            ..
        }) = mallory_own
        else {
            panic!("mallory published a declaration");
        };
        let own = |chain: Vec<IdentityPublicKey>, ts| {
            Some(FakeDeclaration::Signed {
                user_id: mallory_id.clone(),
                chain,
                master_key: mallory_key.clone(),
                ts,
            })
        };
        let root = mallory.identity.chain()[0].clone();
        let other = alice.identity.chain()[0].clone();
        let cases = [
            (own(vec![], START), "malformed"),
            (own(vec![root.clone()], -1), "malformed"),
            (own(vec![root.clone()], MAX_SAFE_INTEGER + 1), "malformed"),
            (own(vec![root.clone(); MAX_ROTATIONS + 2], START), "chain_too_long"),
            (own(vec![root.clone(), other, root.clone()], START), "chain_repeats_key"),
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

        // The server replaces Alice's cross-signing identity.
        setup.server.replace_identity(&alice_id).unwrap();
        let replaced = bob.check(&alice_id).await;
        assert_eq!(reason(&replaced), "master_key_mismatch");
        assert_eq!(replaced.verdict(), IdentityVerdict::Warning);
        assert_eq!(remembered_length(&replaced), Some(0));
    });
}

#[test]
fn a_missing_declaration_warns_only_when_a_chain_is_remembered() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(30).await;
        let bob = setup.regular_account("bob", 31).await;
        let carol = setup.regular_account("carol", 32).await;
        let alice_id = alice.user_id();
        bob.check(&alice_id).await;
        setup.network.set_declaration(&alice_id, None);

        let removed = bob.check(&alice_id).await;
        assert_eq!(declaration(&removed), &DeclarationStatus::Missing);
        assert_eq!(removed.verdict(), IdentityVerdict::Warning);
        let unseen = carol.check(&alice_id).await;
        assert_eq!(unseen.verdict(), IdentityVerdict::Unbound);

        let regular = carol.check(&bob.user_id()).await;
        assert_eq!(regular.key_identity, None);
        assert_eq!(regular.verdict(), IdentityVerdict::Consistent);
        assert!(regular.master_key.is_some());
    });
}

#[test]
fn chain_ends_from_peer_records_count_as_remembered() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(40).await;
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        let alice_id = alice.user_id();
        let chain = alice.identity.chain();
        let at = |length: u32, key: &IdentityPublicKey| ChainEnd {
            length,
            key: key.clone(),
        };

        let master_key = alice.matrix.own_cross_signing().await.unwrap().master_key.unwrap();
        let other_key = MasterKey::new("fakemasterkey-registered-before");

        // Restored from the server only: no memory, then the peer record
        // with the master key registered in it.
        let cases = [
            (
                at(1, &chain[1]),
                &master_key,
                ChainComparison::Same,
                MasterKeyBinding::Accepted,
            ),
            (
                at(0, &chain[0]),
                &master_key,
                ChainComparison::Extended,
                MasterKeyBinding::Accepted,
            ),
            (
                at(0, &chain[1]),
                &master_key,
                ChainComparison::Forked,
                MasterKeyBinding::Accepted,
            ),
            (
                at(2, &chain[1]),
                &master_key,
                ChainComparison::Shorter,
                MasterKeyBinding::Accepted,
            ),
            // Another master key than the registered one: a peer record has
            // no time, so it asks for a confirmation.
            (
                at(1, &chain[1]),
                &other_key,
                ChainComparison::Same,
                MasterKeyBinding::Changed,
            ),
        ];
        for (n, (end, registered, expected, expected_binding)) in cases.into_iter().enumerate() {
            let bob = setup.regular_account(&format!("bob{n}"), 41 + n as u64).await;
            bob.identity
                .remember_chain_end(&alice_id, &end, registered)
                .await
                .unwrap();
            assert_eq!(bob.identity.remembered(&alice_id), Some(end.clone()));
            let check = bob.check(&alice_id).await;
            assert_eq!(comparison(&check), expected, "{end:?}");
            assert_eq!(binding(&check), expected_binding, "{end:?}");
            assert_eq!(remembered_from(&check), Some(alice_id.clone()));
            let remembered = check.key_identity.unwrap().remembered.unwrap();
            if expected.is_trusted() {
                assert_eq!(remembered, at(1, &chain[1]));
            } else {
                assert_eq!(remembered, end);
            }
        }

        // A shorter end does not replace a longer memory.
        let carol = setup.regular_account("carol", 50).await;
        carol.check(&alice_id).await;
        carol
            .identity
            .remember_chain_end(&alice_id, &at(0, &chain[0]), &other_key)
            .await
            .unwrap();
        assert_eq!(carol.identity.remembered(&alice_id), Some(at(1, &chain[1])));
        assert_eq!(binding(&carol.check(&alice_id).await), MasterKeyBinding::Accepted);

        let regular = carol
            .identity
            .remember_chain_end(&carol.user_id(), &at(0, &chain[0]), &master_key)
            .await
            .unwrap_err();
        assert_eq!(regular.kind, ErrorKind::InvalidInput);
    });
}

#[test]
fn the_root_id_on_another_account_is_only_recognised() {
    let setup = Setup::new();
    block_on(async {
        let hs2 = FakeMatrix::new(OTHER_SERVER);
        let alice = setup.key_account(80).await;
        let alice_id = alice.user_id();
        let bob = setup.federated_account("bob", 81, &hs2).await;
        assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::Consistent);

        // Alice rotates after Bob's check. Her old root key, which she
        // rotated away, gets an account on another server.
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        setup.clock.advance(Duration::from_secs(60));
        let elsewhere = setup.key_account_on(&hs2, OTHER_SERVER, 80).await;
        let moved_id = elsewhere.user_id();
        assert_eq!(root_id_of(&moved_id), root_id_of(&alice_id));
        assert_ne!(moved_id, alice_id);
        let mut events = bob.identity.subscribe();

        // Bob's device checks Alice's account first, so it knows the longer
        // chain and the old key shows as shorter.
        let shorter = bob.check(&moved_id).await;
        assert_eq!(comparison(&shorter), ChainComparison::Shorter);
        assert_eq!(shorter.verdict(), IdentityVerdict::Warning);
        assert_eq!(remembered_from(&shorter), Some(alice_id.clone()));
        assert_eq!(remembered_length(&shorter), Some(1));
        let refused = bob.identity.confirm_contact(&moved_id).unwrap_err();
        assert_eq!(refused.kind, ErrorKind::InvalidInput);

        // Alice moves: the other account shows her whole chain. Bob's device
        // recognises her, but asks before treating it as hers.
        elsewhere.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        assert_eq!(elsewhere.identity.chain(), alice.identity.chain());
        let moved = bob.check(&moved_id).await;
        assert_eq!(comparison(&moved), ChainComparison::Same);
        assert_eq!(binding(&moved), MasterKeyBinding::Changed);
        assert_eq!(moved.verdict(), IdentityVerdict::Changed);
        assert_eq!(remembered_from(&moved), Some(alice_id.clone()));
        assert_eq!(remembered_from(&bob.check(&alice_id).await), Some(alice_id.clone()));

        // Once Bob confirms, the other account is the original one, and
        // Alice's old account shows an older declaration.
        bob.identity.confirm_contact(&moved_id).unwrap();
        let confirmed = bob.check(&moved_id).await;
        assert_eq!(confirmed.verdict(), IdentityVerdict::Consistent);
        assert_eq!(remembered_from(&confirmed), Some(moved_id.clone()));
        let old = bob.check(&alice_id).await;
        assert_eq!(binding(&old), MasterKeyBinding::Replayed);
        assert_eq!(old.verdict(), IdentityVerdict::Warning);
        assert_eq!(remembered_from(&old), Some(moved_id.clone()));

        let received: Vec<IdentityEvent> = events.by_ref().take(4).collect().await;
        // Checking the other account checked Alice's again first, which
        // found her rotation.
        let IdentityEvent::ContactChanged(rechecked) = &received[0] else {
            panic!("{received:?}");
        };
        assert_eq!(rechecked.user_id, alice_id);
        assert_eq!(comparison(rechecked), ChainComparison::Extended);
        assert_eq!(
            received[1..],
            [
                IdentityEvent::ContactChanged(moved.clone()),
                IdentityEvent::ContactConfirmed {
                    user_id: moved_id.clone(),
                    master_key: moved.master_key.clone().unwrap(),
                    chain_end: moved.key_identity.clone().unwrap().remembered,
                },
                IdentityEvent::ContactChanged(old),
            ]
        );
    });
}

#[test]
fn sealed_records_open_only_for_the_same_account_room_and_purpose() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.regular_account("alice", 60).await;
        let bob = setup.regular_account("bob", 61).await;
        let room = RoomId::new("!room:hs1.usir.test");
        let other_room = RoomId::new("!other:hs1.usir.test");
        let record = json!({ "v": 1, "room_id": room.as_str(), "peer": "@bob:hs1.usir.test" });
        let ctx = "usir:dm-peer:v1";

        let sealed = alice.identity.seal(ctx, &room, &record).await.unwrap();
        assert_eq!(sealed["v"], 1);
        assert_eq!(sealed["format"], "usir-sealed-v1");
        assert_eq!(sealed["nonce"].as_str().unwrap().len(), 32);
        assert!(!sealed.to_string().contains("@bob"));
        assert_eq!(
            alice.identity.unseal(ctx, &room, &sealed).await.unwrap(),
            Some(record.clone())
        );

        // Another device of the same account has the same record key.
        let second = setup.server.logged_in_client("alice").await;
        let second = setup.provider(&second, 62);
        assert_eq!(second.unseal(ctx, &room, &sealed).await.unwrap(), Some(record.clone()));

        assert_eq!(alice.identity.unseal(ctx, &other_room, &sealed).await.unwrap(), None);
        assert_eq!(
            alice.identity.unseal("usir:other:v1", &room, &sealed).await.unwrap(),
            None
        );
        assert_eq!(bob.identity.unseal(ctx, &room, &sealed).await.unwrap(), None);
        let mut changed = sealed.clone();
        let ciphertext = changed["ciphertext"].as_str().unwrap().to_owned();
        let flipped = if ciphertext.starts_with('A') { "B" } else { "A" };
        changed["ciphertext"] = json!(format!("{flipped}{}", &ciphertext[1..]));
        assert_eq!(alice.identity.unseal(ctx, &room, &changed).await.unwrap(), None);
        let mut other_format = sealed.clone();
        other_format["format"] = json!("usir-sealed-v2");
        assert_eq!(alice.identity.unseal(ctx, &room, &other_format).await.unwrap(), None);
        assert_eq!(alice.identity.unseal(ctx, &room, &json!("text")).await.unwrap(), None);

        for bad in [
            json!({ "v": 1 }),
            json!({ "v": 1, "room_id": other_room.as_str() }),
            json!({ "v": 1.5, "room_id": room.as_str() }),
            json!([1, 2]),
        ] {
            let error = alice.identity.seal(ctx, &room, &bad).await.unwrap_err();
            assert_eq!(error.kind, ErrorKind::InvalidInput, "{bad}");
        }

        alice.identity.set_record_key_available(false);
        for error in [
            alice.identity.seal(ctx, &room, &record).await.unwrap_err(),
            alice.identity.unseal(ctx, &room, &sealed).await.unwrap_err(),
        ] {
            assert_eq!(code(error), (ErrorKind::NotFound, codes::RECORD_KEY_MISSING.into()));
        }
        alice.identity.set_record_key_available(true);

        setup.network.reset_record_key(&alice.user_id(), &SeededRng::new(63));
        assert_eq!(alice.identity.unseal(ctx, &room, &sealed).await.unwrap(), None);

        let logged_out = setup.device(64);
        let error = logged_out.identity.seal(ctx, &room, &record).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::Unauthorized);
    });
}

#[test]
fn confirmations_and_device_changes_are_events() {
    let setup = Setup::new();
    block_on(async {
        let alice = setup.key_account(70).await;
        let bob = setup.regular_account("bob", 71).await;
        let alice_id = alice.user_id();
        let mut events = bob.identity.subscribe();

        let unchecked = bob.identity.confirm_contact(&alice_id).unwrap_err();
        assert_eq!(unchecked.kind, ErrorKind::NotFound);
        let check = bob.check(&alice_id).await;
        bob.identity.confirm_contact(&alice_id).unwrap();
        bob.identity.devices_changed(&alice_id);

        let received: Vec<IdentityEvent> = events.by_ref().take(2).collect().await;
        assert_eq!(
            received,
            vec![
                IdentityEvent::ContactConfirmed {
                    user_id: alice_id.clone(),
                    master_key: check.master_key.unwrap(),
                    chain_end: Some(ChainEnd {
                        length: 0,
                        key: alice.identity.chain()[0].clone(),
                    }),
                },
                IdentityEvent::DevicesChanged { user_id: alice_id },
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
    // Not canonical: bits beyond the last byte.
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
