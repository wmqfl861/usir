// SPDX-License-Identifier: AGPL-3.0-only

//! Starting over with a new cross-signing identity
//! ([`DeviceIdentity::start_reset`]): whether what the user has afterwards
//! brings everything back, and nothing from before opens what is new,
//! wherever it was interrupted.

use futures::poll;
use usir_testkit::identity::conformance::declared;
use usir_types::archive::codes as archive_codes;
use usir_types::crypto::{RECOVERY_NOTE_EVENT_TYPE, ReauthCredential, RecoveryOutcome};
use usir_types::identity::{ChainComparison, IdentityVerdict, MasterKeyBinding};

use super::changing_phones::{BOTH_WAYS, Way, next_phone, with_the_keys_of};
use super::recovering::{
    Message, OTHER_PASSWORD, PASSWORD, Real, TYPED, alices_phone, brings_back, has, known, new_phone, opens_nothing,
    typed,
};
use super::setting_up::{
    DEFAULT_KEY, comes_back, default_key, reads_message, registered, with_the_words_of, write_another, write_message,
};
use super::*;
use crate::backup::codes::PASSWORD_WEAK;

/// What the user has afterwards.
pub(super) const NEXT: &str = "what Alice takes after that";

/// A phone of an account with everything, and what there is before a reset.
pub(super) struct Before<'a> {
    pub(super) phone: Real<'a>,
    /// What this phone has written, all in one room.
    pub(super) messages: Vec<Message>,
    pub(super) master_key: MasterKey,
    /// The version of the key backup.
    pub(super) backup: String,
    /// The ID of the record key.
    pub(super) record_key: Json,
}

/// The version of the key backup of `phone`.
pub(super) fn backup(setup: &Setup<'_, RealIdentityHarness>, phone: &Real<'_>) -> String {
    let backup = setup.server.key_backup(&phone.user_id(), None);
    backup.expect("a key backup").version
}

/// The phone of a key identity, or of a regular account with a password.
pub(super) async fn with_everything<'a>(setup: &Setup<'a, RealIdentityHarness>, is_key: bool, seed: u64) -> Before<'a> {
    let phone = if is_key {
        let phone = registered(setup, seed).await;
        phone.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready);
        phone
    } else {
        let phone = alices_phone(setup, seed).await;
        phone.identity.set_recovery(PASSWORD).await.unwrap();
        phone
    };
    let messages = vec![write_message(&phone).await];
    Before {
        messages,
        master_key: phone.master_key().await,
        backup: backup(setup, &phone),
        record_key: sealed_with(&phone.identity).await,
        phone,
    }
}

/// What the user gives for it: a key identity needs nothing.
pub(super) fn given(is_key: bool) -> Option<&'static str> {
    (!is_key).then_some(NEXT)
}

/// A reset that waits for the second verification, and that.
pub(super) struct Verified {
    pending: PendingReset,
    credential: ReauthCredential,
}

/// The user has begun on `phone`, and passed the second verification.
pub(super) async fn verified(
    setup: &Setup<'_, RealIdentityHarness>,
    phone: &Real<'_>,
    given: Option<&str>,
) -> Result<Verified> {
    let ResetStarted::NeedsReauth(pending) = phone.identity.start_reset(given).await? else {
        panic!("the account has an identity");
    };
    assert!(keeps_no_secret(phone));
    let credential = setup
        .server
        .reauth_credential(&phone.user_id(), &pending.uia_session)
        .unwrap();
    Ok(Verified { pending, credential })
}

/// The user starts over on `phone`, or goes on where that stopped.
pub(super) async fn start_over(
    setup: &Setup<'_, RealIdentityHarness>,
    phone: &Real<'_>,
    given: Option<&str>,
) -> Result<()> {
    let ResetStarted::NeedsReauth(pending) = phone.identity.start_reset(given).await? else {
        return Ok(());
    };
    let credential = setup.server.reauth_credential(&phone.user_id(), &pending.uia_session);
    phone.identity.finish_reset(&pending, &credential.unwrap()).await
}

/// Whether nothing is left in the memory of `phone` of what the user gave.
fn keeps_no_secret(phone: &Real<'_>) -> bool {
    lock(&phone.identity.resetting).is_none()
}

/// The user goes on with what they were `verified` for, and the connection of
/// the phone breaks at the request that comes after `last`.
pub(super) async fn breaks_after(
    harness: &RealIdentityHarness,
    phone: &Real<'_>,
    verified: &Verified,
    last: &'static str,
) {
    for answered in 1..20 {
        harness.network.requests();
        harness.network.break_after(answered, false);
        let finishing = phone.identity.finish_reset(&verified.pending, &verified.credential);
        assert_eq!(finishing.await.unwrap_err().kind, ErrorKind::Network);
        let requests = harness.network.requests();
        if requests.iter().rev().nth(1) == Some(&last) {
            return;
        }
    }
    panic!("no {last} was asked for");
}

/// The next phone of the account of `before`, which has got its keys in one of
/// the ways and has looked at nothing yet. The user has started over on the
/// old one, and that broke off once the server had taken the new identity.
async fn with_a_left_reset<'a>(
    setup: &Setup<'a, RealIdentityHarness>,
    before: &Before<'_>,
    way: Way,
    seed: u64,
) -> Real<'a> {
    let old = &before.phone;
    let verified = verified(setup, old, given(old.mnemonic.is_some())).await.unwrap();
    breaks_after(setup.harness, old, &verified, "finish_cross_signing_reset").await;
    setup.harness.network.mend();
    with_the_keys_of(setup, old, way, seed, "the next phone").await
}

/// `phone` after the app was closed and started again. What its client had
/// only in memory is gone.
pub(super) async fn opened_again<'a>(setup: &Setup<'a, RealIdentityHarness>, phone: &Real<'_>) -> Real<'a> {
    let client = setup.server.client();
    client.restore_session(phone.client.session().unwrap()).await.unwrap();
    client.sync_once(Duration::ZERO).await.unwrap();
    on_the_same_phone(setup, phone, client)
}

/// `phone` after the server has logged it out, and the user has logged in on it
/// again: it is a new device with all that the app had stored there.
pub(super) async fn logged_in_again<'a>(setup: &Setup<'a, RealIdentityHarness>, phone: &Real<'_>) -> Real<'a> {
    let client = setup
        .server
        .logged_in_client(phone.user_id().localpart().unwrap())
        .await;
    client.sync_once(Duration::ZERO).await.unwrap();
    on_the_same_phone(setup, phone, client)
}

/// `client` on the same phone as `phone`, with all that this has stored.
pub(super) fn on_the_same_phone<'a>(
    setup: &Setup<'a, RealIdentityHarness>,
    phone: &Real<'_>,
    client: FakeMatrixClient,
) -> Real<'a> {
    let mut again = setup.phone_of(client, 1);
    let old = &phone.identity;
    again.identity = DeviceIdentity::new(
        again.identity.matrix.clone(),
        again.identity.crypto.clone(),
        old.secrets.clone(),
        old.archive.clone(),
        old.clock.clone(),
        old.rng.clone(),
    );
    again.mnemonic = phone.mnemonic.clone();
    again
}

