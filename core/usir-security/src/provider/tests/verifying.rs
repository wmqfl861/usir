// SPDX-License-Identifier: AGPL-3.0-only

//! The old phone verifies a new one: neither says that it is done before the
//! new one has the record key ([`DeviceIdentity::request_verification`]).

use std::task::Poll;

use futures::poll;
use usir_types::crypto::RecoveryOutcome;
use usir_types::matrix::ToDeviceReport;
use usir_types::verification::{DeviceVerification, Emoji, VerificationState};

use super::super::verification::{TIME_TO_HAND_OVER, TIME_TO_TRY_AGAIN};
use super::recovering::{OTHER_PASSWORD, PASSWORD, TYPED};
use super::resetting::reused;
use super::storage_keys::used;
use super::*;

/// How often both phones sync until one that has not come to its end by then
/// waits for something else.
const SYNCS: usize = 20;
/// How often a page looks for the next state: whatever the phone does for it
/// takes a few turns.
const TURNS: usize = 50;
/// The recovery password of every account that has one.
const RECOVERY: &str = "a recovery password";

/// A phone as the app runs it.
struct Device {
    client: FakeMatrixClient,
    identity: Arc<DeviceIdentity>,
}

impl Device {
    fn of(phone: &Phone<'_, RealIdentityHarness>) -> Self {
        Self {
            client: phone.client.clone(),
            identity: Arc::new(restarted(&phone.identity)),
        }
    }
}

/// The page on which the user follows a verification.
pub(super) struct Page {
    verification: Arc<dyn DeviceVerification>,
    states: BoxStream<'static, VerificationState>,
    shown: Vec<VerificationState>,
}

impl Page {
    async fn of(verification: Arc<dyn DeviceVerification>) -> Self {
        let mut page = Self {
            states: verification.states(),
            verification,
            shown: Vec::new(),
        };
        page.look().await;
        page
    }

    async fn look(&mut self) {
        for _ in 0..TURNS {
            while let Poll::Ready(Some(state)) = poll!(self.states.next()) {
                self.shown.push(state);
            }
        }
        assert_eq!(self.shown.last(), Some(&self.verification.state()));
    }

    pub(super) fn is_done(&self) -> bool {
        self.shown.last() == Some(&VerificationState::Done)
    }

    fn emoji(&self) -> Option<Emoji> {
        match self.shown.last() {
            Some(VerificationState::Compare(emoji)) => Some(*emoji),
            _ => None,
        }
    }
}

/// The two phones of an account, each on its page.
pub(super) struct Phones<'a> {
    harness: &'a RealIdentityHarness,
    old: Device,
    new: Device,
}

impl<'a> Phones<'a> {
    pub(super) fn new(
        harness: &'a RealIdentityHarness,
        old: &Phone<'_, RealIdentityHarness>,
        new: &Phone<'_, RealIdentityHarness>,
    ) -> Self {
        Self {
            harness,
            old: Device::of(old),
            new: Device::of(new),
        }
    }

    /// Those of the regular account `name`, which has a recovery password.
    /// Its record key is made when it `has_record_key`.
    async fn of_a_regular_account(
        setup: &Setup<'a, RealIdentityHarness>,
        name: &str,
        seed: u64,
        has_record_key: bool,
    ) -> Phones<'a> {
        let old = setup.regular_account(name, seed).await;
        let recovery = passphrase(RECOVERY);
        old.client.enable_recovery(&recovery).await.unwrap();
        if has_record_key {
            old.identity.set_up_record_key(Some(&recovery)).await.unwrap();
        }
        let new = setup.server.logged_in_client(&regular(name)).await;
        Self::new(setup.harness, &old, &setup.phone_of(new, seed + 1))
    }

    /// What a sync of each brings goes to its provider.
    async fn sync(&self) {
        for phone in [&self.new, &self.old] {
            for item in phone.client.sync_once(Duration::ZERO).await.unwrap() {
                phone.identity.handle(&self.harness.network.item(item)).await.unwrap();
            }
        }
    }

    /// The new phone asks, the old one accepts, and both show the same.
    pub(super) async fn compare(&self) -> (Page, Page) {
        self.sync().await;
        let new = self.new.identity.request_verification().await.unwrap();
        let mut new = Page::of(new).await;
        self.sync().await;
        let requests = self.old.client.verification_requests().next().await.unwrap();
        let [request] = &requests[..] else {
            panic!("one request: {requests:?}");
        };
        let old = self.old.identity.accept_verification(&request.id).await.unwrap();
        assert_eq!(old.other_device(), Some(device(&self.new.client).device_id));
        let mut old = Page::of(old).await;
        self.go_on(&mut new, &mut old).await;
        assert!(new.emoji().is_some());
        assert_eq!(new.emoji(), old.emoji());
        (new, old)
    }

    /// Both sync, and look at their pages, until nothing more happens.
    pub(super) async fn go_on(&self, new: &mut Page, old: &mut Page) {
        for _ in 0..SYNCS {
            self.sync().await;
            for page in [&mut *new, &mut *old] {
                page.look().await;
            }
        }
    }

    /// The user says on both that they are the same.
    pub(super) async fn confirm(&self, new: &mut Page, old: &mut Page) {
        for page in [&mut *new, &mut *old] {
            page.verification.confirm(true).await.unwrap();
        }
        self.harness.network.messaged();
        self.go_on(new, old).await;
    }

    /// The new phone holds the private keys, whatever its page says.
    pub(super) async fn keys_are_there(&self) -> bool {
        self.new.client.held_master_key().await.unwrap().is_some()
    }
}

