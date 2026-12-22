// SPDX-License-Identifier: AGPL-3.0-only

//! The identity conformance suite on the fake, and what only the fake has:
//! a rotation in its steps, a phone restored in the middle of one, and
//! everything a dishonest server can show of the secret storage of a key
//! identity.

use futures::executor::block_on;
use usir_types::Timestamp;
use usir_types::crypto::{OwnCrossSigning, PeerCrossSigning};
use usir_types::identity::{ContactAction, Registration};

use super::conformance::{CTX, IdentityHarness, Phone, START, Setup, code, declared, drain, passphrase};
use super::*;
use crate::clock::ManualClock;
use crate::matrix::{FakeMatrix, FakeMatrixClient};
use crate::platform::SeededRng;

pub(super) mod walk;

/// The harness that runs the suite against [`FakeIdentity`].
struct FakeIdentityHarness {
    network: FakeIdentityNetwork,
    clock: Arc<ManualClock>,
}

impl FakeIdentityHarness {
    fn new() -> Self {
        Self {
            network: FakeIdentityNetwork::new(),
            clock: Arc::new(ManualClock::new(Timestamp::from_millis(START))),
        }
    }
}

#[async_trait]
impl IdentityHarness for FakeIdentityHarness {
    type Provider = FakeIdentity;

    fn clock(&self) -> &ManualClock {
        &self.clock
    }

    fn provider(&self, matrix: Arc<dyn MatrixGateway>, crypto: Arc<dyn CryptoGateway>, seed: u64) -> FakeIdentity {
        let rng = Arc::new(SeededRng::new(seed));
        FakeIdentity::with_gateways(&self.network, matrix, crypto, self.clock.clone(), rng)
    }

    fn master_key(&self, key: &MasterKey) -> MasterKey {
        key.clone()
    }

    fn declaration(&self, user: &UserId) -> Option<FakeDeclaration> {
        self.network.declaration(user)
    }

    fn set_declaration(&self, user: &UserId, declaration: Option<FakeDeclaration>) {
        self.network.set_declaration(user, declaration);
    }

    fn keep_declarations(&self, user: &UserId, keep: bool) {
        self.network.keep_declarations(user, keep);
    }

    fn set_reachable(&self, server_name: &str, reachable: bool) {
        self.network.set_reachable(server_name, reachable);
    }

    async fn rotate_key(&self, _: &FakeMatrix, provider: &FakeIdentity) -> OwnKeyIdentity {
        provider.rotate_key(MnemonicLanguage::English).await.unwrap().identity
    }

    async fn store_cross_signing_keys(&self, provider: &FakeIdentity, made: &MasterKey) {
        provider.store_cross_signing_keys(made).await.unwrap();
    }

    async fn copy_key_identity(&self, from: &FakeIdentity, to: &FakeIdentity) {
        to.copy_key_identity_from(from);
    }

    async fn chain(&self, provider: &FakeIdentity) -> Vec<IdentityPublicKey> {
        provider.chain()
    }

    async fn remembered(&self, provider: &FakeIdentity, user: &UserId) -> Option<ChainEnd> {
        provider.remembered(user)
    }

    fn set_storage_opens(&self, provider: &FakeIdentity, opens: bool) {
        provider.set_storage_opens(opens);
    }

    async fn reset_record_key(&self, provider: &FakeIdentity) {
        let user = provider.own_session().unwrap().user_id;
        self.network.reset_record_key(&user, &SeededRng::new(153));
    }

    async fn hide_record_key(&self, _: &FakeMatrix, provider: &FakeIdentity) {
        let own = provider.own_session().unwrap();
        self.network
            .show_secret(&own.user_id, &seed_key(&own.chain), FakeSecretName::RecordKey, None);
    }

    async fn write_newer_chain(&self, provider: &FakeIdentity) {
        let own = provider.own_session().unwrap();
        let (key, name) = (seed_key(&own.chain), FakeSecretName::IdentityChain);
        self.network.write_secret(&own.user_id, &key, name, FakeSecret::Newer);
    }