/// Whether the account has another identity than `before`.
pub(super) fn is_another(setup: &Setup<'_, RealIdentityHarness>, before: &Before<'_>) -> bool {
    let shown = setup.server.shown_identity(&before.phone.user_id());
    setup.harness.network.master_key(&shown.expect("an identity")) != before.master_key
}

/// `phone` has started over since `before`: what the user has brings
/// everything back, and nothing from before is good for what is new, also in
/// a room where this phone wrote before.
pub(super) async fn has_started_over(
    setup: &Setup<'_, RealIdentityHarness>,
    phone: &Real<'_>,
    before: &Before<'_>,
    what: &str,
) {
    let user = phone.user_id();
    assert!(is_another(setup, before), "{what}");
    assert!(!phone.identity.is_half_reset().await.expect(what), "{what}");
    assert_ne!(backup(setup, phone), before.backup, "{what}");
    assert_ne!(sealed_with(&phone.identity).await, before.record_key, "{what}");
    if phone.mnemonic.is_some() {
        comes_back(setup, phone, 1998, what).await;
        let next = with_the_words_of(setup, phone, 1997).await;
        next.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(next.identity.set_up().await.expect(what), SetUp::Ready, "{what}");
        for message in &before.messages {
            assert!(reads_message(&next, message).await, "{what}");
        }
    } else {
        assert_eq!(known(phone).await, has(Recovery::Password), "{what}");
        let messages: Vec<&Message> = before.messages.iter().collect();
        brings_back(setup, phone, NEXT, &messages, what).await;
        opens_nothing(phone, PASSWORD, what).await;
    }
    let (room, message) = write_another(phone, &before.messages[0].0).await;
    for (version, expected) in [(&backup(setup, phone), true), (&before.backup, false)] {
        let is_there = setup.server.is_backed_up(&user, version, &room, &message).unwrap();
        assert_eq!(is_there, expected, "{what}: {version}");
    }
}

/// Nothing has changed since `before`.
pub(super) async fn is_as_before(setup: &Setup<'_, RealIdentityHarness>, before: &Before<'_>, what: &str) {
    assert!(!is_another(setup, before), "{what}");
    let phone = &before.phone;
    assert_eq!(phone.identity.set_up().await.expect(what), SetUp::Ready, "{what}");
    assert_eq!(sealed_with(&phone.identity).await, before.record_key, "{what}");
    if phone.mnemonic.is_some() {
        comes_back(setup, phone, 1996, what).await;
    } else {
        phone.identity.look_at_recovery().await.expect(what);
        assert_eq!(known(phone).await, has(Recovery::Password), "{what}");
        brings_back(setup, phone, PASSWORD, &[&before.messages[0]], what).await;
    }
    assert_eq!(backup(setup, phone), before.backup, "{what}");
}

/// The phone has a new identity, and the app was closed before what the user
/// gave for it was in use. They are told at once that nothing brings the
/// account back, and anything else than what they had before will do.
pub(super) async fn asks_again(
    setup: &Setup<'_, RealIdentityHarness>,
    phone: &Real<'_>,
    before: &Before<'_>,
    what: &str,
) {
    for looks in [false, true] {
        if looks {
            phone.identity.look_at_recovery().await.expect(what);
        }
        let known = known(phone).await.expect(what);
        assert_eq!(known.has, Recovery::Missing, "{what}");
        assert!(known.remind_from.expect(what) <= setup.harness.clock.now(), "{what}");
    }
    // Nor is any other phone to say so.
    let note = phone.client.recovery_note().await.unwrap().expect(what);
    assert_eq!(note.key_id, None, "{what}");
    for typed in [PASSWORD, TYPED] {
        let refused = phone.identity.set_recovery(typed).await.expect_err(what);
        assert_eq!(code(refused), reused(), "{what}");
    }
    phone.identity.set_recovery(NEXT).await.expect(what);
    has_started_over(setup, phone, before, what).await;
}

pub(super) fn reused() -> (ErrorKind, String) {
    (ErrorKind::InvalidInput, codes::RECOVERY_SECRET_REUSED.to_owned())
}

/// What is left in the memory of the phone after a reset stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Left {
    Everything,
    /// The app has made its modules anew.
    NoModules,
    /// The app was closed and opened again.
    Nothing,
}

/// What happens after that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    /// The app goes on by itself.
    ByItself,
    /// The user tries the same step once more.
    Again,
    /// The one, and then the other.
    ByItselfAndAgain,
    /// The user begins once more.
    FromTheStart,
    /// The user sets what brings the account back, as the app asks them to.
    /// Only for a regular account.
    SetsRecovery,
}

const WAYS: [(Left, Then); 12] = [
    (Left::Everything, Then::ByItself),
    (Left::Everything, Then::Again),
    (Left::Everything, Then::ByItselfAndAgain),
    (Left::Everything, Then::FromTheStart),
    (Left::NoModules, Then::ByItself),
    (Left::NoModules, Then::Again),
    (Left::NoModules, Then::ByItselfAndAgain),
    (Left::Nothing, Then::ByItself),
    (Left::Nothing, Then::FromTheStart),
    (Left::Everything, Then::SetsRecovery),
    (Left::NoModules, Then::SetsRecovery),
    (Left::Nothing, Then::SetsRecovery),
];

/// Both kinds of accounts, and for each every way in which a reset can go on.
fn every_way() -> impl Iterator<Item = (bool, Left, Then)> {
    let kinds = [false, true].into_iter();
    let ways = kinds.flat_map(|is_key| WAYS.map(|(left, then)| (is_key, left, then)));
    ways.filter(|(is_key, _, then)| !is_key || *then != Then::SetsRecovery)
}

