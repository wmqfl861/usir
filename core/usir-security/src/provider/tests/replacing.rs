// SPDX-License-Identifier: AGPL-3.0-only

//! Replacing the key of a key identity ([`DeviceIdentity::replace_key`]):
//! whether the new key brings everything back afterwards, and the one from
//! before opens nothing of what is new, wherever it was interrupted.

use futures::poll;
use usir_testkit::identity::conformance::declared;
use usir_testkit::server_api::FakeServer;
use usir_types::error_codes::{
    USIR_AUTH_KEY_CHAIN_FULL, USIR_AUTH_KEY_NOT_REGISTERED, USIR_AUTH_KEY_ROTATION_CONFLICT,
    USIR_AUTH_KEY_ROTATION_INVALID, USIR_AUTH_KEY_SUPERSEDED,
};
use usir_types::identity::{ChainComparison, MasterKeyBinding, RotationNotice};
use usir_types::key_rotation::KEY_ROTATION_SECRET;
use usir_types::server_api::KeyLogin;
use usir_types::{Clock, ServerApi as _};

use super::network::Reached;
use super::recovering::Real;
use super::resetting::{Before, backup, is_another, is_as_before, logged_in_again, opened_again, with_everything};
use super::setting_up::{
    BACKUP_SECRET, DAY, DEFAULT_KEY, MASTER_SECRET, damage, default_key, reads_message, try_to_write,
    with_the_words_of, write_another,
};
use super::*;
use crate::stored_key::StoredKey;

/// For a replacement that nobody watches.
pub(super) const QUIET: Stages<'static> = &|_| {};

/// What the key brings back out of secret storage.
const SECRETS: [&str; 6] = [
    MASTER_SECRET,
    "m.cross_signing.self_signing",
    "m.cross_signing.user_signing",
    BACKUP_SECRET,
    RECORD_KEY_SECRET,
    IDENTITY_CHAIN_SECRET,
];

/// A server that takes new keys.
pub(super) struct World<'a> {
    pub(super) setup: Setup<'a, RealIdentityHarness>,
    pub(super) accounts: FakeServer,
    clock: Arc<dyn Clock>,
}

/// The phone of a key identity with everything, and a new key that waits
/// there, which the user has a backup of.
pub(super) struct Replacing<'a> {
    pub(super) before: Before<'a>,
    old: StoredKey,
    pub(super) new: StoredKey,
}

impl<'a> World<'a> {
    pub(super) fn new(harness: &'a RealIdentityHarness) -> Self {
        Self::with_clock(harness, harness.clock.clone())
    }

    /// The server goes by `clock`.
    fn with_clock(harness: &'a RealIdentityHarness, clock: Arc<dyn Clock>) -> Self {
        let server = FakeMatrix::with_clock(SERVER, clock.clone());
        Self {
            accounts: FakeServer::new(&server),
            setup: Setup { harness, server },
            clock,
        }
    }

    /// The server as `phone` reaches it, which is logged in.
    pub(super) fn reached_by(&self, phone: &Real<'_>) -> Reached {
        let token = phone.client.session().unwrap().access_token;
        Reached {
            api: self.accounts.api(Some(&token)),
            network: self.setup.harness.network.clone(),
            says: None,
        }
    }

    pub(super) async fn about_to_replace(&self, seed: u64) -> Replacing<'a> {
        let before = with_everything(&self.setup, true, seed).await;
        let phone = &before.phone;
        self.accounts.add_key_account(&phone.chain().await);
        let old = StoredKey::read(&*phone.identity.secrets).await.unwrap().unwrap();
        let new = phone.identity.prepare_replacement(MnemonicLanguage::English).await;
        let new = new.unwrap();
        phone.identity.next_key_is_backed_up(&new.public_key()).await.unwrap();
        Replacing { before, old, new }
    }

    /// Somebody with the old key says that they have replaced it with a key of
    /// their own (`seed`), and that `master_key` is theirs.
    async fn forks(&self, replacing: &Replacing<'_>, master_key: &MasterKey, seed: u64) {
        let theirs = self.setup.stranger_key(seed).await;
        let fork = [replacing.old.public_key(), theirs];
        let user = replacing.before.phone.user_id();
        let says = declared(&user, &fork, master_key, START + DAY_MS);
        self.setup.harness.set_declaration(&user, says);
    }

    /// Whose login works with `key` now.
    pub(super) async fn lets_in(&self, key: &StoredKey) -> Result<UserId> {
        let api = self.accounts.api(None);
        let challenge = api.key_challenge(None).await?.challenge;
        let login = KeyLogin {
            public_key: key.public_key(),
            user_id: None,
            signature: key.sign_login(&challenge, self.clock.now())?,
            login_only: true,
            answer: None,
            invite_code: None,
        };
        Ok(api.verify_key(&login).await?.user_id)
    }

    /// Another phone, on which the user has logged in with `key`.
    async fn with_the_key(&self, key: &StoredKey, seed: u64) -> Real<'a> {
        let phone = self.setup.phone(seed);
        key.store(&*phone.identity.secrets).await.unwrap();
        phone.log_in(&self.setup.server, key.user_id()).await;
        phone.client.sync_once(Duration::ZERO).await.unwrap();
        phone
    }
}

/// What the user of `phone` is told about the account.
pub(super) async fn concerns(phone: &Real<'_>) -> Vec<Concern> {
    phone.identity.standing().await.unwrap().concerns
}

/// The copies of `secret` that the server has for `user`, by the keys they
/// are under.
fn copies(world: &World<'_>, user: &UserId, secret: &str) -> Vec<String> {
    let kept = world.setup.server.account_data(user, secret);
    let copies = kept.as_ref().and_then(|kept| kept["encrypted"].as_object());
    copies.map_or_else(Vec::new, |copies| copies.keys().cloned().collect())
}

/// How many keys the declaration of `user` names.
fn declared_keys(world: &World<'_>, user: &UserId) -> usize {
    match world.setup.harness.network.declaration(user) {
        Some(FakeDeclaration::Signed { chain, .. }) => chain.len(),
        other => panic!("no signed declaration: {other:?}"),
    }
}

/// Everything that `phone` has is new since `before` and goes with `new`,
/// which brings it all back on another phone. `old` opens nothing.
async fn everything_is_new(world: &World<'_>, phone: &Real<'_>, replacing: &Replacing<'_>, what: &str) {
    let Replacing { before, old, new } = replacing;
    let (setup, user) = (&world.setup, phone.user_id());
    assert!(is_another(setup, before), "{what}");
    assert_ne!(backup(setup, phone), before.backup, "{what}");
    assert_ne!(sealed_with(&phone.identity).await, before.record_key, "{what}");
    let shown = setup.harness.network.declaration(&user).expect(what);
    let FakeDeclaration::Signed { chain, master_key, .. } = &shown else {
        panic!("{what}: {shown:?}");
    };
    assert_eq!(*chain, [old.public_key(), new.public_key()], "{what}");
    assert_eq!(*master_key, phone.master_key().await, "{what}");
    let notice = Some(RotationNotice {
        rotations: 1,
        content: setup.harness.notice(&user, &shown),
    });
    assert_eq!(phone.identity.rotation_notice().await, Ok(notice.clone()), "{what}");

    let default = default_key(setup, &user);
    for secret in SECRETS {
        let under = copies(world, &user, secret);
        assert_eq!(under.len(), 1, "{what}: {secret}");
        assert!(default.ends_with(&under[0]), "{what}: {secret}");
    }
    assert!(copies(world, &user, KEY_ROTATION_SECRET).is_empty(), "{what}");
    for (key, opens) in [(new, true), (old, false)] {
        let recovery = key.0.recovery().unwrap();
        let opened = phone.client.opens_recovery_key(&recovery).await.expect(what);
        assert_eq!(opened, opens, "{what}");
    }

    let (room, record) = dm();
    let sealed = phone.identity.seal(CTX, &room, &record).await.expect(what);
    let declared = setup.harness.network.profile(&user);
    let next = world.with_the_key(new, 1990).await;
    let set_up = next.identity.set_up_with(&world.reached_by(&next), QUIET).await;
    assert_eq!(set_up, Ok(SetUp::Ready), "{what}");
    assert_eq!(next.master_key().await, phone.master_key().await, "{what}");
    assert_eq!(setup.harness.network.profile(&user), declared, "{what}");
    assert_eq!(next.identity.rotation_notice().await, Ok(notice), "{what}");
    assert_eq!(concerns(&next).await, [], "{what}");
    let opened = next.identity.unseal(CTX, &room, &sealed).await.expect(what);
    assert_eq!(opened, Unsealed::Record(record), "{what}");
    for message in &before.messages {
        assert!(reads_message(&next, message).await, "{what}: {message:?}");
    }
    // Phones with a key that has taken the place of another leave that alone.
    let note = phone.client.recovery_note().await.unwrap().expect(what);
    assert_eq!(note.master_key, before.master_key, "{what}");

    let (room, message) = write_another(phone, &before.messages[0].0).await;
    for (version, expected) in [(&backup(setup, phone), true), (&before.backup, false)] {
        let is_there = setup.server.is_backed_up(&user, version, &room, &message).unwrap();
        assert_eq!(is_there, expected, "{what}: {version}");
    }
}

/// The new key has taken the place of the old one, and nothing is left to do
/// on the phone. The user hears of that, once.
async fn is_replaced(world: &World<'_>, replacing: &Replacing<'_>, what: &str) {
    let phone = &replacing.before.phone;
    assert_eq!(concerns(phone).await, [Concern::KeyReplaced], "{what}");
    phone.identity.was_read(Concern::KeyReplaced).await.unwrap();
    is_in_place(world, replacing, what).await;
}