    async fn newer_chain_is_there(&self, provider: &FakeIdentity) -> bool {
        let own = provider.own_session().unwrap();
        let (key, name) = (seed_key(&own.chain), FakeSecretName::IdentityChain);
        self.network.secret(&own.user_id, &key, name) == Some(FakeSecret::Newer)
    }

    fn key_login_is_signed_by(&self, key: &IdentityPublicKey, object: &Value) -> bool {
        key_login_is_signed_by(key, object)
    }

    fn key_reauth_is_signed_by(&self, key: &IdentityPublicKey, object: &Value) -> bool {
        key_reauth_is_signed_by(key, object)
    }
}

crate::identity_conformance_tests!(FakeIdentityHarness::new());

/// Rotates the key of `phone` as [`Setup::rotate`] does. Returns the new
/// mnemonic.
async fn rotate(setup: &Setup<'_, FakeIdentityHarness>, phone: &Phone<'_, FakeIdentityHarness>) -> String {
    let new = phone.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
    setup.go_on_with_rotation(phone).await;
    new.mnemonic.expose().to_owned()
}

/// A phone restored with `mnemonic`, the current one of the account `user`,
/// and nothing else: it finds its chain on the servers. It holds no
/// cross-signing keys yet.
async fn restored<'a>(
    setup: &Setup<'a, FakeIdentityHarness>,
    user: &UserId,
    mnemonic: &str,
    seed: u64,
) -> Phone<'a, FakeIdentityHarness> {
    let phone = setup.phone(seed);
    phone.log_in(&setup.server, user).await;
    let own = phone.identity.restore_rotated_key_identity(mnemonic).unwrap();
    assert_eq!(own.expect("a chain that ends with the mnemonic's key").user_id, *user);
    phone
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
        self.fetch_peer_cross_signing(user).await
    }

    async fn fetch_peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        let peer = self.home.fetch_peer_cross_signing(user).await?;
        Ok(PeerCrossSigning {
            verified: peer.verified || self.signed_users,
            ..peer
        })
    }
}