/// Goes on with a reset on the phone of `before` that stopped, for which the
/// user was `verified` or not yet, and looks at how that ends.
async fn goes_on(
    setup: &Setup<'_, RealIdentityHarness>,
    mut before: Before<'_>,
    verified: Option<&Verified>,
    (left, then): (Left, Then),
    what: &str,
) {
    // The user does not wait for the rest of it.
    let another = write_another(&before.phone, &before.messages[0].0).await;
    before.messages.push(another);
    match left {
        Left::Everything => {}
        Left::NoModules => before.phone.identity = restarted(&before.phone.identity),
        Left::Nothing => before.phone = opened_again(setup, &before.phone).await,
    }
    let phone = &before.phone;
    let is_key = phone.mnemonic.is_some();
    let rest = phone.identity.archive.record(MODULE, "reset").await.unwrap();
    let is_done = is_another(setup, &before) && rest.is_none();
    // It says so for as long as what it writes goes where it went before, and
    // never takes it for what somebody else did.
    let held = phone.identity.crypto.held_master_key().await.unwrap();
    let is_gone = held.as_ref() != Some(&before.master_key);
    let is_half = phone.identity.is_half_reset().await.expect(what);
    assert_eq!(is_half, is_gone && !is_done, "{what}");
    assert_eq!(phone.identity.standing().await.expect(what).concerns, [], "{what}");
    if !is_key {
        phone.identity.look_at_recovery().await.expect(what);
        let is_whole = is_done || !is_another(setup, &before);
        let known = known(phone).await.expect(what).has;
        assert_eq!(known == Recovery::Password, is_whole, "{what}: {known:?}");
    }

    if matches!(then, Then::ByItself | Then::ByItselfAndAgain) {
        assert_eq!(phone.identity.set_up().await.expect(what), SetUp::Ready, "{what}");
    }
    match (then, verified) {
        (Then::ByItself, _) if !is_another(setup, &before) => {
            is_as_before(setup, &before, what).await;
            // Another one works as if there had been none.
            start_over(setup, phone, given(is_key)).await.expect(what);
        }
        (Then::ByItself, _) if left != Left::Everything && !is_done && !is_key => {
            return asks_again(setup, phone, &before, what).await;
        }
        (Then::ByItself, _) => {}
        (Then::Again | Then::ByItselfAndAgain, Some(Verified { pending, credential })) => {
            phone.identity.finish_reset(pending, credential).await.expect(what);
        }
        (Then::SetsRecovery, _) if is_another(setup, &before) => {
            phone.identity.set_recovery(NEXT).await.expect(what);
        }
        (Then::FromTheStart, _) if !is_key => {
            for typed in [PASSWORD, TYPED] {
                let refused = phone.identity.start_reset(Some(typed)).await.expect_err(what);
                assert_eq!(code(refused), reused(), "{what}");
            }
            match start_over(setup, phone, Some(NEXT)).await {
                // It is what they have.
                Err(refused) if is_done => assert_eq!(code(refused), reused(), "{what}"),
                started => started.expect(what),
            }
        }
        _ => start_over(setup, phone, given(is_key)).await.expect(what),
    }
    assert_eq!(phone.identity.set_up().await.expect(what), SetUp::Ready, "{what}");
    has_started_over(setup, phone, &before, what).await;
}

/// Both kinds of accounts have another identity afterwards, another key
/// backup and another record key, and everything comes back with what the user
/// has: the seed of a key identity, or what they gave for it. Whoever knows
/// the account sees that its identity is another one.
#[test]
fn everything_is_new_and_comes_back() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        for (is_key, seed) in [(false, 1600), (true, 1601)] {
            let what = format!("key identity: {is_key}");
            let before = with_everything(&setup, is_key, seed).await;
            let phone = &before.phone;
            let bob = setup.regular_account(&format!("bob{seed}"), seed + 50).await;
            let first = bob.check(&phone.user_id()).await;
            let mut events = phone.identity.subscribe();

            start_over(&setup, phone, given(is_key)).await.unwrap();
            assert!(keeps_no_secret(phone), "{what}");
            assert_eq!(drain(&mut events), [IdentityEvent::RecordKeyChanged], "{what}");
            // The rest of a key identity: its declaration names the new one.
            assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready, "{what}");
            has_started_over(&setup, phone, &before, &what).await;
            let seen = bob.check(&phone.user_id()).await;
            assert_ne!(seen.master_key, first.master_key, "{what}");
            if is_key {
                assert_eq!(seen.verdict(), IdentityVerdict::Changed);
                assert_eq!(valid(&seen), (ChainComparison::Same, MasterKeyBinding::Changed));
            }
            // Nothing is left to do.
            harness.network.requests();
            for identity in [&phone.identity, &restarted(&phone.identity)] {
                assert_eq!(identity.set_up().await.unwrap(), SetUp::Ready, "{what}");
                let asked = harness.network.requests();
                assert!(asked.len() <= 3, "{what}: {asked:?}");
            }
        }
    });
}

/// Another phone that held the identity from before, and was trusted by this
/// one, gets nothing of what is new (T30 of the threat model): not the
/// record key, not the keys of messages, and no signature.
#[test]
fn an_old_phone_gets_nothing() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        for (is_key, seed) in [(false, 1610), (true, 1612)] {
            let what = format!("key identity: {is_key}");
            let before = with_everything(&setup, is_key, seed).await;
            let phone = &before.phone;
            let old = if is_key {
                let old = with_the_words_of(&setup, phone, seed + 1).await;
                old.client.sync_once(Duration::ZERO).await.unwrap();
                old
            } else {
                let old = new_phone(&setup, phone, seed + 1).await;
                let secret = typed(PASSWORD, &old);
                old.client.recover(&secret).await.unwrap();
                old.identity.receive_record_key(&secret).await.unwrap();
                old
            };
            assert_eq!(old.identity.set_up().await.unwrap(), SetUp::Ready, "{what}");
            sync(&harness, phone).await;
            assert!(reads_message(&old, &before.messages[0]).await, "{what}");
            assert!(old.client.own_cross_signing().await.unwrap().device_signed, "{what}");
            harness.network.messaged();

            let verified = verified(&setup, phone, given(is_key)).await.unwrap();
            breaks_after(&harness, phone, &verified, "finish_cross_signing_reset").await;
            let meanwhile = write_another(phone, &before.messages[0].0).await;
            let finishing = phone.identity.finish_reset(&verified.pending, &verified.credential);
            finishing.await.unwrap();
            assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready, "{what}");
            let (room, record) = dm();
            let sealed = phone.identity.seal(CTX, &room, &record).await.unwrap();
            let message = write_another(phone, &before.messages[0].0).await;
            assert_eq!(harness.network.messaged(), [], "{what}");
            sync(&harness, &old).await;
            let own = old.client.own_cross_signing().await.unwrap();
            assert!(!own.has_private_keys && !own.device_signed, "{what}: {own:?}");
            // Only the user can say that this phone may go on.
            assert_eq!(old.identity.set_up().await.unwrap(), SetUp::NotHeld, "{what}");
            for message in [&meanwhile, &message] {
                assert!(!reads_message(&old, message).await, "{what}");
            }
            let read = old.identity.unseal(CTX, &room, &sealed).await;
            assert_eq!(code(read.unwrap_err()), waits(), "{what}");
        }
    });
}

/// What the user has now must not become what they have afterwards: the old
/// identity is under it, for whoever knows it. However it is typed.
#[test]
fn what_opens_the_old_identity_is_refused() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = with_everything(&setup, false, 1620).await;
        for typed in [PASSWORD, TYPED] {
            let refused = before.phone.identity.start_reset(Some(typed)).await.unwrap_err();
            assert_eq!(code(refused), reused());
        }
        is_as_before(&setup, &before, "after it was refused").await;
        let phone = &before.phone;
        let key = phone.client.generate_recovery_key().unwrap().expose().to_owned();
        phone.identity.set_recovery(&key).await.unwrap();
        for typed in [&key, &key.replace(' ', "")] {
            let refused = phone.identity.start_reset(Some(typed)).await.unwrap_err();
            assert_eq!(code(refused), reused());
        }
        // The one before that opens nothing any more, unless the server puts
        // back what it opened.
        let refused = phone.identity.start_reset(Some(PASSWORD)).await.unwrap_err();
        assert_eq!(code(refused), reused());
        start_over(&setup, phone, Some(NEXT)).await.unwrap();
        brings_back(&setup, phone, NEXT, &[&before.messages[0]], "with a new one").await;
        // Nor does any of them ever recover the new identity.
        for typed in [PASSWORD, TYPED, &key] {
            opens_nothing(phone, typed, "with a new one").await;
            let refused = phone.identity.set_recovery(typed).await.unwrap_err();
            assert_eq!(code(refused), reused());
        }
        brings_back(&setup, phone, NEXT, &[&before.messages[0]], "after they were refused").await;
    });
}