/// The same, when the user has read that, or does not hear of it.
async fn is_in_place(world: &World<'_>, replacing: &Replacing<'_>, what: &str) {
    let Replacing { before, old, new } = replacing;
    let phone = &before.phone;
    let refused = world.lets_in(old).await.expect_err(what);
    assert_eq!(refused.code, USIR_AUTH_KEY_SUPERSEDED, "{what}");
    assert_eq!(world.lets_in(new).await, Ok(phone.user_id()), "{what}");

    assert_eq!(phone.identity.replacement().await, Ok(Replacement::None), "{what}");
    assert!(!phone.client.paused_for_key_rotation().unwrap(), "{what}");
    assert!(new.is_here(&*phone.identity.secrets).await.expect(what), "{what}");
    let names = world.setup.harness.secrets(&phone.identity).store.names();
    assert_eq!(names.len(), 2, "{what}: {names:?}");
    assert_eq!(concerns(phone).await, [], "{what}");
    for record in [RENEWAL_RECORD, NEWS_RECORD] {
        let kept = phone.identity.archive.record(MODULE, record).await.unwrap();
        assert_eq!(kept, None, "{what}: {record}");
    }
    everything_is_new(world, phone, replacing, what).await;

    world.setup.harness.network.requests();
    let set_up = phone.identity.set_up_with(&world.reached_by(phone), QUIET).await;
    assert_eq!(set_up, Ok(SetUp::Ready), "{what}");
    let asked = world.setup.harness.network.requests();
    assert!(asked.len() <= 3, "{what}: {asked:?}");
    assert_eq!(concerns(phone).await, [], "{what}");
}

/// The server has not taken the new key, and everything is as it was. The new
/// key still waits, or does not when it `is_dropped`.
async fn is_not_replaced(world: &World<'_>, replacing: &Replacing<'_>, is_dropped: bool, what: &str) {
    let Replacing { before, old, new } = replacing;
    let phone = &before.phone;
    assert_eq!(world.lets_in(old).await, Ok(phone.user_id()), "{what}");
    let refused = world.lets_in(new).await.expect_err(what);
    assert_eq!(refused.code, USIR_AUTH_KEY_NOT_REGISTERED, "{what}");
    let waits = match is_dropped {
        true => Replacement::None,
        false => Replacement::Prepared { backed_up: true },
    };
    assert_eq!(phone.identity.replacement().await, Ok(waits), "{what}");
    let next = phone.identity.next_key().await.expect(what);
    assert_eq!(next.is_none(), is_dropped, "{what}");
    assert!(!phone.client.paused_for_key_rotation().unwrap(), "{what}");
    assert_eq!(concerns(phone).await, [], "{what}");
    is_as_before(&world.setup, before, what).await;
}

/// The good case: the key is another one, and with it all that it opens. The
/// contacts see the longer chain and the new identity.
#[test]
fn a_new_key_takes_the_place_of_the_old_one() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1700).await;
        let phone = &replacing.before.phone;
        let bob = world.setup.regular_account("bob", 1701).await;
        bob.check(&phone.user_id()).await;
        let mut events = phone.identity.subscribe();

        let stages = Mutex::new(Vec::new());
        let hears = |stage| lock(&stages).push(stage);
        let replaced = phone.identity.replace_key(&world.reached_by(phone), &hears).await;
        assert_eq!(replaced, Ok(SetUp::Ready));
        let expected = [
            ReplacementStage::Submit,
            ReplacementStage::Submit,
            ReplacementStage::Identity,
            ReplacementStage::Messages,
        ];
        assert_eq!(*lock(&stages), expected);
        assert_eq!(
            drain(&mut events),
            [IdentityEvent::RotationDeclared, IdentityEvent::RecordKeyChanged]
        );
        is_replaced(&world, &replacing, "in one go").await;
        let seen = bob.check(&phone.user_id()).await;
        let (chain, master_key) = (ChainComparison::Extended, MasterKeyBinding::Changed);
        assert_eq!(valid(&seen), (chain, master_key));
    });
}

/// What is left on the phone after a replacement stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Left {
    Everything,
    /// The app has made its modules anew.
    NoModules,
    /// The app was closed and opened again.
    Nothing,
    /// And the archive has lost what this phone was in the middle of.
    NoRecord,
    /// The server logged the phone out, and the user has logged in on it again.
    NewLogin,
}

/// What happens after that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    /// The app goes on by itself.
    ByItself,
    /// The user tries once more.
    Again,
    /// The user does not want it any more.
    Drops,
}

const WAYS: [(Left, Then); 7] = [
    (Left::Everything, Then::Again),
    (Left::Everything, Then::Drops),
    (Left::NoModules, Then::ByItself),
    (Left::Nothing, Then::ByItself),
    (Left::Nothing, Then::Again),
    (Left::NoRecord, Then::ByItself),
    (Left::NewLogin, Then::ByItself),
];

/// Goes on with a replacement on the phone that stopped, and looks at how that
/// ends. Answers how far it was.
async fn goes_on(world: &World<'_>, mut replacing: Replacing<'_>, way: (Left, Then), what: &str) -> Replacement {
    let (left, then) = way;
    let (setup, network) = (&world.setup, &world.setup.harness.network);
    match left {
        Left::Everything => {}
        Left::NoModules => replacing.before.phone.identity = restarted(&replacing.before.phone.identity),
        Left::Nothing | Left::NoRecord => {
            replacing.before.phone = opened_again(setup, &replacing.before.phone).await;
        }
        Left::NewLogin => replacing.before.phone = logged_in_again(setup, &replacing.before.phone).await,
    }
    let phone = &replacing.before.phone;
    let server = world.reached_by(phone);
    if left == Left::NoRecord {
        let lost = phone.identity.write_record(RENEWAL_RECORD.to_owned(), None);
        lost.await.unwrap();
    }

    let found = phone.identity.replacement().await.expect(what);
    let is_taken = world.lets_in(&replacing.new).await.is_ok();
    if left != Left::Everything {
        // The app is opened without a connection. As long as somebody with
        // the old key could read it, nothing goes out.
        network.set_offline(true);
        let refused = phone.identity.set_up_with(&server, QUIET).await.expect_err(what);
        assert_eq!(refused.kind, ErrorKind::Network, "{what}: {refused:?}");
        network.set_offline(false);
        assert_eq!(phone.identity.replacement().await, Ok(found), "{what}");
    }
    let room = replacing.before.messages[0].0.clone();
    match try_to_write(phone, &room).await {
        Err(error) => {
            assert_eq!(error.code, matrix_codes::KEY_ROTATION_UNDER_WAY, "{what}");
            assert!(left == Left::Everything || found == Replacement::UnderWay, "{what}");
        }
        Ok(message) => {
            let (user, before) = (phone.user_id(), &replacing.before.backup);
            if is_taken {
                let is_there = setup.server.is_backed_up(&user, before, &message.0, &message.1);
                assert_eq!(is_there, Ok(false), "{what}: {found:?}");
                // The contacts can see whose it is. Nobody has seen a new
                // device yet, whoever has logged in on it.
                if left != Left::NewLogin {
                    assert_eq!(declared_keys(world, &user), 2, "{what}: {found:?}");
                }
            } else {
                // From the moment on that the user hears that it is under way.
                assert!(left == Left::NewLogin || found != Replacement::UnderWay, "{what}");
            }
            replacing.before.messages.push(message);
        }
    }
    let phone = &replacing.before.phone;

    match then {
        Then::ByItself => {}
        Then::Again => match phone.identity.replace_key(&server, QUIET).await {
            Err(error) => {
                assert_eq!(error.kind, ErrorKind::NotFound, "{what}: {error:?}");
                assert_eq!(found, Replacement::None, "{what}");
            }
            replaced => assert_eq!(replaced, Ok(SetUp::Ready), "{what}"),
        },
        Then::Drops => match phone.identity.discard_next_key().await {
            Err(error) => {
                assert_eq!(error.code, matrix_codes::KEY_ROTATION_UNDER_WAY, "{what}: {error:?}");
                assert_eq!(found, Replacement::UnderWay, "{what}");
            }
            Ok(()) => assert_ne!(found, Replacement::UnderWay, "{what}"),
        },
    }
    let set_up = phone.identity.set_up_with(&server, QUIET).await;
    assert_eq!(set_up, Ok(SetUp::Ready), "{what}");
    if left == Left::NewLogin {
        // It backs up now what it sent before it had the key backup.
        sync(world.setup.harness, phone).await;
    }
    match (found, then) {
        (Replacement::Prepared { .. }, Then::Drops) => {
            is_not_replaced(world, &replacing, true, what).await;
            assert!(
                copies(world, &phone.user_id(), KEY_ROTATION_SECRET).is_empty(),
                "{what}"
            );
        }
        (Replacement::Prepared { .. }, Then::ByItself) => {
            is_not_replaced(world, &replacing, false, what).await;
            let replaced = phone.identity.replace_key(&server, QUIET).await;
            assert_eq!(replaced, Ok(SetUp::Ready), "{what}");
            is_replaced(world, &replacing, what).await;
        }
        // What it had to tell the user in the end went with the record.
        (Replacement::None, _) if left == Left::NoRecord && concerns(phone).await.is_empty() => {
            is_in_place(world, &replacing, what).await;
        }
        _ => is_replaced(world, &replacing, what).await,
    }
    found
}