/// A phone lost between steps 3 and 5 of a rotation. One restored with the
/// new mnemonic finds its chain in the transition secret and nothing else
/// under its seed's key: it takes no old key over, reads no record that
/// whoever holds the old seed could have sealed, and finishes the rotation
/// with keys of its own.
#[test]
fn a_phone_restored_halfway_finishes_the_rotation() {
    let harness = FakeIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(185).await;
        let alice_id = alice.user_id();
        alice.identity.set_up_record_key(None).await.unwrap();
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
        let restored = restored(&setup, &alice_id, new.mnemonic.expose(), 187).await;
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
        let early = restored.identity.set_up_record_key(None).await.unwrap_err();
        assert_eq!(
            code(early),
            (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
        );

        setup.go_on_with_rotation(&restored).await;
        restored.identity.set_up_record_key(None).await.unwrap();
        restored.identity.finish_rotation().unwrap();
        assert_eq!(
            restored.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );
        assert_eq!(
            setup.harness.network.declaration(&alice_id),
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
    let harness = FakeIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(188).await;
        let alice_id = alice.user_id();
        let root_mnemonic = alice.mnemonic.clone().unwrap();
        let phone = setup.phone(189);
        phone.log_in(&setup.server, &alice_id).await;
        let restore = |mnemonic: &str| {
            let identity = setup.phone_of(phone.client.clone(), 1).identity;
            let own = identity.restore_rotated_key_identity(mnemonic).unwrap();
            assert_eq!(own.is_some(), !identity.chain().is_empty());
            own.map(|_| identity.chain())
        };
        let shorter = setup.harness.network.declaration(&alice_id);
        setup.harness.network.set_declaration(&alice_id, None);
        assert_eq!(restore(&root_mnemonic), Some(alice.identity.chain()));

        let mnemonic = rotate(&setup, &alice).await;
        let chain = alice.identity.chain();
        let key = seed_key(&chain);
        let kept = Some(FakeSecret::Chain(chain.clone()));
        let spoiled = Some(FakeSecret::Unreadable);
        let current = setup.harness.network.declaration(&alice_id);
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
                setup.harness.network.show_secret(&alice_id, &key, name, secret.clone());
            };
            show(FakeSecretName::IdentityChain, identity_chain);
            show(FakeSecretName::KeyRotation, key_rotation);
            setup.harness.network.set_declaration(&alice_id, declaration.clone());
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
    let harness = FakeIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(250).await;
        let alice_id = alice.user_id();
        let mnemonic = rotate(&setup, &alice).await;
        alice.identity.set_up_record_key(None).await.unwrap();
        alice.identity.finish_rotation().unwrap();
        let secret = passphrase("the passphrase of the second seed");
        alice.client.enable_recovery(&secret).await.unwrap();
        let second = restored(&setup, &alice_id, &mnemonic, 251).await;
        second.client.recover(&secret).await.unwrap();
        assert_eq!(
            second.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );
        let old_key = seed_key(&alice.identity.chain());
        let under_the_old_key =
            || FakeSecretName::ALL.map(|name| setup.harness.network.secret(&alice_id, &old_key, name));
        let before = under_the_old_key();

        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        assert_eq!(under_the_old_key(), before);
        let new_key = seed_key(&alice.identity.chain());
        let transition = setup
            .harness
            .network
            .secret(&alice_id, &new_key, FakeSecretName::KeyRotation);
        assert_eq!(transition, Some(FakeSecret::Chain(alice.identity.chain())));
        assert_eq!(
            second.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );
        // It never signed a declaration itself, and still signs one.
        setup.harness.network.set_declaration(&alice_id, None);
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
            setup
                .harness
                .network
                .secret(&alice_id, &new_key, FakeSecretName::KeyRotation),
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
    let harness = FakeIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(252).await;
        let alice_id = alice.user_id();
        let shorter = setup.harness.network.declaration(&alice_id);
        let mnemonic = rotate(&setup, &alice).await;
        let secret = passphrase("the passphrase of the second seed");
        alice.client.enable_recovery(&secret).await.unwrap();
        let restored = restored(&setup, &alice_id, &mnemonic, 253).await;
        restored.client.recover(&secret).await.unwrap();
        let genuine = setup.harness.network.declaration(&alice_id);

        let key = seed_key(&alice.identity.chain());
        for name in FakeSecretName::ALL {
            setup.harness.network.show_secret(&alice_id, &key, name, None);
        }
        let failing = Some(FakeDeclaration::Invalid {
            reason: "malformed".into(),
        });
        for shown in [None, shorter, failing] {
            setup.harness.network.set_declaration(&alice_id, shown.clone());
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
            assert_eq!(setup.harness.network.declaration(&alice_id), genuine);
            assert_eq!(
                restored.identity.check_own_declaration().await.unwrap(),
                OwnDeclaration::Published
            );
        }
    });
}