/// What a page shows from the emoji on, when nobody waits for anything.
fn to_the_end(emoji: Option<Emoji>) -> [VerificationState; 4] {
    [
        VerificationState::Waiting,
        VerificationState::Compare(emoji.expect("seven emoji")),
        VerificationState::WaitingForOther,
        VerificationState::Done,
    ]
}

/// The new phone reads what the old one sealed, as soon as it says that it is
/// done. The old one says so when it has sent the record key.
#[test]
fn a_verified_phone_reads_the_records_of_the_account() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let phones = Phones::of_a_regular_account(&setup, "alice", 1300, true).await;
        let (room, record) = dm();
        let sealed = phones.old.identity.seal(CTX, &room, &record).await.unwrap();
        assert_eq!(cannot_seal(&phones.new.identity).await, waits());
        let error = phones.new.identity.restore_keys(None).await.unwrap_err();
        assert_eq!(error.code, codes::CROSS_SIGNING_NOT_HELD);
        let (mut new, mut old) = phones.compare().await;
        let emoji = new.emoji();
        for page in [&new, &old] {
            page.verification.confirm(true).await.unwrap();
        }
        harness.network.messaged();
        let mut sent = Vec::new();
        while !(new.is_done() && old.is_done()) {
            phones.sync().await;
            for page in [&mut new, &mut old] {
                page.look().await;
            }
            sent.extend(harness.network.messaged());
            assert!(!old.is_done() || !sent.is_empty());
            if new.is_done() {
                let opened = phones.new.identity.unseal(CTX, &room, &sealed).await.unwrap();
                assert_eq!(opened, Unsealed::Record(record.clone()));
            }
        }
        assert_eq!(sent, [device(&phones.new.client)], "nobody else gets it");
        for page in [&new, &old] {
            assert_eq!(page.shown, to_the_end(emoji));
            // Whoever looks only now sees nothing but the end.
            let states = page.verification.states().collect::<Vec<_>>().await;
            assert_eq!(states, [VerificationState::Done]);
        }
        // Then the user has nothing to type. This account has no key backup.
        let restored = phones.new.identity.restore_keys(None).await.unwrap();
        assert_eq!(restored, RecoveryOutcome::Complete);
        assert_eq!(phones.new.identity.restore_room_keys().await.unwrap(), None);
    });
}

/// The new phone knows the passwords that the account has had as the old one
/// does, as soon as it says that it is done, and refuses them for the next
/// identity. The server has only the last one by then. What the user has typed
/// in vain on the old one stays there.
#[test]
fn a_verified_phone_knows_what_was_used_before() {
    const WRONG: &str = "never a password of Alice";
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let phones = Phones::of_a_regular_account(&setup, "alice", 1360, true).await;
        let (old, new) = (&phones.old.identity, &phones.new.identity);
        for secret in [PASSWORD, OTHER_PASSWORD] {
            old.set_recovery(secret).await.unwrap();
        }
        old.restore_keys(Some(WRONG)).await.unwrap_err();
        let known = used(old).await;
        assert_eq!(known.len(), 2);

        let (mut on_new, mut on_old) = phones.compare().await;
        for page in [&on_new, &on_old] {
            page.verification.confirm(true).await.unwrap();
        }
        for _ in 0..SYNCS {
            if on_new.is_done() {
                break;
            }
            phones.sync().await;
            for page in [&mut on_new, &mut on_old] {
                page.look().await;
            }
        }
        assert!(on_new.is_done());
        assert_eq!(used(new).await, known);
        for phone in [old, new] {
            for secret in [PASSWORD, TYPED, OTHER_PASSWORD] {
                let refused = phone.start_reset(Some(secret)).await.unwrap_err();
                assert_eq!(code(refused), reused(), "{secret}");
            }
        }
        let refused = old.start_reset(Some(WRONG)).await.unwrap_err();
        assert_eq!(code(refused), reused());
        new.start_reset(Some(WRONG)).await.unwrap();
    });
}