/// What will not do is refused before anything changes.
#[test]
fn what_will_not_do_changes_nothing() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = with_everything(&setup, false, 1630).await;
        let key_identity = with_everything(&setup, true, 1631).await;
        let locked = with_everything(&setup, true, 1632).await;
        harness.set_phone_locked(&locked.phone.identity, true);
        let rotated = with_everything(&setup, true, 1633).await;
        setup.rotate(&rotated.phone).await;
        let rotating = with_everything(&setup, true, 1634).await;
        rotating.phone.client.pause_for_key_rotation().await.unwrap();
        let nobody = setup.phone(1635);
        let weak = || (ErrorKind::InvalidInput, PASSWORD_WEAK.to_owned());
        let invalid = || (ErrorKind::InvalidInput, client_codes::INVALID_INPUT.to_owned());
        let unsupported = || (ErrorKind::Unsupported, client_codes::UNSUPPORTED.to_owned());
        harness.network.requests();
        for (phone, secret, refused) in [
            (&alice.phone, None, invalid()),
            (&alice.phone, Some(""), weak()),
            (&alice.phone, Some("eleven char"), weak()),
            (&key_identity.phone, Some(NEXT), invalid()),
            (
                &locked.phone,
                None,
                (
                    ErrorKind::Unavailable,
                    usir_types::secret_store::codes::LOCKED.to_owned(),
                ),
            ),
            (&rotated.phone, None, unsupported()),
            (
                &rotating.phone,
                None,
                (ErrorKind::Unavailable, matrix_codes::KEY_ROTATION_UNDER_WAY.to_owned()),
            ),
            (
                &nobody,
                Some(NEXT),
                (ErrorKind::Unauthorized, client_codes::NO_SESSION.to_owned()),
            ),
        ] {
            let error = phone.identity.start_reset(secret).await.unwrap_err();
            assert_eq!(code(error), refused, "{secret:?}");
            assert_eq!(harness.network.requests(), [""; 0], "{refused:?}");
        }
        harness.set_phone_locked(&locked.phone.identity, false);
        for (before, what) in [
            (&alice, "a regular account"),
            (&key_identity, "a key identity"),
            (&locked, "a locked phone"),
        ] {
            is_as_before(&setup, before, what).await;
        }
    });
}

/// A seed that somebody else has opens the new identity as well, so nothing
/// new comes under it: such a key is replaced instead.
#[test]
fn a_leaked_key_is_not_started_over_with() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = with_everything(&setup, true, 1640).await;
        let phone = &before.phone;
        let elsewhere = setup.on_a_new_phone(phone, 1641).await;
        harness.rotate_key(&setup.server, &elsewhere.identity).await;
        let master_key = phone.master_key().await;
        let chain = elsewhere.chain().await;
        let says = declared(&phone.user_id(), &chain, &master_key, START + 1);
        harness.set_declaration(&phone.user_id(), says);
        phone.identity.check_own_declaration().await.unwrap();
        let standing = phone.identity.standing().await.unwrap();
        assert!(standing.concerns.contains(&Concern::KeyLeaked), "{standing:?}");
        let refused = phone.identity.start_reset(None).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::Unsupported);
        assert!(!is_another(&setup, &before));
    });
}

/// Until the second verification nothing has changed, whether the user turns
/// back, was not verified after all, or starts another one instead.
#[test]
fn nothing_changes_before_the_user_was_verified() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        for (is_key, seed) in [(false, 1650), (true, 1651)] {
            let what = format!("key identity: {is_key}");
            let mut before = with_everything(&setup, is_key, seed).await;
            let user = before.phone.user_id();
            let first = verified(&setup, &before.phone, given(is_key)).await.unwrap();
            for secret in [NEXT, first.pending.uia_session.as_str()] {
                assert!(!format!("{:?}", first.pending).contains(secret), "{what}");
            }
            is_as_before(&setup, &before, &what).await;
            let nobody = ReauthCredential::new("not a credential".to_owned());
            let refused = before.phone.identity.finish_reset(&first.pending, &nobody).await;
            assert_eq!(refused.unwrap_err().code, matrix_codes::REAUTH_REFUSED, "{what}");
            is_as_before(&setup, &before, &what).await;

            let second = verified(&setup, &before.phone, given(is_key)).await.unwrap();
            let refused = before
                .phone
                .identity
                .finish_reset(&first.pending, &first.credential)
                .await;
            let not_started = matrix_codes::CROSS_SIGNING_RESET_NOT_STARTED;
            assert_eq!(refused.unwrap_err().code, not_started, "{what}");
            is_as_before(&setup, &before, &what).await;

            // The app makes its modules anew while the user looks for the code
            // in another app.
            before.phone.identity = restarted(&before.phone.identity);
            let phone = &before.phone;
            phone.identity.set_up().await.unwrap();
            phone
                .identity
                .finish_reset(&second.pending, &second.credential)
                .await
                .unwrap();
            assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready, "{what}");
            has_started_over(&setup, phone, &before, &what).await;

            // Closed while the user looks for the code, it is lost.
            let third = verified(&setup, phone, (!is_key).then_some(OTHER_PASSWORD))
                .await
                .unwrap();
            let shown = setup.server.shown_identity(&user);
            let again = opened_again(&setup, phone).await;
            let refused = again.identity.finish_reset(&third.pending, &third.credential).await;
            assert_eq!(refused.unwrap_err().code, not_started, "{what}");
            assert_eq!(again.identity.set_up().await.unwrap(), SetUp::Ready, "{what}");
            assert_eq!(setup.server.shown_identity(&user), shown, "{what}");
            has_started_over(&setup, &again, &before, &what).await;
        }
    });
}

/// A connection that breaks at any request, whether or not the server still
/// heard of it, leaves the account with the identity from before and all that
/// goes with it, or with the new one. That gets the rest whichever way it
/// goes on.
#[test]
fn it_goes_on_wherever_the_connection_broke() {
    block_on(async {
        for (heard, (is_key, left, then)) in [false, true]
            .into_iter()
            .flat_map(|heard| every_way().map(move |way| (heard, way)))
        {
            let mut new = 0;
            for answered in 0.. {
                let what = format!("key identity: {is_key}, {answered} answered, heard: {heard}, {left:?}, {then:?}");
                let harness = RealIdentityHarness::new();
                let setup = Setup::new(&harness);
                let before = with_everything(&setup, is_key, 1660).await;
                harness.network.break_after(answered, heard);
                let verified = verified(&setup, &before.phone, given(is_key)).await.ok();
                let done = match &verified {
                    Some(reset) => {
                        before
                            .phone
                            .identity
                            .finish_reset(&reset.pending, &reset.credential)
                            .await
                    }
                    None => Ok(()),
                };
                if harness.network.is_whole() {
                    done.unwrap();
                    assert!(answered > 8 && new > 5, "{what}: {new}");
                    break;
                }
                if let Err(error) = done {
                    assert!(error.is_retryable(), "{what}: {error:?}");
                }
                new += usize::from(is_another(&setup, &before));
                goes_on(&setup, before, verified.as_ref(), (left, then), &what).await;
            }
        }
    });
}

