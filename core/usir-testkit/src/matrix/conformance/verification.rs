// SPDX-License-Identifier: AGPL-3.0-only

//! The cases of verifying a new device with one that holds the account's keys
//! ([`usir_types::verification`]). Both devices sync in turn until what the
//! case waits for is there: how many messages that takes is up to the client.

use usir_types::crypto::CrossSigningReset;
use usir_types::verification::{DeviceVerification, Emoji, VerificationRequest, VerificationState};

use super::backup_file::private_keys;
use super::*;

const ENDED: VerificationState = VerificationState::Ended { differed: false };
const DIFFERED: VerificationState = VerificationState::Ended { differed: true };

/// An account with an old phone, which set up cross-signing and the key
/// backup, and a new one, which has just logged in.
struct Phones {
    old: TestAccount,
    new: TestAccount,
    recovery: RecoverySecret,
}

/// A verification as each of the two phones has it.
struct Both {
    old: Arc<dyn DeviceVerification>,
    new: Arc<dyn DeviceVerification>,
}

impl Phones {
    async fn new(harness: &dyn MatrixHarness) -> Self {
        let phones = Self::strangers(harness).await;
        knows(harness, &phones.old, &phones.new).await;
        phones
    }

    /// The old phone has not heard of the new one yet.
    async fn strangers(harness: &dyn MatrixHarness) -> Self {
        Self::of(harness, harness.new_account().await).await
    }

    /// `old` has no identity yet and gets one. It has not heard of the new
    /// phone.
    async fn of(harness: &dyn MatrixHarness, old: TestAccount) -> Self {
        old.crypto
            .bootstrap_cross_signing()
            .await
            .expect("set up cross-signing");
        let recovery = new_recovery_key(&old);
        old.crypto.enable_recovery(&recovery).await.expect("enable recovery");
        old.crypto.reset_key_backup(&recovery).await.expect("a key backup");
        let new = harness.new_device(&old).await;
        Self { old, new, recovery }
    }

    async fn sync(&self, harness: &dyn MatrixHarness) {
        for phone in [&self.new, &self.old] {
            phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        }
    }

    /// Both sync until `so`.
    async fn until(&self, harness: &dyn MatrixHarness, what: &str, so: impl AsyncFn() -> bool) {
        for _ in 0..2 * harness.max_syncs() {
            if so().await {
                return;
            }
            self.sync(harness).await;
        }
        panic!("gave up waiting for {what}");
    }

    /// The new phone asks, and the old one lists that.
    async fn ask(&self, harness: &dyn MatrixHarness) -> (Arc<dyn DeviceVerification>, VerificationRequest) {
        let earlier = requests(&self.old);
        let new = self.new.crypto.request_verification().await.expect("ask");
        assert_eq!(new.state(), VerificationState::Waiting);
        assert_eq!(new.other_device(), None, "nobody has accepted");
        self.until(harness, "the request", async || {
            requests(&self.old).iter().any(|request| !earlier.contains(request))
        })
        .await;
        let mut listed = requests(&self.old);
        assert_eq!(listed.len(), 1);
        let request = listed.remove(0);
        assert_eq!(request.device_id, self.new.device_id());
        (new, request)
    }

    /// The new phone asks, unless it has already, and the old one accepts.
    async fn accept(&self, harness: &dyn MatrixHarness) -> Both {
        let (new, request) = self.ask(harness).await;
        let old = self.old.crypto.accept_verification(&request.id).await;
        let old = old.expect("accept");
        assert_eq!(old.state(), VerificationState::Waiting);
        assert_eq!(old.other_device(), Some(self.new.device_id()));
        Both { old, new }
    }

    /// Both show their emoji.
    async fn compare(&self, harness: &dyn MatrixHarness) -> Both {
        let both = self.accept(harness).await;
        self.until(harness, "the emoji", async || {
            emoji(&*both.new).is_some() && emoji(&*both.old).is_some()
        })
        .await;
        assert_eq!(both.new.other_device(), Some(self.old.device_id()));
        both
    }

    /// A verification from the beginning, which works.
    async fn complete(&self, harness: &dyn MatrixHarness) {
        let both = self.compare(harness).await;
        for verification in [&both.new, &both.old] {
            verification.confirm(true).await.expect("the same");
        }
        self.come_to(harness, &both, VerificationState::Done, VerificationState::Done)
            .await;
        self.keys_were_given().await;
    }