/// What goes wrong with the record key on its way.
#[derive(Clone, Copy, PartialEq)]
enum Lost {
    Request,
    /// It arrives, and the old phone does not hear of that.
    Answer,
    /// The server answers that it cannot be encrypted for the new phone now.
    OnlyThisDevice,
}

/// The old phone sends the record key again when the server cannot be reached,
/// did not answer, or could not pass it on. Both wait for that.
#[test]
fn the_record_key_is_sent_until_it_arrives() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        for (name, seed, lost) in [
            ("alice", 1310, Lost::Request),
            ("bob", 1312, Lost::Answer),
            ("carol", 1314, Lost::OnlyThisDevice),
        ] {
            let phones = Phones::of_a_regular_account(&setup, name, seed, true).await;
            let (mut new, mut old) = phones.compare().await;
            match lost {
                Lost::Request | Lost::Answer => harness.network.break_after(0, lost == Lost::Answer),
                Lost::OnlyThisDevice => harness.network.lose_message(Ok(ToDeviceReport {
                    failed: vec![device(&phones.new.client)],
                })),
            }
            phones.confirm(&mut new, &mut old).await;
            assert!(!harness.network.is_whole());
            assert!(phones.keys_are_there().await);
            assert_eq!((new.is_done(), old.is_done()), (lost == Lost::Answer, false));

            harness.clock.advance(TIME_TO_TRY_AGAIN - Duration::from_millis(1));
            phones.go_on(&mut new, &mut old).await;
            assert!(!old.is_done());
            harness.clock.advance(Duration::from_millis(1));
            phones.go_on(&mut new, &mut old).await;
            assert!(new.is_done() && old.is_done());
            assert_eq!(
                sealed_with(&phones.new.identity).await,
                sealed_with(&phones.old.identity).await
            );
        }
    });
}

/// The old phone does not have the record key either: it is done, and the new
/// one a minute later, or when its user has had enough of waiting.
#[test]
fn a_record_key_that_does_not_come_is_waited_for_a_minute() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        for (name, seed, stops) in [("alice", 1320, false), ("bob", 1322, true)] {
            let phones = Phones::of_a_regular_account(&setup, name, seed, false).await;
            let (mut new, mut old) = phones.compare().await;
            phones.confirm(&mut new, &mut old).await;
            assert!(old.is_done() && !new.is_done());
            assert!(phones.keys_are_there().await);
            harness.clock.advance(TIME_TO_HAND_OVER - Duration::from_millis(1));
            phones.go_on(&mut new, &mut old).await;
            assert_eq!(new.shown.last(), Some(&VerificationState::WaitingForOther));
            if stops {
                new.verification.cancel().await.unwrap();
            } else {
                harness.clock.advance(Duration::from_millis(1));
            }
            new.look().await;
            assert!(new.is_done());
            assert_eq!(cannot_seal(&phones.new.identity).await, has_none());
        }
    });
}

/// The server takes no such message from the old phone. Trying again would not
/// help, so that one is done, and the new one waits for nothing.
#[test]
fn a_record_key_that_the_server_refuses_is_not_sent_again() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let phones = Phones::of_a_regular_account(&setup, "alice", 1354, true).await;
        let (mut new, mut old) = phones.compare().await;
        let refusal = UsirError::new(ErrorKind::Forbidden, "M_FORBIDDEN", "not from this device");
        harness.network.lose_message(Err(refusal));
        phones.confirm(&mut new, &mut old).await;
        assert!(old.is_done() && !new.is_done());
        assert_eq!(harness.network.messaged(), []);
        harness.clock.advance(TIME_TO_HAND_OVER);
        phones.go_on(&mut new, &mut old).await;
        assert!(new.is_done());
        assert_eq!(cannot_seal(&phones.new.identity).await, has_none());
    });
}