/// What the phone sends as soon as it may has a key of its own, also in a room
/// that it wrote in before. Only the new key backup has it: the last one is
/// still there then, for whoever has the old key.
#[test]
fn it_writes_with_new_keys_from_the_start() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1910).await;
        let before = &replacing.before;
        let phone = &before.phone;
        let server = world.reached_by(phone);
        harness.network.break_at("finish_key_rotation", false);
        let broken = phone.identity.replace_key(&server, QUIET).await;
        assert_eq!(broken.unwrap_err().kind, ErrorKind::Network);
        assert!(!phone.client.paused_for_key_rotation().unwrap());

        // At once: a login of another phone ends the session as well.
        let (room, message) = write_another(phone, &before.messages[0].0).await;
        for (version, expected) in [(&backup(&world.setup, phone), true), (&before.backup, false)] {
            let is_there = world
                .setup
                .server
                .is_backed_up(&phone.user_id(), version, &room, &message);
            assert_eq!(is_there, Ok(expected), "{version}");
        }
        assert_eq!(phone.identity.set_up_with(&server, QUIET).await, Ok(SetUp::Ready));
        is_replaced(&world, &replacing, "after that").await;
    });
}

/// Something is not there any more by the time that the phone has made it all:
/// the server has lost it, or somebody else has taken it away. The next run
/// makes it once more.
#[test]
fn what_goes_missing_meanwhile_is_there_in_the_end() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let others = [DEFAULT_KEY, "the key backup", "the identity"];
        for (n, what) in SECRETS.into_iter().chain(others).enumerate() {
            let replacing = world.about_to_replace(1920 + n as u64).await;
            let phone = &replacing.before.phone;
            let (server, user) = (world.reached_by(phone), phone.user_id());
            harness.network.break_at("finish_key_rotation", false);
            let broken = phone.identity.replace_key(&server, QUIET).await;
            assert_eq!(broken.unwrap_err().kind, ErrorKind::Network, "{what}");
            let fake = &world.setup.server;
            match what {
                "the key backup" => fake.delete_key_backup(&user, &backup(&world.setup, phone)).unwrap(),
                "the identity" => drop(world.setup.reset_cross_signing(phone).await),
                data => {
                    assert!(fake.account_data(&user, data).is_some(), "{what}");
                    fake.set_account_data(&user, data, None).unwrap();
                }
            }
            let set_up = phone.identity.set_up_with(&server, QUIET).await;
            assert_eq!(set_up, Ok(SetUp::Ready), "{what}");
            is_replaced(&world, &replacing, what).await;
        }
    });
}

/// The server has logged the phone out before it took the new key, and the user
/// has logged in on it again. It holds back what it would send all the same.
#[test]
fn a_new_login_writes_nothing_meanwhile_either() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let mut replacing = world.about_to_replace(1930).await;
        let phone = &replacing.before.phone;
        harness.network.break_at("rotate_key", false);
        let broken = phone.identity.replace_key(&world.reached_by(phone), QUIET).await;
        assert_eq!(broken.unwrap_err().kind, ErrorKind::Network);
        let phone = logged_in_again(&world.setup, phone).await;
        assert!(!phone.client.paused_for_key_rotation().unwrap());

        let server = world.reached_by(&phone);
        harness.network.slow_down("rotate_key");
        let writing = async {
            harness.network.slow_request().await;
            try_to_write(&phone, &replacing.before.messages[0].0).await
        };
        let (set_up, written) = join(phone.identity.set_up_with(&server, QUIET), writing).await;
        assert_eq!(set_up, Ok(SetUp::Ready));
        assert_eq!(written.unwrap_err().code, matrix_codes::KEY_ROTATION_UNDER_WAY);
        replacing.before.phone = phone;
        is_replaced(&world, &replacing, "after another login").await;
    });
}

/// How far the replacements were that a test has interrupted.
#[derive(Debug, Default)]
struct Found {
    prepared: usize,
    under_way: usize,
}

impl Found {
    fn count(&mut self, found: Replacement) {
        match found {
            Replacement::Prepared { .. } => self.prepared += 1,
            Replacement::UnderWay => self.under_way += 1,
            Replacement::None => {}
        }
    }
}

/// A connection that breaks at any request, whether or not the server still
/// heard of it, leaves the account with the old key and all that goes with it,
/// or on the way to the new one. That it reaches whichever way it goes on.
/// Meanwhile nothing goes out that somebody with the old key could read.
#[test]
fn it_goes_on_wherever_the_connection_broke() {
    block_on(async {
        for (heard, way) in [false, true].into_iter().flat_map(|heard| WAYS.map(|way| (heard, way))) {
            let mut found = Found::default();
            for answered in 0.. {
                let what = format!("{answered} answered, heard: {heard}, {way:?}");
                let harness = RealIdentityHarness::new();
                let world = World::new(&harness);
                let replacing = world.about_to_replace(1710).await;
                let phone = &replacing.before.phone;
                harness.network.break_after(answered, heard);
                let replaced = phone.identity.replace_key(&world.reached_by(phone), QUIET).await;
                if harness.network.is_whole() {
                    assert_eq!(replaced, Ok(SetUp::Ready), "{what}");
                    assert!(found.prepared > 0 && found.under_way > 15, "{what}: {found:?}");
                    break;
                }
                if let Err(error) = replaced {
                    assert!(error.is_retryable(), "{what}: {error:?}");
                }
                found.count(goes_on(&world, replacing, way, &what).await);
            }
        }
    });
}

/// The same when it is stopped at any moment, half of which each way takes.
#[test]
fn it_goes_on_wherever_it_was_stopped() {
    block_on(async {
        for (index, way) in WAYS.into_iter().enumerate() {
            let mut found = Found::default();
            for turns in (1 + index % 2..).step_by(2) {
                let what = format!("stopped after {turns} turns, {way:?}");
                let harness = RealIdentityHarness::new();
                let world = World::new(&harness);
                let replacing = world.about_to_replace(1720).await;
                let phone = &replacing.before.phone;
                let is_done = {
                    let server = world.reached_by(phone);
                    let mut replaced = Box::pin(phone.identity.replace_key(&server, QUIET));
                    let mut is_done = false;
                    for _ in 0..turns {
                        is_done = is_done || poll!(&mut replaced).is_ready();
                    }
                    is_done
                };
                if is_done {
                    assert!(found.prepared > 2 && found.under_way > 25, "{what}: {found:?}");
                    break;
                }
                found.count(goes_on(&world, replacing, way, &what).await);
            }
        }
    });
}

/// The same when the phone cannot write something down, in its secure storage
/// or its archive, whether or not that is written all the same.
#[test]
fn it_goes_on_whatever_could_not_be_written() {
    block_on(async {
        for (is_done, way) in [false, true].into_iter().flat_map(|done| WAYS.map(|way| (done, way))) {
            let mut found = Found::default();
            for written in 0.. {
                let what = format!("{written} written, the next one: {is_done}, {way:?}");
                let harness = RealIdentityHarness::new();
                let world = World::new(&harness);
                let replacing = world.about_to_replace(1730).await;
                let phone = &replacing.before.phone;
                harness.network.fail_to_write_after(written, is_done);
                let replaced = phone.identity.replace_key(&world.reached_by(phone), QUIET).await;
                if harness.network.can_write() {
                    assert_eq!(replaced, Ok(SetUp::Ready), "{what}");
                    assert!(found.prepared > 0 && found.under_way > 5, "{what}: {found:?}");
                    break;
                }
                found.count(goes_on(&world, replacing, way, &what).await);
            }
        }
    });
}

/// The user drops the new key while it is about to take its place. Whichever
/// comes first, both say the same: it is dropped and nothing has changed, or
/// it has taken its place.
#[test]
fn dropping_it_at_the_last_moment_works_or_says_that_it_is_too_late() {
    block_on(async {
        let (mut dropped, mut late) = (0, 0);
        for turns in 0.. {
            let what = format!("dropped after {turns} turns");
            let harness = RealIdentityHarness::new();
            let world = World::new(&harness);
            let replacing = world.about_to_replace(1740).await;
            let phone = &replacing.before.phone;
            let server = world.reached_by(phone);
            let mut replacing_it = Box::pin(phone.identity.replace_key(&server, QUIET));
            let mut is_done = false;
            for _ in 0..turns {
                is_done = is_done || poll!(&mut replacing_it).is_ready();
            }
            if is_done {
                break;
            }
            let (replaces, drops) = join(replacing_it, phone.identity.discard_next_key()).await;
            if let Err(error) = replaces {
                assert_eq!(error.kind, ErrorKind::NotFound, "{what}");
                assert_eq!(drops, Ok(()), "{what}");
                is_not_replaced(&world, &replacing, true, &what).await;
                assert!(
                    copies(&world, &phone.user_id(), KEY_ROTATION_SECRET).is_empty(),
                    "{what}"
                );
                dropped += 1;
            } else {
                // Nothing waits any more when it was done before.
                let is_late = drops.is_err_and(|error| error.code == matrix_codes::KEY_ROTATION_UNDER_WAY);
                is_replaced(&world, &replacing, &what).await;
                late += usize::from(is_late);
            }
        }
        assert!(dropped > 0 && late > 50, "{dropped}, {late}");
    });
}