/// The same when it is stopped at any moment, with everything that this phone
/// had in memory or without.
#[test]
fn it_goes_on_wherever_it_was_stopped() {
    block_on(async {
        for (is_key, left, then) in every_way() {
            let mut new = 0;
            for turns in 1.. {
                let what = format!("key identity: {is_key}, stopped after {turns} turns, {left:?}, {then:?}");
                let harness = RealIdentityHarness::new();
                let setup = Setup::new(&harness);
                let before = with_everything(&setup, is_key, 1670).await;
                let verified = verified(&setup, &before.phone, given(is_key)).await.unwrap();
                let is_done = {
                    let finishing = before
                        .phone
                        .identity
                        .finish_reset(&verified.pending, &verified.credential);
                    let mut finishing = Box::pin(finishing);
                    let mut is_done = false;
                    for _ in 0..turns {
                        is_done = poll!(&mut finishing).is_ready();
                    }
                    is_done
                };
                if is_done {
                    assert!(turns > 20 && new > 15, "{what}: {new}");
                    break;
                }
                new += usize::from(is_another(&setup, &before));
                goes_on(&setup, before, Some(&verified), (left, then), &what).await;
            }
        }
    });
}

/// The server takes the new identity, and its answer gets lost. The phone
/// still has the keys and goes on with them, also when the app was closed.
#[test]
fn the_answer_to_the_new_identity_gets_lost() {
    block_on(async {
        for (is_key, left, then) in every_way() {
            let what = format!("key identity: {is_key}, {left:?}, {then:?}");
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            let before = with_everything(&setup, is_key, 1680).await;
            let user = before.phone.user_id();
            let verified = verified(&setup, &before.phone, given(is_key)).await.unwrap();
            setup.server.lose_next_identity_answer(&user).unwrap();
            let lost = before
                .phone
                .identity
                .finish_reset(&verified.pending, &verified.credential);
            assert_eq!(lost.await.unwrap_err().kind, ErrorKind::Network, "{what}");
            assert!(is_another(&setup, &before), "{what}");
            let shown = setup.server.shown_identity(&user);
            goes_on(&setup, before, Some(&verified), (left, then), &what).await;
            assert_eq!(setup.server.shown_identity(&user), shown, "{what}");
        }
    });
}

/// The account has yet another identity by then, which somebody else has given
/// it. The phone finds out that it is not its own, and then the user hears of
/// it and can start over once more.
#[test]
fn what_somebody_else_did_meanwhile_is_said() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        for (is_key, seed) in [(false, 1683), (true, 1684)] {
            let what = format!("key identity: {is_key}");
            let before = with_everything(&setup, is_key, seed).await;
            let user = before.phone.user_id();
            let verified = verified(&setup, &before.phone, given(is_key)).await.unwrap();
            setup.server.lose_next_identity_answer(&user).unwrap();
            let lost = before
                .phone
                .identity
                .finish_reset(&verified.pending, &verified.credential);
            lost.await.unwrap_err();
            let another = MasterKey::new("another");
            setup.server.show_identity(&user, &another).unwrap();

            let phone = opened_again(&setup, &before.phone).await;
            assert!(phone.identity.is_half_reset().await.unwrap(), "{what}");
            assert_eq!(phone.identity.standing().await.unwrap().concerns, [], "{what}");
            for _ in 0..2 {
                assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::NotHeld, "{what}");
                assert!(!phone.identity.is_half_reset().await.unwrap(), "{what}");
                let concerns = phone.identity.standing().await.unwrap().concerns;
                assert_eq!(concerns, [Concern::IdentityReplaced], "{what}");
            }
            start_over(&setup, &phone, given(is_key)).await.unwrap();
            assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready, "{what}");
            assert_eq!(phone.identity.standing().await.unwrap().concerns, [], "{what}");
            has_started_over(&setup, &phone, &before, &what).await;
        }
    });
}

/// The server refused the new identity or never heard of it, and the user left
/// it at that. When somebody else gives the account another one later, the user
/// hears of it at once.
#[test]
fn what_the_user_gave_up_hides_nothing_later() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        for (is_key, seed) in [(false, 1685), (true, 1686)] {
            let what = format!("key identity: {is_key}");
            let before = with_everything(&setup, is_key, seed).await;
            let (phone, user) = (&before.phone, before.phone.user_id());
            let verified = verified(&setup, phone, given(is_key)).await.unwrap();
            let refused = ReauthCredential::new("not a credential".to_owned());
            for (credential, is_heard) in [(&refused, true), (&verified.credential, false)] {
                if !is_heard {
                    harness.network.break_after(0, false);
                }
                let given_up = phone.identity.finish_reset(&verified.pending, credential).await;
                given_up.unwrap_err();
                assert!(harness.network.mend(), "{what}");
                assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready, "{what}");
            }
            setup.server.show_identity(&user, &MasterKey::new("another")).unwrap();
            let concerns = phone.identity.standing().await.unwrap().concerns;
            assert_eq!(concerns, [Concern::IdentityReplaced], "{what}");
        }
    });
}

/// A phone that never had the account's identity, and whose user has nothing
/// that brings it back, starts over all the same.
#[test]
fn a_phone_without_the_keys_starts_over() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = with_everything(&setup, false, 1690).await;
        let phone = new_phone(&setup, &before.phone, 1691).await;
        start_over(&setup, &phone, Some(NEXT)).await.unwrap();
        assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready);
        assert!(is_another(&setup, &before));
        assert_eq!(known(&phone).await, has(Recovery::Password));
        // What was in the key backup is lost to it.
        assert!(!reads_message(&phone, &before.messages[0]).await);
        brings_back(&setup, &phone, NEXT, &[], "a regular account").await;
        opens_nothing(&phone, PASSWORD, "a regular account").await;

        // The server has lost the secret storage of a key identity.
        let before = with_everything(&setup, true, 1692).await;
        let user = before.phone.user_id();
        let phone = with_the_words_of(&setup, &before.phone, 1693).await;
        phone.client.sync_once(Duration::ZERO).await.unwrap();
        setup
            .server
            .set_account_data(&user, "m.secret_storage.default_key", None)
            .unwrap();
        setup
            .server
            .set_account_data(&user, "m.cross_signing.master", None)
            .unwrap();
        assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::NotHeld);
        start_over(&setup, &phone, None).await.unwrap();
        assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready);
        assert!(is_another(&setup, &before));
        comes_back(&setup, &phone, 1694, "a key identity").await;
    });
}