/// From when the server accepts a rotation until the reset, whoever holds
/// the old seed has the user-signing key of the phone that rotates too: what
/// it signed does not count then. What the user verified in person on that
/// phone does.
#[test]
fn no_user_signature_counts_halfway_through_a_rotation() {
    let harness = FakeIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(262).await;
        let crypto = Turned::new(&alice.client, true);
        let identity = FakeIdentity::with_gateways(
            &setup.harness.network,
            Arc::new(alice.client.clone()),
            crypto,
            setup.harness.clock.clone(),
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
struct Replay<'a> {
    setup: Setup<'a, FakeIdentityHarness>,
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

impl<'a> Replay<'a> {
    async fn new(harness: &'a FakeIdentityHarness) -> Self {
        let setup = Setup::new(harness);
        let stranger = setup.stranger_key(270).await;
        let phone = setup.key_account(271).await;
        let user_id = phone.user_id();
        let crypto = Turned::new(&phone.client, false);
        let identity = FakeIdentity::with_gateways(
            &setup.harness.network,
            Arc::new(phone.client.clone()),
            crypto.clone(),
            setup.harness.clock.clone(),
            Arc::new(SeededRng::new(272)),
        );
        identity.copy_key_identity_from(&phone.identity);
        let restored = setup.phone(273);
        restored.log_in(&setup.server, &user_id).await;
        let mut replay = Self {
            master_keys: vec![(phone.master_key().await, 1)],
            declarations: vec![None, setup.harness.network.declaration(&user_id)],
            sealed: Vec::new(),
            setup,
            user_id,
            identity,
            crypto,
            restored: restored.client,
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
        self.declarations
            .push(self.setup.harness.network.declaration(&self.user_id));
    }

    async fn set_up_record_key(&mut self) {
        self.identity.set_up_record_key(None).await.unwrap();
        let record = json!({ "v": 1, "room_id": DM });
        let sealed = self.identity.seal(CTX, &RoomId::new(DM), &record).await.unwrap();
        self.sealed.push((sealed, self.identity.chain().len()));
    }

    /// Everything the server can show under the key of the current seed:
    /// for each secret none, a spoiled one, or any value ever written there.
    fn shows(&self) -> Vec<Vec<(FakeSecretName, Option<FakeSecret>)>> {
        let key = seed_key(&self.identity.chain());
        let written = self.setup.harness.network.written_secrets(&self.user_id);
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
        let network = self.setup.harness.network.lock().clone();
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
                        *self.setup.harness.network.lock() = network.clone();
                        for (name, secret) in &show {
                            self.setup.harness.network.show_secret(
                                &self.user_id,
                                &seed_key(&chain),
                                *name,
                                secret.clone(),
                            );
                        }
                        self.setup
                            .harness
                            .network
                            .set_declaration(&self.user_id, declaration.clone());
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
        *self.setup.harness.network.lock() = network;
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
            &self.setup.harness.network,
            Arc::new(self.restored.clone()),
            crypto,
            self.setup.harness.clock.clone(),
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
            .harness
            .network
            .written_secrets(&self.user_id)
            .iter()
            .any(|(key, name, _)| *key == seed_key(&chain) && *name == FakeSecretName::MasterKey);

        // The declaration of whoever holds a retired key is said to be one,
        // whether this phone can publish or not.
        let own = identity.check_own_declaration().await.unwrap();
        let fork = match self.setup.harness.network.declaration(&self.user_id) {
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
            let shown = self.setup.harness.network.declaration(&self.user_id);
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

        let set_up = identity.set_up_record_key(None).await;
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
        let written = self.setup.harness.network.written_secrets(&self.user_id);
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
    let harness = FakeIdentityHarness::new();
    block_on(async {
        let mut replay = Replay::new(&harness).await;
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
fn device_changes_are_events() {
    let harness = FakeIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let bob = setup.regular_account("bob", 161).await;
        let carol_id = setup.regular_account("carol", 162).await.user_id();
        let mut events = bob.identity.subscribe();
        bob.identity.devices_changed(&carol_id);
        let changed = IdentityEvent::DevicesChanged { user_id: carol_id };
        assert_eq!(drain(&mut events), [changed]);
    });
}

/// A master key from before a rotation never goes under the new seed's key,
/// also when the server refused the reset: the app wrote down which one the
/// reset made, and this phone holds another.
#[test]
fn the_old_cross_signing_keys_are_not_stored_after_a_rotation() {
    let harness = FakeIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(164).await;
        alice.identity.rotate_key(MnemonicLanguage::English).await.unwrap();
        let made = setup.master_key("other");
        for _ in 0..2 {
            let refused = alice.identity.store_cross_signing_keys(&made).await.unwrap_err();
            assert_eq!(
                code(refused),
                (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
            );
        }
        setup.go_on_with_rotation(&alice).await;
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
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