/// Until the user has a backup of it, the new key takes no other's place. It
/// is the only one that waits, and dropping it asks nobody.
#[test]
fn a_new_key_waits_for_its_backup() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let before = with_everything(&world.setup, true, 1750).await;
        let phone = &before.phone;
        world.accounts.add_key_account(&phone.chain().await);
        let server = world.reached_by(phone);
        let names = || harness.secrets(&phone.identity).store.names();
        let kept = names();
        harness.network.requests();
        let none = phone.identity.replace_key(&server, QUIET).await.unwrap_err();
        assert_eq!(none.kind, ErrorKind::NotFound);
        assert_eq!(phone.identity.replacement().await, Ok(Replacement::None));
        phone.identity.discard_next_key().await.unwrap();

        let mut earlier = Vec::new();
        for identity in [&phone.identity, &restarted(&phone.identity)] {
            let new = identity.prepare_replacement(MnemonicLanguage::English).await.unwrap();
            let waits = Replacement::Prepared { backed_up: false };
            for identity in [identity, &restarted(identity)] {
                assert_eq!(identity.replacement().await, Ok(waits));
                let next = identity.next_key().await.unwrap().expect("the one just made");
                assert!(next.is_same_as(&new));
                assert_eq!(next.words(), new.words());
            }
            let other = identity.prepare_replacement(MnemonicLanguage::English).await;
            assert_eq!(other.err().unwrap().code, codes::KEY_IDENTITY_EXISTS);
            let refused = identity.replace_key(&server, QUIET).await.unwrap_err();
            let unchecked = crate::stored_key::codes::BACKUP_UNCHECKED;
            assert_eq!(code(refused), (ErrorKind::Conflict, unchecked.to_owned()));
            identity.next_key_is_backed_up(&new.public_key()).await.unwrap();
            assert_eq!(
                identity.replacement().await,
                Ok(Replacement::Prepared { backed_up: true })
            );
            identity.discard_next_key().await.unwrap();
            assert_eq!(identity.replacement().await, Ok(Replacement::None));
            assert!(identity.next_key().await.unwrap().is_none());
            // Somebody looks at its backup on another page.
            let gone = identity.next_key_is_backed_up(&new.public_key()).await.unwrap_err();
            assert_eq!(gone.kind, ErrorKind::NotFound);
            assert_eq!(names(), kept);
            earlier.push(new);
        }
        assert!(!earlier[0].is_same_as(&earlier[1]));
        assert_eq!(harness.network.requests(), [""; 0]);
        is_as_before(&world.setup, &before, "after all").await;

        // A regular account has no key to replace.
        let bob = world.setup.regular_account("bob", 1751).await;
        assert_eq!(bob.identity.replacement().await, Ok(Replacement::None));
        let refused = bob.identity.prepare_replacement(MnemonicLanguage::English).await;
        assert_eq!(refused.err().unwrap().code, codes::NO_KEY_IDENTITY);
        let refused = bob.identity.replace_key(&world.reached_by(&bob), QUIET).await;
        assert_eq!(refused.unwrap_err().code, codes::NO_KEY_IDENTITY);
    });
}

/// What the server refuses for good changes nothing: the old key stays with
/// all that goes with it, and the new one still waits.
#[test]
fn what_the_server_refuses_changes_nothing() {
    let harness = RealIdentityHarness::new();
    let clock = Arc::new(ManualClock::new(Timestamp::from_millis(START)));
    let world = World::with_clock(&harness, clock.clone());
    block_on(async {
        let replacing = world.about_to_replace(1760).await;
        let phone = &replacing.before.phone;
        for (kind, refused) in [
            (ErrorKind::InvalidInput, USIR_AUTH_KEY_ROTATION_INVALID),
            (ErrorKind::Forbidden, USIR_AUTH_KEY_CHAIN_FULL),
        ] {
            let server = Reached {
                says: Some(Err(UsirError::new(kind, refused, "not this one"))),
                ..world.reached_by(phone)
            };
            let error = phone.identity.replace_key(&server, QUIET).await.unwrap_err();
            assert_eq!(code(error), (kind, refused.to_owned()));
            is_not_replaced(&world, &replacing, false, refused).await;
            assert!(
                copies(&world, &phone.user_id(), KEY_ROTATION_SECRET).is_empty(),
                "{refused}"
            );
        }

        // The user can put the clock of the phone right, and it works.
        clock.advance(Duration::from_secs(11 * 60));
        let server = world.reached_by(phone);
        let refused = phone.identity.replace_key(&server, QUIET).await.unwrap_err();
        let clock_wrong = crate::stored_key::codes::CLOCK_WRONG;
        assert_eq!(code(refused), (ErrorKind::Conflict, clock_wrong.to_owned()));
        is_not_replaced(&world, &replacing, false, clock_wrong).await;
        harness.clock.advance(Duration::from_secs(11 * 60));
        assert_eq!(phone.identity.replace_key(&server, QUIET).await, Ok(SetUp::Ready));
        is_replaced(&world, &replacing, "with the right clock").await;
    });
}

/// Somebody else has replaced the key first: the account is theirs. The phone
/// keeps what it has, and dropping the new key leaves nothing of it.
#[test]
fn somebody_else_was_first() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1770).await;
        let phone = &replacing.before.phone;
        let theirs = world.setup.stranger_key(1771).await;
        world.accounts.add_key_account(&[replacing.old.public_key(), theirs]);
        for _ in 0..2 {
            let refused = phone.identity.replace_key(&world.reached_by(phone), QUIET).await;
            let conflict = (ErrorKind::Conflict, USIR_AUTH_KEY_ROTATION_CONFLICT.to_owned());
            assert_eq!(code(refused.unwrap_err()), conflict);
            let waits = Replacement::Prepared { backed_up: true };
            assert_eq!(phone.identity.replacement().await, Ok(waits));
            is_as_before(&world.setup, &replacing.before, "while it waits").await;
        }
        phone.identity.discard_next_key().await.unwrap();
        assert_eq!(phone.identity.replacement().await, Ok(Replacement::None));
        assert!(copies(&world, &phone.user_id(), KEY_ROTATION_SECRET).is_empty());
        is_as_before(&world.setup, &replacing.before, "after it was dropped").await;
    });
}

/// The server took the new key, and somebody who has that as well replaced it
/// before this phone heard of it. Whatever it cannot write down then, it holds
/// back everything from there on: the key that it has opens nothing, or only
/// what they made with it.
#[test]
fn the_new_key_was_replaced_as_well() {
    let superseded = (ErrorKind::Unauthorized, USIR_AUTH_KEY_SUPERSEDED.to_owned());
    block_on(async {
        for (made_by_them, is_done) in [(false, false), (false, true), (true, false), (true, true)] {
            for written in 0.. {
                let what = format!("{written} written, the next one: {is_done}, by them: {made_by_them}");
                let harness = RealIdentityHarness::new();
                let world = World::new(&harness);
                let replacing = world.about_to_replace(1780).await;
                let phone = &replacing.before.phone;
                let server = world.reached_by(phone);
                harness.network.break_at("rotate_key", true);
                let broken = phone.identity.replace_key(&server, QUIET).await.unwrap_err();
                assert_eq!(broken.kind, ErrorKind::Network);
                if made_by_them {
                    let them = world.with_the_key(&replacing.new, 1785).await;
                    let made = them.identity.set_up_with(&world.reached_by(&them), QUIET).await;
                    assert_eq!(made, Ok(SetUp::Ready));
                }
                let shown = world.setup.server.shown_identity(&phone.user_id());
                let theirs = world.setup.stranger_key(1781).await;
                let keys = [replacing.old.public_key(), replacing.new.public_key(), theirs];
                world.accounts.add_key_account(&keys);

                harness.network.fail_to_write_after(written, is_done);
                let told = phone.identity.set_up_with(&server, QUIET).await.unwrap_err();
                let nothing_failed = harness.network.can_write();
                harness.network.fail_to_write_after(usize::MAX, false);
                let next = restarted(&phone.identity);
                if nothing_failed {
                    assert_eq!(code(told), superseded, "{what}");
                } else {
                    let told = next.set_up_with(&server, QUIET).await.unwrap_err();
                    assert_eq!(code(told), superseded, "{what}");
                }
                harness.network.requests();
                for identity in [&next, &restarted(&phone.identity)] {
                    let again = identity.set_up_with(&server, QUIET).await.unwrap_err();
                    assert_eq!(code(again), superseded, "{what}");
                    let again = identity.replace_key(&server, QUIET).await.unwrap_err();
                    assert_eq!(code(again), superseded, "{what}");
                    assert_eq!(identity.replacement().await, Ok(Replacement::UnderWay), "{what}");
                    let too_late = identity.discard_next_key().await.unwrap_err();
                    assert_eq!(too_late.code, matrix_codes::KEY_ROTATION_UNDER_WAY, "{what}");
                }
                assert_eq!(harness.network.requests(), [""; 0], "{what}");
                let held_back = try_to_write(phone, &replacing.before.messages[0].0).await;
                assert_eq!(
                    held_back.unwrap_err().code,
                    matrix_codes::KEY_ROTATION_UNDER_WAY,
                    "{what}"
                );
                assert_eq!(world.setup.server.shown_identity(&phone.user_id()), shown, "{what}");
                assert!(replacing.new.is_here(&*phone.identity.secrets).await.unwrap(), "{what}");
                if nothing_failed {
                    assert!(written > 2, "{written}");
                    break;
                }
            }
        }
    });
}