    /// Both verifications come to these ends.
    async fn come_to(&self, harness: &dyn MatrixHarness, both: &Both, new: VerificationState, old: VerificationState) {
        self.until(harness, "the end", async || {
            both.new.state().is_final() && both.old.state().is_final()
        })
        .await;
        assert_eq!((both.new.state(), both.old.state()), (new, old));
    }

    /// The new phone has none of the account's private keys, and nobody
    /// signed it.
    async fn nothing_was_given(&self) {
        let own = self.new.crypto.own_cross_signing().await.expect("own cross-signing");
        assert!(!own.has_private_keys && !own.device_signed);
        let keys = self.new.crypto.export_private_keys().await.expect("private keys");
        assert!(keys.cross_signing.is_none() && keys.key_backup.is_none());
    }

    /// The new phone has the account's private keys, and those of the old one
    /// are the same.
    async fn keys_were_given(&self) {
        let own = self.new.crypto.own_cross_signing().await.expect("own cross-signing");
        assert!(own.has_private_keys && own.device_signed);
        assert_eq!(held_master_key(&self.new).await, held_master_key(&self.old).await);
        assert_eq!(private_keys(&self.new).await, private_keys(&self.old).await);
    }
}

/// `phone` learns of `device`, another one of its account.
async fn knows(harness: &dyn MatrixHarness, phone: &TestAccount, device: &TestAccount) {
    let device_id = device.device_id();
    for _ in 0..harness.max_syncs() {
        for syncs in [device, phone] {
            syncs.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        }
        let devices = phone.matrix.devices(&phone.user_id).await.expect("devices");
        if devices.iter().any(|device| device.device_id == device_id) {
            return;
        }
    }
    panic!("the phone does not hear of the other device");
}

/// `phone` asks the others to verify it; whether it may.
async fn asks(phone: &TestAccount) -> usir_types::Result<()> {
    phone.crypto.request_verification().await.map(|_| ())
}

/// The emoji that a phone shows.
fn emoji(verification: &dyn DeviceVerification) -> Option<Emoji> {
    match verification.state() {
        VerificationState::Compare(emoji) => Some(emoji),
        _ => None,
    }
}

/// The requests that the phone lists.
fn requests(phone: &TestAccount) -> Vec<VerificationRequest> {
    let listed = phone.crypto.verification_requests().next().now_or_never();
    listed.flatten().expect("the list comes first")
}

/// Every state that the stream has until it ends or nothing new comes.
fn states_of(stream: &mut (impl futures::Stream<Item = VerificationState> + Unpin)) -> Vec<VerificationState> {
    let mut states = Vec::new();
    while let Some(Some(state)) = stream.next().now_or_never() {
        states.push(state);
    }
    states
}