/// The new phone cannot ask the server whether there is a record key. It does
/// not take that for an answer, and gets the one that the old phone makes
/// meanwhile.
#[test]
fn a_new_phone_that_cannot_ask_is_not_done() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let phones = Phones::of_a_regular_account(&setup, "alice", 1350, false).await;
        let (mut new, mut old) = phones.compare().await;
        // The old phone has nothing to send.
        harness.network.break_after(0, false);
        phones.confirm(&mut new, &mut old).await;
        assert!(!harness.network.is_whole());
        assert!(old.is_done() && !new.is_done());

        harness.clock.advance(TIME_TO_TRY_AGAIN);
        phones.go_on(&mut new, &mut old).await;
        assert!(!new.is_done());
        let made = phones.old.identity.set_up_record_key(Some(&passphrase(RECOVERY))).await;
        made.unwrap();
        phones.go_on(&mut new, &mut old).await;
        assert!(new.is_done());
        assert_eq!(
            sealed_with(&phones.new.identity).await,
            sealed_with(&phones.old.identity).await
        );
    });
}

/// Nobody waits where nothing can come: the account has no secret storage, and
/// so no record key; or it is a key identity, whose phone reads it itself, and
/// takes none from the other one also when it cannot read what is there.
#[test]
fn a_new_phone_does_not_wait_for_what_nobody_sends() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let old = setup.regular_account("bob", 1330).await;
        let new = setup.server.logged_in_client(&regular("bob")).await;
        let regular = Phones::new(&harness, &old, &setup.phone_of(new, 1331));
        let old = setup.key_account(1332).await;
        old.identity.set_up_record_key(None).await.unwrap();
        let new = setup.on_a_new_phone(&old, 1333).await;
        let key_identity = Phones::new(&harness, &old, &new);
        let old = setup.key_account(1334).await;
        let of_the_seed = old.identity.recovery_secret().await.unwrap();
        let newer = SecretBytes::new(br#"{"v":2}"#.to_vec());
        let written = old.client.set_secret(&of_the_seed, RECORD_KEY_SECRET, &newer);
        written.await.unwrap();
        let new = setup.on_a_new_phone(&old, 1335).await;
        let of_a_newer_app = Phones::new(&harness, &old, &new);
        for phones in [&regular, &key_identity, &of_a_newer_app] {
            let (mut new, mut old) = phones.compare().await;
            let emoji = new.emoji();
            phones.confirm(&mut new, &mut old).await;
            for page in [&new, &old] {
                assert_eq!(page.shown, to_the_end(emoji));
            }
        }
        assert_eq!(
            sealed_with(&key_identity.new.identity).await,
            sealed_with(&key_identity.old.identity).await
        );
        let (_, code) = cannot_seal(&regular.new.identity).await;
        assert_eq!(code, codes::NO_RECORD_KEY);
        assert_eq!(cannot_seal(&of_a_newer_app.new.identity).await, waits());
    });
}

/// Without the same emoji on both phones the new one gets nothing.
#[test]
fn a_phone_that_was_not_verified_gets_no_record_key() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let phones = Phones::of_a_regular_account(&setup, "alice", 1340, true).await;
        for differed in [true, false] {
            let (mut new, mut old) = phones.compare().await;
            harness.network.messaged();
            if differed {
                old.verification.confirm(false).await.unwrap();
            } else {
                old.verification.cancel().await.unwrap();
            }
            phones.go_on(&mut new, &mut old).await;
            for page in [&new, &old] {
                assert_eq!(page.shown.last(), Some(&VerificationState::Ended { differed }));
            }
            assert_eq!(harness.network.messaged(), []);
            assert_eq!(cannot_seal(&phones.new.identity).await, waits());
        }
    });
}

/// The app may keep a verification for as long as it likes. The archive can be
/// closed all the same, and whoever still looks sees it end.
#[test]
fn a_verification_does_not_keep_the_archive_open() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let phones = Phones::of_a_regular_account(&setup, "alice", 1352, false).await;
        let (mut new, mut old) = phones.compare().await;
        phones.confirm(&mut new, &mut old).await;
        assert!(!new.is_done());
        let identity = Arc::downgrade(&phones.new.identity);
        drop(phones);
        assert!(identity.upgrade().is_some(), "the page waits for the record key");
        new.states = new.verification.states();
        assert!(identity.upgrade().is_none());
        new.look().await;
        assert!(new.is_done());
    });
}