/// While the phone is locked nobody can sign with either key. It says how far
/// it is all the same, and changes nothing until it is unlocked.
#[test]
fn a_locked_phone_waits() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let locked = (
            ErrorKind::Unavailable,
            usir_types::secret_store::codes::LOCKED.to_owned(),
        );
        let replacing = world.about_to_replace(1790).await;
        let phone = &replacing.before.phone;
        let server = world.reached_by(phone);
        harness.set_phone_locked(&phone.identity, true);
        harness.network.requests();
        let waits = Replacement::Prepared { backed_up: true };
        assert_eq!(phone.identity.replacement().await, Ok(waits));
        assert_eq!(code(phone.identity.next_key().await.err().unwrap()), locked);
        let refused = phone.identity.replace_key(&server, QUIET).await.unwrap_err();
        assert_eq!(code(refused), locked);
        assert_eq!(harness.network.requests(), [""; 0]);
        harness.set_phone_locked(&phone.identity, false);
        is_not_replaced(&world, &replacing, false, "after it was unlocked").await;

        harness.network.break_at("rotate_key", true);
        let broken = phone.identity.replace_key(&server, QUIET).await.unwrap_err();
        assert_eq!(broken.kind, ErrorKind::Network);
        harness.set_phone_locked(&phone.identity, true);
        for identity in [&phone.identity, &restarted(&phone.identity)] {
            assert_eq!(identity.replacement().await, Ok(Replacement::UnderWay));
            let refused = identity.set_up_with(&server, QUIET).await.unwrap_err();
            assert_eq!(code(refused), locked);
            let held_back = try_to_write(phone, &replacing.before.messages[0].0).await;
            assert_eq!(held_back.unwrap_err().code, matrix_codes::KEY_ROTATION_UNDER_WAY);
        }
        harness.set_phone_locked(&phone.identity, false);
        assert_eq!(phone.identity.set_up_with(&server, QUIET).await, Ok(SetUp::Ready));
        is_replaced(&world, &replacing, "once it is unlocked").await;

        harness.set_phone_locked(&phone.identity, true);
        let refused = phone.identity.prepare_replacement(MnemonicLanguage::English).await;
        assert_eq!(code(refused.err().unwrap()), locked);
        assert_eq!(phone.identity.replacement().await, Ok(Replacement::None));
    });
}

/// Making a key from a passphrase takes a phone a second or so. So a run does
/// it once for each key and passphrase: with the old passphrase for the old
/// key, and with the new one for both, because it looks whether that opens the
/// old one.
#[test]
fn a_run_makes_each_key_once() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        for (seed, stops_at, rest) in [
            (1800, "nothing", 0),
            (1801, "rotate_key", 2),
            (1802, "reset_key_backup", 2),
        ] {
            let replacing = world.about_to_replace(seed).await;
            let phone = &replacing.before.phone;
            let server = world.reached_by(phone);
            let before = world.setup.server.derivations();
            harness.network.break_at(stops_at, true);
            let replaced = phone.identity.replace_key(&server, QUIET).await;
            assert_eq!(replaced.is_ok(), stops_at == "nothing", "{stops_at}");
            assert_eq!(world.setup.server.derivations() - before, 3, "{stops_at}");
            let before = world.setup.server.derivations();
            assert_eq!(phone.identity.set_up_with(&server, QUIET).await, Ok(SetUp::Ready));
            assert_eq!(world.setup.server.derivations() - before, rest, "{stops_at}, the rest");
        }
    });
}

/// The user has lost the phone while it was replacing the key, and has nothing
/// but a backup of the new one. Another phone takes over what is there of the
/// new identity, or makes another; then the user hears of it. When the first
/// phone turns up again, both end with the same.
#[test]
fn another_phone_goes_on_from_where_the_first_one_was_lost() {
    block_on(async {
        let (mut taken_over, mut rebuilt) = (0, 0);
        for answered in 0.. {
            let what = format!("{answered} answered");
            let harness = RealIdentityHarness::new();
            let world = World::new(&harness);
            let replacing = world.about_to_replace(1810).await;
            let first = &replacing.before.phone;
            harness.network.break_after(answered, true);
            let replaced = first.identity.replace_key(&world.reached_by(first), QUIET).await;
            if harness.network.is_whole() {
                assert_eq!(replaced, Ok(SetUp::Ready), "{what}");
                break;
            }
            if world.lets_in(&replacing.new).await.is_err() {
                continue;
            }

            let next = world.with_the_key(&replacing.new, 1811).await;
            let found = next.master_key().await;
            let set_up = next.identity.set_up_with(&world.reached_by(&next), QUIET).await;
            assert_eq!(set_up, Ok(SetUp::Ready), "{what}");
            let is_rebuilt = next.master_key().await != found;
            let says = Vec::from_iter(is_rebuilt.then_some(Concern::IdentityRebuilt));
            assert_eq!(concerns(&next).await, says, "{what}");
            everything_is_new(&world, &next, &replacing, &what).await;
            rebuilt += usize::from(is_rebuilt);
            taken_over += usize::from(!is_rebuilt);

            let first = opened_again(&world.setup, first).await;
            for phone in [&first, &next] {
                sync(&harness, phone).await;
                let set_up = phone.identity.set_up_with(&world.reached_by(phone), QUIET).await;
                assert_eq!(set_up, Ok(SetUp::Ready), "{what}");
            }
            assert_eq!(first.identity.replacement().await, Ok(Replacement::None), "{what}");
            assert!(!first.client.paused_for_key_rotation().unwrap(), "{what}");
            assert_eq!(concerns(&first).await, [Concern::KeyReplaced], "{what}");
            assert_eq!(concerns(&next).await, says, "{what}");
            let (room, record) = dm();
            let sealed = first.identity.seal(CTX, &room, &record).await.expect(&what);
            let opened = next.identity.unseal(CTX, &room, &sealed).await.expect(&what);
            assert_eq!(opened, Unsealed::Record(record), "{what}");
            everything_is_new(&world, &first, &replacing, &what).await;

            next.identity.was_read(Concern::IdentityRebuilt).await.unwrap();
            assert_eq!(concerns(&next).await, [], "{what}");
        }
        assert!(rebuilt > 5 && taken_over > 5, "{rebuilt}, {taken_over}");
    });
}

/// What the server loses while the user goes back to an earlier phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Loses {
    Nothing,
    /// The private keys, before the user logs in there.
    PrivateKeys,
    /// The key of the key backup, once that login has it.
    BackupKey,
}

/// The phone stops while it replaces the key, the user goes on with another
/// one, and then logs in on the first one again. What that has noted was true
/// of the login before. This one has none of the messages, and fetches them
/// wherever it stops meanwhile; also when it has to make a new identity or a
/// new key backup, as the server has lost what brings the present one back.
#[test]
fn a_later_login_fetches_the_messages() {
    block_on(async {
        for (stops_at, loses) in [
            ("finish_key_rotation", Loses::Nothing),
            ("finish_key_rotation", Loses::PrivateKeys),
            ("key_rotation_chain", Loses::PrivateKeys),
            ("finish_key_rotation", Loses::BackupKey),
        ] {
            let mut times = 0;
            for answered in 0.. {
                let what = format!("{stops_at}, {loses:?}, {answered} answered");
                let harness = RealIdentityHarness::new();
                let world = World::new(&harness);
                let setup = &world.setup;
                let mut replacing = world.about_to_replace(1960).await;
                let first = &replacing.before.phone;
                let lose = |secret| setup.server.set_account_data(&first.user_id(), secret, None).unwrap();
                harness.network.break_at(stops_at, false);
                let broken = first.identity.replace_key(&world.reached_by(first), QUIET).await;
                assert_eq!(broken.unwrap_err().kind, ErrorKind::Network, "{what}");

                let next = world.with_the_key(&replacing.new, 1961).await;
                let set_up = next.identity.set_up_with(&world.reached_by(&next), QUIET).await;
                assert_eq!(set_up, Ok(SetUp::Ready), "{what}");
                let message = write_another(&next, &replacing.before.messages[0].0).await;
                next.client.log_out().await.unwrap();
                let version = backup(setup, first);
                if loses == Loses::PrivateKeys {
                    lose(MASTER_SECRET);
                }

                let again = logged_in_again(setup, first).await;
                let server = world.reached_by(&again);
                harness.network.break_after(answered, true);
                let set_up = again.identity.set_up_with(&server, QUIET).await;
                let is_through = harness.network.is_whole();
                harness.network.mend();
                match set_up {
                    // It can do without some of the answers.
                    Ok(set_up) => assert_eq!(set_up, SetUp::Ready, "{what}"),
                    Err(error) => assert!(!is_through && error.kind == ErrorKind::Network, "{what}: {error:?}"),
                }
                if loses == Loses::BackupKey {
                    if again.identity.replacement().await != Ok(Replacement::UnderWay) {
                        break;
                    }
                    if again.client.held_master_key().await.unwrap().is_none() {
                        continue;
                    }
                    lose(BACKUP_SECRET);
                }
                times += 1;
                harness.network.requests();
                let set_up = again.identity.set_up_with(&server, QUIET).await;
                assert_eq!(set_up, Ok(SetUp::Ready), "{what}");
                let asked = harness.network.requests();
                let ends = asked.iter().filter(|request| **request == "finish_key_rotation");
                assert!(ends.count() <= 1, "{what}: {asked:?}");
                // The new identity can go with the key backup that is there.
                if loses != Loses::PrivateKeys {
                    let is_same = backup(setup, &again) == version;
                    assert_eq!(is_same, loses == Loses::Nothing, "{what}");
                }
                replacing.before.messages.push(message);
                for message in &replacing.before.messages {
                    assert!(reads_message(&again, message).await, "{what}: {message:?}");
                }
                replacing.before.phone = again;
                is_replaced(&world, &replacing, &what).await;
                if is_through {
                    break;
                }
            }
            assert!(times > 0, "{stops_at}, {loses:?}");
        }
    });
}