/// The user compares the emoji on both phones and says that they are the
/// same: the new phone gets the private keys and the signature, reads what
/// was sent before it came, and gets what is sent from then on. The old phone
/// can send it encrypted to-device messages at once.
pub async fn a_new_phone_gets_the_keys_from_the_old_one(harness: &dyn MatrixHarness) {
    let phones = Phones::new(harness).await;
    let Phones { old, new, .. } = &phones;
    let bob = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &bob, &[old]).await;
    for member in [&bob, old] {
        set_rule(harness, member, &room, its_own_space(&room)).await;
    }
    let before = send_text(&bob, &room, "before").await;
    reads(harness, old, &before, "before").await;
    backed_up(harness, old, 1).await;

    let both = phones.compare(harness).await;
    let mut states = both.new.states();
    let shown = emoji(&*both.new).expect("emoji");
    assert_eq!(emoji(&*both.old), Some(shown));
    assert!(shown.iter().all(|number| *number < 64));
    assert_eq!(states_of(&mut states), [VerificationState::Compare(shown)]);

    both.new.confirm(true).await.expect("the same");
    assert_eq!(both.new.state(), VerificationState::WaitingForOther);
    let again = both.new.confirm(true).await;
    assert_eq!(again.unwrap_err().kind, ErrorKind::InvalidInput);
    phones.sync(harness).await;
    assert_eq!(emoji(&*both.old), Some(shown), "the old phone still asks");
    phones.nothing_was_given().await;
    both.old.confirm(true).await.expect("the same");
    phones
        .until(harness, "the old phone", async || both.old.state().is_final())
        .await;
    assert_eq!(both.old.state(), VerificationState::Done);
    let master_key = held_master_key(old).await.expect("the old phone has the keys");
    let target = DeviceTarget {
        user_id: new.user_id.clone(),
        device_id: new.device_id(),
    };
    let content = json!({ "for": "the new phone" });
    let report = old
        .matrix
        .send_to_device("org.usir.test", &[target], &master_key, content.clone())
        .await
        .expect("send to the new phone");
    assert!(report.failed.is_empty());
    let sent = sync_until(harness, new, "what the old phone sent", |item| {
        to_device(item, "org.usir.test")
    })
    .await;
    assert_eq!(sent.content, content);

    phones
        .come_to(harness, &both, VerificationState::Done, VerificationState::Done)
        .await;
    phones.keys_were_given().await;
    assert_eq!(states_of(&mut states).last(), Some(&VerificationState::Done));
    assert_eq!(states.next().await, None, "nothing comes after the end");

    // It is over: nothing to compare, and nothing to end.
    let late = both.new.confirm(false).await;
    assert_eq!(late.unwrap_err().kind, ErrorKind::InvalidInput);
    both.old.cancel().await.expect("nothing to end");
    assert_eq!(both.old.state(), VerificationState::Done);
    assert_eq!(asks(new).await.unwrap_err().kind, ErrorKind::InvalidInput);

    new.crypto.restore_room_keys_from_backup().await.expect("room keys");
    fetches(new, &room, &before, "before").await;
    sees_signed(harness, &bob, new).await;
    let after = send_text(&bob, &room, "after").await;
    reads(harness, new, &after, "after").await;
}

/// The user says on one phone that the emoji differ: both know it, and the
/// new phone gets nothing, also when the user has said on the other one that
/// they are the same.
pub async fn different_emoji_give_nothing_away(harness: &dyn MatrixHarness) {
    let phones = Phones::new(harness).await;
    for new_phone_says_it in [true, false] {
        let both = phones.compare(harness).await;
        let (says_it, other) = match new_phone_says_it {
            true => (&both.new, &both.old),
            false => (&both.old, &both.new),
        };
        other.confirm(true).await.expect("the same");
        phones.sync(harness).await;
        says_it.confirm(false).await.expect("not the same");
        assert_eq!(says_it.state(), DIFFERED);
        phones.come_to(harness, &both, DIFFERED, DIFFERED).await;
        phones.nothing_was_given().await;
    }
}

/// Either phone can end it at every step, and then it ends on the other one.
pub async fn verifications_can_be_ended_at_every_step(harness: &dyn MatrixHarness) {
    let phones = Phones::new(harness).await;
    let old = &phones.old.crypto;
    let (asking, request) = phones.ask(harness).await;
    assert_eq!(
        asking.confirm(true).await.unwrap_err().kind,
        ErrorKind::InvalidInput,
        "there are no emoji yet"
    );
    asking.cancel().await.expect("withdraw the request");
    assert_eq!(asking.state(), ENDED);
    phones
        .until(harness, "the request to go", async || requests(&phones.old).is_empty())
        .await;
    let late = old.accept_verification(&request.id).await.map(|_| ());
    assert_refused(late, ErrorKind::NotFound, M_NOT_FOUND, "a request that was withdrawn");

    let (asking, request) = phones.ask(harness).await;
    old.decline_verification(&request.id).await.expect("decline");
    assert_eq!(requests(&phones.old), []);
    phones
        .until(harness, "the answer", async || asking.state().is_final())
        .await;
    assert_eq!(asking.state(), ENDED);
    old.decline_verification(&request.id).await.expect("nothing to decline");

    for (step, new_phone_ends_it) in [(0, true), (0, false), (1, true), (1, false), (2, true), (2, false)] {
        let both = match step {
            0 => phones.accept(harness).await,
            _ => phones.compare(harness).await,
        };
        if step == 2 {
            both.new.confirm(true).await.expect("the same");
        }
        let ends_it = if new_phone_ends_it { &both.new } else { &both.old };
        ends_it.cancel().await.expect("end it");
        assert_eq!(ends_it.state(), ENDED);
        phones.come_to(harness, &both, ENDED, ENDED).await;
        ends_it.cancel().await.expect("nothing to end");
    }
    phones.nothing_was_given().await;
}