/// The keys of all messages go along, also of those that this phone has not
/// fetched from the old key backup yet.
#[test]
fn the_keys_of_messages_go_along() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = with_everything(&setup, false, 1700).await;
        let phone = new_phone(&setup, &before.phone, 1701).await;
        let secret = typed(PASSWORD, &phone);
        phone.client.recover(&secret).await.unwrap();
        assert!(!reads_message(&phone, &before.messages[0]).await);
        // Without them it does not begin.
        harness.network.fill_at("restore_room_keys_from_backup");
        let refused = verified(&setup, &phone, Some(NEXT)).await.err();
        assert_eq!(
            refused.map(|error| error.code).as_deref(),
            Some(archive_codes::STORAGE_FULL)
        );
        for answered in 0..20 {
            harness.network.requests();
            harness.network.break_after(answered, false);
            let started = verified(&setup, &phone, Some(NEXT)).await;
            if harness.network.requests().last() == Some(&"restore_room_keys_from_backup") {
                assert!(started.is_err_and(|error| error.is_retryable()));
                harness.network.break_after(usize::MAX, false);
                start_over(&setup, &phone, Some(NEXT)).await.unwrap();
                assert!(reads_message(&phone, &before.messages[0]).await);
                has_started_over(&setup, &phone, &before, "with the messages").await;
                return;
            }
        }
        panic!("the key backup was not asked");
    });
}

/// The seed of a key identity opens the key backup, whatever the phone has
/// taken from there so far. So nothing is lost when the user starts over on a
/// new phone, wherever its first set-up stopped.
#[test]
fn the_seed_brings_the_messages_along() {
    block_on(async {
        for answered in 0.. {
            let what = format!("{answered} answered");
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            let before = with_everything(&setup, true, 1702).await;
            let phone = with_the_words_of(&setup, &before.phone, 1703).await;
            phone.client.sync_once(Duration::ZERO).await.unwrap();
            harness.network.break_after(answered, false);
            let _ = phone.identity.set_up().await;
            let has_stopped = harness.network.mend();
            start_over(&setup, &phone, None).await.expect(&what);
            assert!(reads_message(&phone, &before.messages[0]).await, "{what}");
            assert_eq!(phone.identity.set_up().await.expect(&what), SetUp::Ready, "{what}");
            has_started_over(&setup, &phone, &before, &what).await;
            if !has_stopped {
                assert!(answered > 5, "{what}");
                break;
            }
        }
    });
}

/// It does not begin without them while they may still come: this phone has
/// not synced yet and knows no rooms, or it has no space for them, or the
/// connection breaks.
#[test]
fn it_does_not_begin_without_the_messages() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = with_everything(&setup, true, 1704).await;
        let phone = with_the_words_of(&setup, &before.phone, 1705).await;
        let refused = phone.identity.start_reset(None).await.unwrap_err();
        assert_eq!(refused.code, matrix_codes::NOT_SYNCED);
        phone.client.sync_once(Duration::ZERO).await.unwrap();
        harness.network.fill_at("restore_room_keys_with");
        let full = phone.identity.start_reset(None).await.unwrap_err();
        assert_eq!(full.code, archive_codes::STORAGE_FULL);
        harness.network.break_at("restore_room_keys_with", false);
        let broke = phone.identity.start_reset(None).await.unwrap_err();
        assert_eq!(broke.kind, ErrorKind::Network);
        assert_eq!(harness.network.requests().last(), Some(&"restore_room_keys_with"));
        assert!(!phone.identity.is_half_reset().await.unwrap());
        start_over(&setup, &phone, None).await.unwrap();
        assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready);
        has_started_over(&setup, &phone, &before, "in the end").await;
    });
}

/// The phone is lost while it starts over, at whatever it was changing on the
/// server. The words bring the account to the next one with every message:
/// that does what is left, or the user starts over once more when nobody has
/// the private keys of the new identity. It puts all room keys into another
/// key backup for that, and does so once.
#[test]
fn a_phone_that_is_lost_meanwhile_takes_no_messages_along() {
    block_on(async {
        let (mut lost, mut made) = (0, 0);
        for changes in 0.. {
            let what = format!("after {changes} changes");
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            let before = with_everything(&setup, true, 1706).await;
            let (old, user) = (&before.phone, before.phone.user_id());
            let verified = verified(&setup, old, None).await.unwrap();
            setup.server.break_after_writes(&user, Some(changes)).unwrap();
            let finishing = old.identity.finish_reset(&verified.pending, &verified.credential);
            let finished = finishing.await;
            if setup.server.break_after_writes(&user, None).unwrap() {
                finished.unwrap();
                assert!(changes > 8, "{what}");
                break;
            }
            assert_eq!(finished.unwrap_err().kind, ErrorKind::Network, "{what}");

            let number = |phone: &Real<'_>| backup(&setup, phone).parse::<u64>().unwrap();
            let last = number(old);
            let next = with_the_words_of(&setup, old, 1707).await;
            next.client.sync_once(Duration::ZERO).await.unwrap();
            if next.identity.set_up().await.expect(&what) == SetUp::NotHeld {
                lost += 1;
                start_over(&setup, &next, None).await.expect(&what);
                assert_eq!(next.identity.set_up().await.expect(&what), SetUp::Ready, "{what}");
            }
            assert!(number(&next) <= last + 1, "{what}: {last}, {}", number(&next));
            made += number(&next) - last;
            assert!(reads_message(&next, &before.messages[0]).await, "{what}");
            has_started_over(&setup, &next, &before, &what).await;
        }
        assert!(lost > 0, "the private keys were always there");
        assert!(made > lost, "the key backup was always there");
    });
}

/// Making a key from a password is slow by design, and the user waits for
/// it: it happens once to look whether the new password opens the old
/// identity, and once for the new one.
#[test]
fn the_new_password_is_seldom_made_into_a_key() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = with_everything(&setup, false, 1735).await;
        let derived = setup.server.derivations();
        let verified = verified(&setup, &before.phone, given(false)).await.unwrap();
        assert_eq!(setup.server.derivations() - derived, 1);
        let finishing = before
            .phone
            .identity
            .finish_reset(&verified.pending, &verified.credential);
        finishing.await.unwrap();
        assert_eq!(setup.server.derivations() - derived, 2);
        has_started_over(&setup, &before.phone, &before, "with the key").await;
    });
}

/// Another app of the user may remove the key that this phone has just made.
/// The password opens the one that comes in its place, too.
#[test]
fn the_password_opens_a_key_that_is_made_in_the_end() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = with_everything(&setup, false, 1736).await;
        let phone = &before.phone;
        let verified = verified(&setup, phone, given(false)).await.unwrap();
        // Who gets the new record key is what it asks before the last step.
        harness.network.slow_down("devices");
        let removing = async {
            harness.network.slow_request().await;
            let made = phone.client.default_recovery_key_id().await.unwrap().unwrap();
            let description = format!("m.secret_storage.key.{made}");
            let removed = setup
                .server
                .set_account_data(&phone.user_id(), &description, Some(json!({})));
            removed.unwrap();
            made
        };
        let finishing = phone.identity.finish_reset(&verified.pending, &verified.credential);
        let (finished, made) = join(finishing, removing).await;
        finished.unwrap();
        assert_ne!(phone.client.default_recovery_key_id().await.unwrap(), Some(made));
        let new = new_phone(&setup, phone, 1737).await;
        let recovered = new.client.recover(&typed(NEXT, &new)).await.unwrap();
        assert_eq!(recovered, RecoveryOutcome::Complete);
    });
}