/// The server has lost the key of the key backup as well. Nothing brings the
/// messages back, and the user hears of that.
#[test]
fn a_later_login_says_what_it_cannot_fetch() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1965).await;
        let first = &replacing.before.phone;
        harness.network.break_at("finish_key_rotation", false);
        let broken = first.identity.replace_key(&world.reached_by(first), QUIET).await;
        assert_eq!(broken.unwrap_err().kind, ErrorKind::Network);
        let next = world.with_the_key(&replacing.new, 1966).await;
        let set_up = next.identity.set_up_with(&world.reached_by(&next), QUIET).await;
        assert_eq!(set_up, Ok(SetUp::Ready));
        next.client.log_out().await.unwrap();
        for secret in [MASTER_SECRET, BACKUP_SECRET] {
            let lost = world.setup.server.set_account_data(&first.user_id(), secret, None);
            lost.unwrap();
        }

        let first = logged_in_again(&world.setup, first).await;
        let set_up = first.identity.set_up_with(&world.reached_by(&first), QUIET).await;
        assert_eq!(set_up, Ok(SetUp::Ready));
        assert!(!reads_message(&first, &replacing.before.messages[0]).await);
        let says = concerns(&first).await;
        assert_eq!(says, [Concern::EarlierMessagesLost, Concern::KeyReplaced]);
    });
}

/// The first try stopped before the server could hear of the new key, and the
/// user logs in again. When this login begins once more, it writes the way to
/// the messages down as ever, and does not wait for them first.
#[test]
fn a_later_login_begins_as_fast_as_the_first_one() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let mut replacing = world.about_to_replace(1970).await;
        let phone = &replacing.before.phone;
        harness.network.break_at("prepare_key_rotation", false);
        let broken = phone.identity.replace_key(&world.reached_by(phone), QUIET).await;
        assert_eq!(broken.unwrap_err().kind, ErrorKind::Network);

        let phone = logged_in_again(&world.setup, phone).await;
        let server = world.reached_by(&phone);
        harness.network.break_at("restore_room_keys_from_backup", false);
        let broken = phone.identity.set_up_with(&server, QUIET).await;
        assert_eq!(broken.unwrap_err().kind, ErrorKind::Network);
        harness.network.requests();
        assert_eq!(phone.identity.replace_key(&server, QUIET).await, Ok(SetUp::Ready));
        let asked = harness.network.requests();
        let fetches = |request: &&str| request.starts_with("restore_room_keys");
        assert!(!asked.iter().any(fetches), "{asked:?}");
        replacing.before.phone = phone;
        is_replaced(&world, &replacing, "begun again").await;
    });
}

/// Both phones make everything anew at the same time, and take it away from
/// each other, however far one of them is ahead. They come to an end with the
/// same identity, and neither says that somebody has replaced it.
#[test]
fn two_phones_at_once_come_to_an_end() {
    block_on(async {
        for is_first_ahead in [true, false] {
            for turns in (0..).step_by(3) {
                let what = format!("{turns} turns ahead, the first one: {is_first_ahead}");
                let harness = RealIdentityHarness::new();
                let world = World::new(&harness);
                let replacing = world.about_to_replace(1820).await;
                let first = &replacing.before.phone;
                harness.network.break_at("rotate_key", true);
                let broken = first.identity.replace_key(&world.reached_by(first), QUIET).await;
                assert_eq!(broken.unwrap_err().kind, ErrorKind::Network, "{what}");
                let next = world.with_the_key(&replacing.new, 1821).await;

                let phones = match is_first_ahead {
                    true => [first, &next],
                    false => [&next, first],
                };
                let servers = phones.map(|phone| world.reached_by(phone));
                let mut ahead = Box::pin(phones[0].identity.set_up_with(&servers[0], QUIET));
                let mut is_done = false;
                for _ in 0..turns {
                    is_done = is_done || poll!(&mut ahead).is_ready();
                }
                if is_done {
                    assert!(turns > 60, "{what}");
                    break;
                }
                // The app tries again when one of them fails.
                let _ = join(ahead, phones[1].identity.set_up_with(&servers[1], QUIET)).await;
                for (phone, server) in phones.into_iter().zip(&servers) {
                    sync(&harness, phone).await;
                    let _ = phone.identity.set_up_with(server, QUIET).await;
                }
                for (phone, server) in phones.into_iter().zip(&servers) {
                    let set_up = phone.identity.set_up_with(server, QUIET).await;
                    assert_eq!(set_up, Ok(SetUp::Ready), "{what}");
                    let replacement = phone.identity.replacement().await;
                    assert_eq!(replacement, Ok(Replacement::None), "{what}");
                    let mut says = concerns(phone).await;
                    says.retain(|concern| *concern != Concern::IdentityRebuilt);
                    // Only one of them is where the user replaced the key.
                    let expected = Vec::from_iter(std::ptr::eq(phone, first).then_some(Concern::KeyReplaced));
                    assert_eq!(says, expected, "{what}");
                }
                assert_eq!(first.master_key().await, next.master_key().await, "{what}");
                assert_eq!(declared_keys(&world, &first.user_id()), 2, "{what}");
            }
        }
    });
}

/// The server does not log out another phone of the account, as it should when
/// the key is replaced, and somebody has that one with the old key. It gets
/// nothing of what is new.
#[test]
fn an_old_phone_that_stays_gets_nothing() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1830).await;
        let phone = &replacing.before.phone;
        let old = with_the_words_of(&world.setup, phone, 1831).await;
        old.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(old.identity.set_up().await, Ok(SetUp::Ready));
        sync(&harness, phone).await;
        let room = &replacing.before.messages[0].0;
        let earlier = write_another(phone, room).await;
        assert!(reads_message(&old, &earlier).await);
        harness.network.messaged();

        let keys = [replacing.old.public_key(), replacing.new.public_key()];
        world.accounts.add_key_account(&keys);
        let server = Reached {
            says: Some(Ok(())),
            ..world.reached_by(phone)
        };
        assert_eq!(phone.identity.replace_key(&server, QUIET).await, Ok(SetUp::Ready));
        let (dm, record) = dm();
        let sealed = phone.identity.seal(CTX, &dm, &record).await.unwrap();
        let message = write_another(phone, room).await;
        assert_eq!(harness.network.messaged(), []);

        let shown = world.setup.server.shown_identity(&phone.user_id());
        sync(&harness, &old).await;
        let own = old.client.own_cross_signing().await.unwrap();
        assert!(!own.has_private_keys && !own.device_signed, "{own:?}");
        for _ in 0..2 {
            let set_up = old.identity.set_up_with(&world.reached_by(&old), QUIET).await;
            assert_eq!(set_up, Ok(SetUp::NotHeld));
        }
        assert!(!reads_message(&old, &message).await);
        let read = old.identity.unseal(CTX, &dm, &sealed).await;
        assert_eq!(code(read.unwrap_err()), waits());
        assert_eq!(world.setup.server.shown_identity(&phone.user_id()), shown);
        // It can tell whoever holds it what has happened, and no more.
        assert_eq!(concerns(&old).await, [Concern::KeyLeaked, Concern::IdentityReplaced]);
        is_replaced(&world, &replacing, "with another phone there").await;
    });
}

/// The server shows none of what goes with the new key any more. A phone that
/// is in use does not make another identity because of that, which every
/// contact would be asked about, also when it was restored after the
/// replacement: it knows for itself what belongs to the key, and writes it
/// back.
#[test]
fn hiding_everything_has_no_phone_in_use_start_over() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1840).await;
        let first = &replacing.before.phone;
        let replaced = first.identity.replace_key(&world.reached_by(first), QUIET).await;
        assert_eq!(replaced, Ok(SetUp::Ready));
        first.identity.was_read(Concern::KeyReplaced).await.unwrap();
        let next = world.with_the_key(&replacing.new, 1841).await;
        let set_up = next.identity.set_up_with(&world.reached_by(&next), QUIET).await;
        assert_eq!(set_up, Ok(SetUp::Ready));

        let user = first.user_id();
        let master_key = first.master_key().await;
        let declared = harness.network.profile(&user);
        for (phone, what) in [(first, "the phone that replaced it"), (&next, "a restored one")] {
            for (hides_default, waits) in [
                (false, Duration::ZERO),
                (false, DAY),
                (true, Duration::ZERO),
                (true, DAY),
            ] {
                let what = format!("{what}, the default key as well: {hides_default}, after {waits:?}");
                harness.set_declaration(&user, None);
                for secret in SECRETS {
                    world.setup.server.set_account_data(&user, secret, None).unwrap();
                }
                if hides_default {
                    world.setup.server.set_account_data(&user, DEFAULT_KEY, None).unwrap();
                }
                harness.clock.advance(waits);
                let phone = opened_again(&world.setup, phone).await;
                let set_up = phone.identity.set_up_with(&world.reached_by(&phone), QUIET).await;
                assert_eq!(set_up, Ok(SetUp::Ready), "{what}");
                assert_eq!(phone.master_key().await, master_key, "{what}");
                assert_eq!(harness.network.profile(&user), declared, "{what}");
                assert_eq!(concerns(&phone).await, [], "{what}");
            }
        }
        // Nor when it shows another identity in its place: the user is told.
        let theirs = world.setup.server_master_key(&user).await;
        for phone in [first, &next] {
            let phone = opened_again(&world.setup, phone).await;
            for _ in 0..2 {
                let set_up = phone.identity.set_up_with(&world.reached_by(&phone), QUIET).await;
                assert_eq!(set_up, Ok(SetUp::NotHeld));
            }
            assert_eq!(phone.master_key().await, theirs);
            assert_eq!(concerns(&phone).await, [Concern::IdentityReplaced]);
        }
    });
}