/// Only a phone without the keys asks, and only when another one can give
/// them.
pub async fn phones_that_cannot_give_the_keys_are_not_asked(harness: &dyn MatrixHarness) {
    let first = harness.new_account().await;
    let second = harness.new_device(&first).await;
    let nobody = |result, what| assert_refused(result, ErrorKind::NotFound, M_NOT_FOUND, what);
    nobody(asks(&second).await, "the account has no identity");
    let set_up = first.crypto.bootstrap_cross_signing().await;
    set_up.expect("set up cross-signing");
    assert_eq!(asks(&first).await.unwrap_err().kind, ErrorKind::InvalidInput);

    // Nobody has signed the third one, and it has no keys.
    let third = harness.new_device(&first).await;
    let asking = second.crypto.request_verification().await.expect("ask the first phone");
    let phones = Phones {
        old: third,
        new: second,
        recovery: new_recovery_key(&first),
    };
    phones.sync(harness).await;
    assert_eq!(requests(&phones.old), []);
    asking.cancel().await.expect("withdraw the request");
    first.matrix.log_out().await.expect("log out");
    nobody(asks(&phones.new).await, "only a device that nobody signed is left");
}

/// Two phones that ask at the same time get nothing, as other Matrix clients
/// have it. The next one that asks alone does.
pub async fn requests_at_the_same_time_end_each_other(harness: &dyn MatrixHarness) {
    let phones = Phones::new(harness).await;
    let other = harness.new_device(&phones.old).await;
    knows(harness, &phones.old, &other).await;
    let mut asking = Vec::new();
    for phone in [&phones.new, &other] {
        asking.push(phone.crypto.request_verification().await.expect("ask"));
    }
    phones
        .until(harness, "both to end", async || {
            other.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
            asking.iter().all(|asking| asking.state().is_final())
        })
        .await;
    assert!(asking.iter().all(|asking| asking.state() == ENDED));
    assert_eq!(requests(&phones.old), []);
    phones.complete(harness).await;
}

/// When the new phone asks again, its first request goes, and the second one
/// can be answered.
pub async fn another_request_takes_the_place_of_the_first(harness: &dyn MatrixHarness) {
    let phones = Phones::new(harness).await;
    let (asking, first) = phones.ask(harness).await;
    let again = phones.new.crypto.request_verification().await.expect("ask again");
    assert_eq!(asking.state(), ENDED);
    phones
        .until(harness, "the second request", async || {
            requests(&phones.old).iter().any(|request| request.id != first.id)
        })
        .await;
    assert_eq!(requests(&phones.old).len(), 1);
    assert_eq!(again.state(), VerificationState::Waiting);
    phones.complete(harness).await;
}

/// A phone that was off hears of the new device and of its request with one
/// sync. The new one asks again after a while, which reaches it then.
pub async fn a_phone_that_was_off_hears_of_the_request(harness: &dyn MatrixHarness) {
    let phones = Phones::strangers(harness).await;
    let asking = phones.new.crypto.request_verification().await.expect("ask");
    phones
        .until(harness, "the request", async || {
            harness.pass(Duration::from_secs(5));
            requests(&phones.old).len() == 1
        })
        .await;
    assert_eq!(asking.state(), VerificationState::Waiting);
}

/// A request that nobody answers ends after ten minutes on both phones.
pub async fn a_request_does_not_wait_forever(harness: &dyn MatrixHarness) {
    let phones = Phones::new(harness).await;
    let (asking, request) = phones.ask(harness).await;
    harness.pass(Duration::from_secs(9 * 60));
    phones.sync(harness).await;
    assert_eq!(asking.state(), VerificationState::Waiting);
    assert_eq!(requests(&phones.old), std::slice::from_ref(&request));
    harness.pass(Duration::from_secs(60));
    phones.old.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    assert_eq!(requests(&phones.old), []);
    let late = phones.old.crypto.accept_verification(&request.id).await.map(|_| ());
    assert_refused(late, ErrorKind::NotFound, M_NOT_FOUND, "a request that is too old");
    phones.new.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    assert_eq!(asking.state(), ENDED);
}