/// The user can start over as often as they like. An identity that the
/// account gets first needs no second verification.
#[test]
fn one_after_another() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let client = setup.server.logged_in_client(&regular("carol")).await;
        let carol = setup.phone_of(client, 1710);
        carol.client.sync_once(Duration::ZERO).await.unwrap();
        let started = carol.identity.start_reset(Some(PASSWORD)).await.unwrap();
        assert_eq!(started, ResetStarted::Done);
        assert_eq!(carol.identity.set_up().await.unwrap(), SetUp::Ready);
        brings_back(&setup, &carol, PASSWORD, &[], "the first").await;

        let message = write_message(&carol).await;
        let each = [PASSWORD, NEXT, OTHER_PASSWORD, "the last one that Carol takes"];
        for (before, secret) in each.iter().enumerate().skip(1) {
            let shown = setup.server.shown_identity(&carol.user_id());
            for secret in &each[..before] {
                let refused = carol.identity.start_reset(Some(secret)).await.unwrap_err();
                assert_eq!(code(refused), reused(), "{secret}");
            }
            start_over(&setup, &carol, Some(secret)).await.unwrap();
            assert_ne!(setup.server.shown_identity(&carol.user_id()), shown);
            assert_eq!(carol.identity.set_up().await.unwrap(), SetUp::Ready);
            brings_back(&setup, &carol, secret, &[&message], secret).await;
            for before in &each[..before] {
                opens_nothing(&carol, before, secret).await;
            }
        }
    });
}

/// What the user writes while the old key backup is still the current one has
/// its key there. The next message has another one, also in the same room.
#[test]
fn messages_get_new_keys_with_the_new_backup() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        for (is_key, seed) in [(false, 1720), (true, 1721)] {
            let what = format!("key identity: {is_key}");
            let before = with_everything(&setup, is_key, seed).await;
            let phone = &before.phone;
            let verified = verified(&setup, phone, given(is_key)).await.unwrap();
            harness.network.slow_down("store_cross_signing_keys");
            let writing = async {
                harness.network.slow_request().await;
                write_another(phone, &before.messages[0].0).await
            };
            let finishing = phone.identity.finish_reset(&verified.pending, &verified.credential);
            let (finished, (room, meanwhile)) = join(finishing, writing).await;
            finished.unwrap();
            // At once: a login of another phone ends the session as well.
            let (_, afterwards) = write_another(phone, &room).await;
            for (version, message, expected) in [
                (&before.backup, &meanwhile, true),
                (&before.backup, &afterwards, false),
                (&backup(&setup, phone), &afterwards, true),
            ] {
                let is_there = setup.server.is_backed_up(&phone.user_id(), version, &room, message);
                assert_eq!(is_there.unwrap(), expected, "{what}: {message:?} in {version}");
            }
            assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready, "{what}");
            has_started_over(&setup, phone, &before, &what).await;
        }
    });
}

/// The phone goes on with the key backup that it has made: other phones may
/// have the key of that one by then. Unless another app of the user has
/// started one since, which this phone does not put its room keys in.
#[test]
fn the_new_key_backup_is_made_once() {
    block_on(async {
        for (is_key, has_another) in [(false, false), (false, true), (true, false), (true, true)] {
            let what = format!("key identity: {is_key}, another app has started one: {has_another}");
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            let before = with_everything(&setup, is_key, 1730).await;
            let phone = &before.phone;
            let verified = verified(&setup, phone, given(is_key)).await.unwrap();
            breaks_after(&harness, phone, &verified, "reset_key_backup").await;
            let made = backup(&setup, phone);
            assert_ne!(made, before.backup, "{what}");
            if has_another {
                setup.server.add_key_backup(&phone.user_id()).unwrap();
            }
            assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready, "{what}");
            has_started_over(&setup, phone, &before, &what).await;
            assert_eq!(backup(&setup, phone) == made, !has_another, "{what}");
        }
    });
}

/// The app was away, finished the reset without what the user had given for
/// it, and they have set something else since. The page that still waits does
/// not undo that.
#[test]
fn a_late_answer_changes_nothing() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let mut before = with_everything(&setup, false, 1740).await;
        let verified = verified(&setup, &before.phone, Some(NEXT)).await.unwrap();
        breaks_after(&harness, &before.phone, &verified, "finish_cross_signing_reset").await;
        before.phone.identity = restarted(&before.phone.identity);
        let phone = &before.phone;
        assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready);
        phone.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
        let shown = setup.server.shown_identity(&phone.user_id());
        let finishing = phone.identity.finish_reset(&verified.pending, &verified.credential);
        finishing.await.unwrap();
        assert_eq!(setup.server.shown_identity(&phone.user_id()), shown);
        brings_back(
            &setup,
            phone,
            OTHER_PASSWORD,
            &[&before.messages[0]],
            "what was set last",
        )
        .await;
        opens_nothing(phone, NEXT, "what was given before").await;
    });
}

/// It broke off once the server had taken the new identity, and the user went
/// on with another phone, which got that from the old one. The next phone does
/// the rest: whoever has what was good before gets nothing of what is new. The
/// user of a regular account hears at once that nothing recovers it, unless
/// all was done.
#[test]
fn the_next_phone_finishes_it() {
    block_on(async {
        let mut missing = 0;
        for (is_key, way) in BOTH_WAYS.into_iter().flat_map(|way| [(false, way), (true, way)]) {
            let mut times = 0;
            for (heard, answered) in (0..60).map(|n| (n % 2 == 1, n / 2)) {
                let what = format!("a key identity: {is_key}, {way:?}, {answered} answered, heard: {heard}");
                let harness = RealIdentityHarness::new();
                let setup = Setup::new(&harness);
                let before = with_everything(&setup, is_key, 1760).await;
                let old = &before.phone;
                let verified = verified(&setup, old, given(is_key)).await.unwrap();
                harness.network.break_after(answered, heard);
                let finished = old.identity.finish_reset(&verified.pending, &verified.credential).await;
                if !harness.network.mend() {
                    finished.unwrap();
                    break;
                }
                let held = old.identity.crypto.held_master_key().await.unwrap();
                let is_new = held.is_some_and(|held| held != before.master_key);
                if !is_new || !old.identity.is_half_reset().await.unwrap() {
                    continue;
                }
                let next = next_phone(&setup, old, way, 1761, &what).await;
                times += 1;
                if is_key {
                    has_started_over(&setup, &next, &before, &what).await;
                    continue;
                }
                next.identity.look_at_recovery().await.expect(&what);
                match known(&next).await.expect(&what).has {
                    Recovery::Missing => {
                        missing += 1;
                        asks_again(&setup, &next, &before, &what).await;
                    }
                    _ => has_started_over(&setup, &next, &before, &what).await,
                }
            }
            assert!(times > 10, "{is_key}, {way:?}: {times}");
        }
        assert!(missing > 20, "{missing}");
    });
}