/// Somebody with the old key has the private keys of the new identity as well,
/// and shows it. Another one takes its place, and nobody has to do anything.
#[test]
fn an_identity_that_somebody_else_holds_is_made_anew() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let mut replacing = world.about_to_replace(1850).await;
        let phone = &replacing.before.phone;
        let server = world.reached_by(phone);
        assert_eq!(phone.identity.replace_key(&server, QUIET).await, Ok(SetUp::Ready));
        let message = write_another(phone, &replacing.before.messages[0].0).await;
        let master_key = phone.master_key().await;
        let first = backup(&world.setup, phone);
        world.forks(&replacing, &master_key, 1851).await;

        // What goes out meanwhile still has its key where that somebody can
        // read it. The next message has not.
        harness.network.slow_down("store_cross_signing_keys");
        let writing = async {
            harness.network.slow_request().await;
            write_another(phone, &message.0).await
        };
        let (set_up, meanwhile) = join(phone.identity.set_up_with(&server, QUIET), writing).await;
        assert_eq!(set_up, Ok(SetUp::Ready));
        // At once: a login of another phone ends the session as well.
        let afterwards = write_another(phone, &message.0).await;
        for ((room, event), expected) in [(&meanwhile, true), (&afterwards, false)] {
            let is_there = world.setup.server.is_backed_up(&phone.user_id(), &first, room, event);
            assert_eq!(is_there, Ok(expected), "{event}");
        }

        assert_ne!(phone.master_key().await, master_key);
        assert_ne!(backup(&world.setup, phone), first);
        assert_eq!(concerns(phone).await, [Concern::OldKeyUsed, Concern::KeyReplaced]);
        assert!(phone.identity.standing().await.unwrap().shows_qr_code);
        replacing.before.messages.extend([message, meanwhile, afterwards]);
        everything_is_new(&world, &replacing.before.phone, &replacing, "after that").await;
    });
}

/// A phone that makes another identity brings the messages along. Nothing leads
/// to the last key backup afterwards, so it fetches them first, and does not
/// begin without them.
#[test]
fn the_messages_come_along_into_another_identity() {
    block_on(async {
        for what in [
            "somebody else has the private keys",
            "the server has lost the private keys and the declaration",
        ] {
            let harness = RealIdentityHarness::new();
            let world = World::new(&harness);
            let mut replacing = world.about_to_replace(1855).await;
            let phone = &replacing.before.phone;
            let user = phone.user_id();
            let replaced = phone.identity.replace_key(&world.reached_by(phone), QUIET).await;
            assert_eq!(replaced, Ok(SetUp::Ready), "{what}");
            let message = write_another(phone, &replacing.before.messages[0].0).await;
            let master_key = phone.master_key().await;
            let shown = world.setup.server.shown_identity(&user);

            // This phone has the key of the key backup, and stops before it
            // fetches what is there.
            let next = world.with_the_key(&replacing.new, 1856).await;
            let server = world.reached_by(&next);
            harness.network.slow_down("recover");
            let leaving = async {
                harness.network.slow_request().await;
                harness.network.set_offline(true);
            };
            let (stopped, ()) = join(next.identity.set_up_with(&server, QUIET), leaving).await;
            assert_eq!(stopped.unwrap_err().kind, ErrorKind::Network, "{what}");
            harness.network.set_offline(false);
            assert_eq!(next.master_key().await, master_key, "{what}");
            assert!(!reads_message(&next, &message).await, "{what}");

            if what.starts_with("somebody") {
                world.forks(&replacing, &master_key, 1857).await;
            } else {
                harness.set_declaration(&user, None);
                world.setup.server.set_account_data(&user, MASTER_SECRET, None).unwrap();
            }
            harness.network.break_at("restore_room_keys_from_backup", false);
            let broken = next.identity.set_up_with(&server, QUIET).await;
            assert_eq!(broken.unwrap_err().kind, ErrorKind::Network, "{what}");
            assert_eq!(world.setup.server.shown_identity(&user), shown, "{what}");

            assert_eq!(
                next.identity.set_up_with(&server, QUIET).await,
                Ok(SetUp::Ready),
                "{what}"
            );
            assert_ne!(next.master_key().await, master_key, "{what}");
            replacing.before.messages.push(message);
            for message in &replacing.before.messages {
                assert!(reads_message(&next, message).await, "{what}");
            }
            everything_is_new(&world, &next, &replacing, what).await;
        }
    });
}

/// Somebody has the present key as well. They could open whatever is new, so a
/// phone that does not find the identity makes none; the user replaces the key.
#[test]
fn nothing_is_made_anew_for_a_key_that_leaked() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1860).await;
        let phone = &replacing.before.phone;
        let server = world.reached_by(phone);
        assert_eq!(phone.identity.replace_key(&server, QUIET).await, Ok(SetUp::Ready));
        let user = phone.user_id();
        let theirs = world.setup.stranger_key(1861).await;
        let longer = [replacing.old.public_key(), replacing.new.public_key(), theirs];
        let says = declared(&user, &longer, &phone.master_key().await, START + DAY_MS);
        harness.set_declaration(&user, says.clone());
        // It holds the identity, and says what it knows.
        assert_eq!(phone.identity.set_up_with(&server, QUIET).await, Ok(SetUp::Ready));
        assert_eq!(concerns(phone).await, [Concern::KeyLeaked, Concern::KeyReplaced]);

        let master_key = phone.master_key().await;
        harness.set_declaration(&user, says);
        world.setup.server.set_account_data(&user, MASTER_SECRET, None).unwrap();
        let next = world.with_the_key(&replacing.new, 1862).await;
        for _ in 0..2 {
            let set_up = next.identity.set_up_with(&world.reached_by(&next), QUIET).await;
            assert_eq!(set_up, Ok(SetUp::NotReset));
        }
        assert_eq!(concerns(&next).await, [Concern::KeyLeaked]);
        assert_eq!(next.master_key().await, master_key);

        let third = phone.identity.prepare_replacement(MnemonicLanguage::English).await;
        let third = third.unwrap();
        phone.identity.next_key_is_backed_up(&third.public_key()).await.unwrap();
        assert_eq!(phone.identity.replace_key(&server, QUIET).await, Ok(SetUp::Ready));
        assert_ne!(phone.master_key().await, master_key);
        assert_eq!(phone.identity.replacement().await, Ok(Replacement::None));
        assert_eq!(declared_keys(&world, &user), 3);
        // The longer chain was made with a key that is a replaced one now.
        assert_eq!(concerns(phone).await, [Concern::OldKeyUsed, Concern::KeyReplaced]);
        let next = world.with_the_key(&third, 1863).await;
        let set_up = next.identity.set_up_with(&world.reached_by(&next), QUIET).await;
        assert_eq!(set_up, Ok(SetUp::Ready));
        assert_eq!(next.master_key().await, phone.master_key().await);
        assert_eq!(concerns(&next).await, []);
        for message in &replacing.before.messages {
            assert!(reads_message(&next, message).await);
        }
    });
}

/// A phone with the 12 words goes by the chain in secret storage. Once a day a
/// phone in use makes sure that it is there, and writes it again when nobody
/// could read it, but not because the connection has broken.
#[test]
fn a_phone_in_use_keeps_the_chain_readable() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1864).await;
        let phone = &replacing.before.phone;
        let (server, user) = (world.reached_by(phone), phone.user_id());
        assert_eq!(phone.identity.replace_key(&server, QUIET).await, Ok(SetUp::Ready));
        let recovery = replacing.new.0.recovery().unwrap();
        let chain = async || phone.client.secret(&recovery, IDENTITY_CHAIN_SECRET).await;
        let whole = chain().await.unwrap().expect("it is there");
        let writes_a_day_later = async || {
            harness.clock.advance(DAY);
            harness.network.requests();
            let set_up = phone.identity.set_up_with(&server, QUIET).await;
            let requests = harness.network.requests();
            (set_up, requests.iter().filter(|name| **name == "set_secret").count())
        };
        for answered in 0.. {
            harness.network.break_after(answered, false);
            let (set_up, writes) = writes_a_day_later().await;
            assert_eq!(writes, 0, "after {answered}");
            if !harness.network.mend() {
                assert!(answered > 3, "{answered}");
                assert_eq!(set_up, Ok(SetUp::Ready));
                break;
            }
        }
        for is_damaged in [true, false] {
            if is_damaged {
                damage(&world.setup, &user, IDENTITY_CHAIN_SECRET);
            } else {
                let nonsense = SecretBytes::new(b"nonsense".to_vec());
                let written = phone.client.set_secret(&recovery, IDENTITY_CHAIN_SECRET, &nonsense);
                written.await.unwrap();
            }
            assert_eq!(writes_a_day_later().await, (Ok(SetUp::Ready), 1));
            assert_eq!(chain().await.unwrap().unwrap().expose(), whole.expose());
        }
    });
}