/// The pause of a key rotation ends a verification, on the phone that would
/// give the keys and on the one that would get them, and no other begins.
/// A request waits until the pause is over.
pub async fn a_pause_ends_a_verification(harness: &dyn MatrixHarness) {
    let phones = Phones::new(harness).await;
    let (old, new) = (&phones.old.crypto, &phones.new.crypto);
    let refused = |result, what| {
        assert_refused(result, ErrorKind::Unavailable, codes::KEY_ROTATION_UNDER_WAY, what);
    };
    let (asking, request) = phones.ask(harness).await;
    old.pause_for_key_rotation().await.expect("pause");
    assert_eq!(requests(&phones.old), []);
    refused(
        old.accept_verification(&request.id).await.map(|_| ()),
        "give the keys away",
    );
    old.resume_after_key_rotation().await.expect("resume");
    phones
        .until(harness, "the request again", async || {
            requests(&phones.old) == [request.clone()]
        })
        .await;
    asking.cancel().await.expect("withdraw the request");

    for old_phone_pauses in [true, false] {
        let both = phones.compare(harness).await;
        let (pauses, stops) = match old_phone_pauses {
            true => (old, &both.old),
            false => (new, &both.new),
        };
        pauses.pause_for_key_rotation().await.expect("pause");
        assert_eq!(stops.state(), ENDED);
        phones.come_to(harness, &both, ENDED, ENDED).await;
        if !old_phone_pauses {
            refused(asks(&phones.new).await, "ask for the keys");
        }
        pauses.resume_after_key_rotation().await.expect("resume");
    }
    phones.nothing_was_given().await;
}

/// The new phone gets the keys from secret storage or from a backup file
/// while it compares the emoji: that ends the verification.
pub async fn recovering_ends_a_verification(harness: &dyn MatrixHarness) {
    let mut phones = Phones::new(harness).await;
    for from_a_file in [true, false] {
        let both = phones.compare(harness).await;
        let crypto = &phones.new.crypto;
        let recovered = match from_a_file {
            true => crypto.import_private_keys(&private_keys(&phones.old).await).await,
            false => crypto.recover(&phones.recovery).await,
        };
        assert_eq!(recovered.expect("recover"), RecoveryOutcome::Complete);
        assert_eq!(both.new.state(), ENDED);
        phones.come_to(harness, &both, ENDED, ENDED).await;
        phones.keys_were_given().await;
        if from_a_file {
            phones.new = harness.new_device(&phones.old).await;
            knows(harness, &phones.old, &phones.new).await;
        }
    }
}

/// The user of the new phone gives the account another identity instead: that
/// ends the verification, and also one that begins before the second
/// verification of the reset.
pub async fn a_reset_ends_a_verification(harness: &dyn MatrixHarness) {
    let phones = Phones::of(harness, harness.new_reauth_account().await).await;
    knows(harness, &phones.old, &phones.new).await;
    let crypto = &phones.new.crypto;
    let first = phones.compare(harness).await;
    let made = crypto.start_cross_signing_reset().await.expect("make the keys");
    let submitted = crypto.submit_cross_signing_reset().await.expect("submit them");
    let CrossSigningReset::NeedsReauth { uia_session } = submitted else {
        panic!("another identity needs a second verification");
    };
    assert_eq!(first.new.state(), ENDED);
    phones.come_to(harness, &first, ENDED, ENDED).await;

    let second = phones.compare(harness).await;
    let credential = harness.reauth_credential(&phones.new, &uia_session).await;
    let finished = crypto.finish_cross_signing_reset(&credential).await;
    finished.expect("finish the reset");
    assert_eq!(second.new.state(), ENDED);
    phones.come_to(harness, &second, ENDED, ENDED).await;
    assert_eq!(held_master_key(&phones.new).await, Some(made));
}

/// What a phone knows of a verification is gone when its app stops. The other
/// one can still have it when the new phone asks again, and ends both then;
/// after that everything is as before.
pub async fn an_app_that_stops_loses_its_verification(harness: &dyn MatrixHarness) {
    let mut phones = Phones::new(harness).await;
    let lost = phones.compare(harness).await;
    phones.new = harness.restart(phones.new).await;
    let asking = phones.new.crypto.request_verification().await.expect("ask again");
    let both = Both {
        old: lost.old,
        new: asking,
    };
    phones.come_to(harness, &both, ENDED, ENDED).await;
    phones.complete(harness).await;
}