/// That breaks off on the next phone as well. This knows from its first step
/// on that it is in the middle of it, and goes on where it stopped.
#[test]
fn the_next_phone_can_break_off_as_well() {
    block_on(async {
        for is_key in [false, true] {
            let mut times = 0;
            for (heard, answered) in (0..60).map(|n| (n % 2 == 1, n / 2)) {
                let what = format!("a key identity: {is_key}, {answered} answered, heard: {heard}");
                let harness = RealIdentityHarness::new();
                let setup = Setup::new(&harness);
                let before = with_everything(&setup, is_key, 1780).await;
                let next = with_a_left_reset(&setup, &before, Way::Backup, 1781).await;
                let user = next.user_id();
                let default = default_key(&setup, &user);

                harness.network.requests();
                harness.network.break_after(answered, heard);
                let set_up = next.identity.set_up().await;
                let has_broken = harness.network.mend();
                let requests = harness.network.requests();
                let looks = |request| requests.iter().filter(|asked| **asked == request).count();
                assert!(looks("restore_room_keys_from_backup") <= 1, "{what}: {requests:?}");
                if !has_broken {
                    assert_eq!(set_up, Ok(SetUp::Ready));
                    assert_eq!(looks("reset_key_backup"), 1, "{requests:?}");
                    break;
                }
                times += 1;
                let has_begun = default_key(&setup, &user) != default;
                let noted = next.client.recovery_note().await.unwrap().expect(&what).master_key;
                if has_begun && noted == before.master_key {
                    assert!(next.identity.is_half_reset().await.unwrap(), "{what}");
                }
                assert_eq!(next.identity.set_up().await.expect(&what), SetUp::Ready, "{what}");
                match is_key {
                    true => has_started_over(&setup, &next, &before, &what).await,
                    false => asks_again(&setup, &next, &before, &what).await,
                }
            }
            assert!(times > 10, "{is_key}: {times}");
        }
    });
}

/// The user may set something there before the phone has looked whether there
/// is anything to finish. Then that brings back all that is new.
#[test]
fn what_is_set_on_the_next_phone_finishes_it() {
    block_on(async {
        for way in BOTH_WAYS {
            let what = format!("{way:?}");
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            let before = with_everything(&setup, false, 1785).await;
            let next = with_a_left_reset(&setup, &before, way, 1786).await;
            next.identity.set_recovery(NEXT).await.expect(&what);
            has_started_over(&setup, &next, &before, &what).await;
        }
    });
}

/// The account gets yet another identity while the next phone looks whether
/// there is anything to finish, and the phone has not heard of that. It leaves
/// alone what goes with the other one.
#[test]
fn the_next_phone_finishes_nothing_for_an_identity_that_is_gone() {
    block_on(async {
        for (is_key, sets) in [(false, false), (false, true), (true, false)] {
            let what = format!("a key identity: {is_key}, the user sets something: {sets}");
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            let before = with_everything(&setup, is_key, 1790).await;
            let next = with_a_left_reset(&setup, &before, Way::Backup, 1791).await;
            let user = next.user_id();
            let there = || {
                let kinds = [DEFAULT_KEY, RECOVERY_NOTE_EVENT_TYPE];
                let kept = kinds.map(|kind| setup.server.account_data(&user, kind));
                (kept, backup(&setup, &next))
            };
            let earlier = there();
            let held = next.master_key().await;
            harness.network.slow_down("recovery_note");
            let changes = async {
                harness.network.slow_request().await;
                let another = MasterKey::new("yet another");
                setup.server.show_identity(&user, &another).unwrap();
                harness.network.has_not_heard(held);
            };
            if sets {
                let (set, ()) = join(next.identity.set_recovery(NEXT), changes).await;
                let not_held = (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_HELD.to_owned());
                assert_eq!(code(set.unwrap_err()), not_held, "{what}");
            } else {
                let (set_up, ()) = join(next.identity.set_up(), changes).await;
                set_up.expect(&what);
                assert_eq!(next.identity.set_up().await.expect(&what), SetUp::NotHeld, "{what}");
            }
            assert_eq!(there(), earlier, "{what}");
        }
    });
}

/// A phone with nothing but the login does not ask for what brings back an
/// identity that the account has no more.
#[test]
fn nothing_is_asked_for_that_opens_another_identity() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = with_everything(&setup, false, 1770).await;
        let verified = verified(&setup, &before.phone, Some(NEXT)).await.unwrap();
        breaks_after(&harness, &before.phone, &verified, "finish_cross_signing_reset").await;
        harness.network.mend();
        let new = new_phone(&setup, &before.phone, 1771).await;
        new.identity.look_at_recovery().await.unwrap();
        assert_eq!(known(&new).await, has(Recovery::Missing));
        let refused = new.identity.restore_keys(Some(PASSWORD)).await.unwrap_err();
        assert_eq!(refused.code, matrix_codes::CROSS_SIGNING_MISMATCH);

        // The old phone goes on, and the user has what they gave for it.
        assert_eq!(before.phone.identity.set_up().await.unwrap(), SetUp::Ready);
        new.identity.look_at_recovery().await.unwrap();
        assert_eq!(known(&new).await, has(Recovery::Password));
        let restored = new.identity.restore_keys(Some(NEXT)).await.unwrap();
        assert_eq!(restored, RecoveryOutcome::Complete);
    });
}

/// Only the login that started over goes on with it. The user logs in again on
/// the same phone, and what they gave brings back the new identity: it stays
/// what does.
#[test]
fn the_next_login_does_not_go_on_with_it() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = with_everything(&setup, false, 1750).await;
        let user = before.phone.user_id();
        let verified = verified(&setup, &before.phone, Some(NEXT)).await.unwrap();
        breaks_after(&harness, &before.phone, &verified, "store_cross_signing_keys").await;
        let client = setup.server.logged_in_client(user.localpart().unwrap()).await;
        client.sync_once(Duration::ZERO).await.unwrap();
        let phone = on_the_same_phone(&setup, &before.phone, client);
        assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::NotHeld);
        let default_key = || setup.server.account_data(&user, "m.secret_storage.default_key");
        let given = default_key();
        let restored = phone.identity.restore_keys(Some(NEXT)).await.unwrap();
        assert_eq!(restored, RecoveryOutcome::WithoutKeyBackup);
        assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready);
        assert_eq!(default_key(), given);
        assert!(is_another(&setup, &before));
        brings_back(&setup, &phone, NEXT, &[], "what they gave").await;
        opens_nothing(&phone, PASSWORD, "what they had before").await;
        let (room, message) = write_message(&phone).await;
        let is_there = setup.server.is_backed_up(&user, &before.backup, &room, &message);
        assert!(!is_there.unwrap(), "in the old key backup");
    });
}