/// The operator has suspended the account, which cannot write into its
/// profile then. Its key is replaced all the same, and the phone writes again.
/// The contacts hear of it once the account is in good standing.
#[test]
fn a_suspended_account_replaces_its_key() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1870).await;
        let phone = &replacing.before.phone;
        let (server, user) = (world.reached_by(phone), phone.user_id());
        world.setup.server.set_suspended(&user, true);
        assert_eq!(phone.identity.replace_key(&server, QUIET).await, Ok(SetUp::Ready));
        assert_eq!(phone.identity.replacement().await, Ok(Replacement::None));
        assert!(!phone.client.paused_for_key_rotation().unwrap());
        assert_eq!(concerns(phone).await, [Concern::KeyReplaced]);
        assert_eq!(declared_keys(&world, &user), 1);
        assert_eq!(phone.identity.rotation_notice().await, Ok(None));
        let next = world.with_the_key(&replacing.new, 1871).await;
        let set_up = next.identity.set_up_with(&world.reached_by(&next), QUIET).await;
        assert_eq!(set_up, Ok(SetUp::Ready));
        assert_eq!(next.master_key().await, phone.master_key().await);
        assert_eq!(concerns(&next).await, []);
        assert_eq!(next.identity.rotation_notice().await, Ok(None));

        world.setup.server.set_suspended(&user, false);
        assert_eq!(phone.identity.set_up_with(&server, QUIET).await, Ok(SetUp::Ready));
        is_replaced(&world, &replacing, "in good standing again").await;
    });
}

/// Some of the earlier messages cannot be had from the server any more. The
/// user hears of it once, and the rest is as after any other replacement: what
/// this phone has it backs up again.
#[test]
fn messages_that_do_not_come_back_are_said_once() {
    block_on(async {
        for what in [
            "nobody has the key of the last key backup",
            "the last key backup has another key",
            "nothing leads to the last key backup",
        ] {
            let harness = RealIdentityHarness::new();
            let world = World::new(&harness);
            let replacing = world.about_to_replace(1880).await;
            let phone = &replacing.before.phone;
            let (server, user) = (world.reached_by(phone), phone.user_id());
            let fake = &world.setup.server;
            if what.starts_with("nobody") {
                fake.add_key_backup(&user).unwrap();
            } else {
                harness.network.break_at("rotate_key", true);
                let broken = phone.identity.replace_key(&server, QUIET).await;
                assert_eq!(broken.unwrap_err().kind, ErrorKind::Network, "{what}");
                match what.starts_with("nothing") {
                    true => fake.set_account_data(&user, KEY_ROTATION_SECRET, None).unwrap(),
                    false => fake.swap_backup_key(&user, &replacing.before.backup).unwrap(),
                }
            }
            let replaced = phone.identity.replace_key(&server, QUIET).await;
            assert_eq!(replaced, Ok(SetUp::Ready), "{what}");

            for identity in [&phone.identity, &restarted(&phone.identity)] {
                assert_eq!(identity.set_up_with(&server, QUIET).await, Ok(SetUp::Ready), "{what}");
                let says = identity.standing().await.unwrap();
                let heard = [Concern::EarlierMessagesLost, Concern::KeyReplaced];
                assert_eq!(says.concerns, heard, "{what}");
                assert!(says.shows_qr_code, "{what}");
            }
            phone.identity.was_read(Concern::EarlierMessagesLost).await.unwrap();
            is_replaced(&world, &replacing, what).await;
        }
    });
}

/// A later version of the app has replaced the key on another phone, and
/// stopped before the end. What it wrote down of the way to the last key backup
/// this one cannot read, and leaves there: the user needs an update. It looks
/// again at every start.
#[test]
fn what_a_later_version_wrote_down_waits_for_the_update() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1890).await;
        let first = &replacing.before.phone;
        harness.network.break_at("finish_key_rotation", false);
        let broken = first.identity.replace_key(&world.reached_by(first), QUIET).await;
        assert_eq!(broken.unwrap_err().kind, ErrorKind::Network);
        let (fake, user) = (&world.setup.server, first.user_id());
        let default = default_key(&world.setup, &user);
        let key_id = default.strip_prefix("m.secret_storage.key.").unwrap();
        let recovery = replacing.new.0.recovery().unwrap();
        let later = r#"{"later":[],"v":2}"#;
        fake.write_secret(&user, key_id, &recovery, KEY_ROTATION_SECRET, later)
            .unwrap();
        let written = fake.account_data(&user, KEY_ROTATION_SECRET);

        let next = world.with_the_key(&replacing.new, 1891).await;
        // The user replaced it on the first one, and hears of that as well.
        let phones = [(first, true), (&next, false)];
        for (phone, is_first) in phones {
            let mut events = phone.identity.subscribe();
            let server = world.reached_by(phone);
            assert_eq!(phone.identity.set_up_with(&server, QUIET).await, Ok(SetUp::Ready));
            let mut heard = drain(&mut events);
            heard.retain(|event| *event == IdentityEvent::UpdateNeeded);
            assert_eq!(heard, [IdentityEvent::UpdateNeeded]);
            for identity in [&phone.identity, &restarted(&phone.identity)] {
                assert_eq!(identity.set_up_with(&server, QUIET).await, Ok(SetUp::Ready));
                identity.was_read(Concern::UpdateNeeded).await.unwrap();
                let mut says = vec![Concern::UpdateNeeded];
                says.extend(is_first.then_some(Concern::KeyReplaced));
                assert_eq!(identity.standing().await.unwrap().concerns, says);
            }
            assert_eq!(drain(&mut events), []);
            assert_eq!(fake.account_data(&user, KEY_ROTATION_SECRET), written);
        }
        assert_eq!(next.master_key().await, first.master_key().await);

        // The later version has come to the end on whichever phone.
        fake.set_account_data(&user, KEY_ROTATION_SECRET, None).unwrap();
        for (phone, is_first) in phones {
            let set_up = phone.identity.set_up_with(&world.reached_by(phone), QUIET).await;
            assert_eq!(set_up, Ok(SetUp::Ready));
            let says = Vec::from_iter(is_first.then_some(Concern::KeyReplaced));
            assert_eq!(concerns(phone).await, says);
        }
    });
}

/// A phone that got the account back with the new key takes no identity from
/// another phone, which may have kept the one from before: whoever has the old
/// key could hold that as well.
#[test]
fn no_other_phone_hands_over_the_identity_from_before() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1900).await;
        let first = &replacing.before.phone;
        harness.network.break_at("rotate_key", true);
        let broken = first.identity.replace_key(&world.reached_by(first), QUIET).await;
        assert_eq!(broken.unwrap_err().kind, ErrorKind::Network);

        let next = world.with_the_key(&replacing.new, 1901).await;
        let next = Arc::new(restarted(&next.identity));
        let under_way = (ErrorKind::Unavailable, matrix_codes::KEY_ROTATION_UNDER_WAY.to_owned());
        let refused = next.request_verification().await.err().unwrap();
        assert_eq!(code(refused), under_way);
        let refused = next.accept_verification("a request").await.err().unwrap();
        assert_eq!(code(refused), under_way);
    });
}

/// Two other phones make another identity one after the other. The user hears
/// of it on the one whose identity it is, and only there.
#[test]
fn an_identity_is_said_where_it_was_made() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1955).await;
        let first = &replacing.before.phone;
        harness.network.break_at("rotate_key", true);
        let broken = first.identity.replace_key(&world.reached_by(first), QUIET).await;
        assert_eq!(broken.unwrap_err().kind, ErrorKind::Network);
        let [one, other] = [1956, 1957].map(|seed| world.with_the_key(&replacing.new, seed));
        let one = one.await;
        harness.network.break_at("store_cross_signing_keys", false);
        let broken = one.identity.set_up_with(&world.reached_by(&one), QUIET).await;
        assert_eq!(broken.unwrap_err().kind, ErrorKind::Network);
        let made = one.master_key().await;

        let other = other.await;
        for phone in [&other, &one] {
            let set_up = phone.identity.set_up_with(&world.reached_by(phone), QUIET).await;
            assert_eq!(set_up, Ok(SetUp::Ready));
        }
        assert_ne!(one.master_key().await, made);
        assert_eq!(one.master_key().await, other.master_key().await);
        assert_eq!(concerns(&other).await, [Concern::IdentityRebuilt]);
        assert_eq!(concerns(&one).await, []);
    });
}

/// Another phone makes another identity, and an answer gets lost on the way.
/// The user hears of the new identity all the same, also when they have logged
/// in there again meanwhile.
#[test]
fn an_identity_made_in_two_goes_is_said() {
    block_on(async {
        for request in [
            "submit_cross_signing_reset",
            "finish_cross_signing_reset",
            "store_cross_signing_keys",
            "reset_key_backup",
            "set_profile_field",
            "set_secret",
            "finish_key_rotation",
        ] {
            for (heard, is_later) in [(false, false), (true, false), (false, true), (true, true)] {
                let what = format!("{request}, heard: {heard}, another login: {is_later}");
                let harness = RealIdentityHarness::new();
                let world = World::new(&harness);
                let replacing = world.about_to_replace(1950).await;
                let first = &replacing.before.phone;
                harness.network.break_at("rotate_key", true);
                let broken = first.identity.replace_key(&world.reached_by(first), QUIET).await;
                assert_eq!(broken.unwrap_err().kind, ErrorKind::Network);
                let next = world.with_the_key(&replacing.new, 1951).await;
                let found = next.master_key().await;
                let server = world.reached_by(&next);
                harness.network.break_at(request, heard);
                let broken = next.identity.set_up_with(&server, QUIET).await;
                assert_eq!(broken.unwrap_err().kind, ErrorKind::Network, "{what}");
                let next = match is_later {
                    true => logged_in_again(&world.setup, &next).await,
                    false => next,
                };
                let set_up = next.identity.set_up_with(&world.reached_by(&next), QUIET).await;
                assert_eq!(set_up, Ok(SetUp::Ready), "{what}");
                assert_ne!(next.master_key().await, found, "{what}");
                assert_eq!(concerns(&next).await, [Concern::IdentityRebuilt], "{what}");
            }
        }
    });
}
