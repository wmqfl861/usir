// SPDX-License-Identifier: AGPL-3.0-only

//! Phones that log in to a fake server, are closed and opened again, lose
//! their data or their network, and take accounts over from each other.

use std::fs;
use std::time::Duration;

use futures::future::join;
use serde_json::{Value, json};
use usir_testkit::matrix::FakeDevices;
use usir_types::error::codes as error_codes;
use usir_types::error_codes::USIR_AUTH_TAKEOVER_NOT_FOUND;
use usir_types::secret_store::codes::LOCKED;
use usir_types::server_api::Standing;
use usir_types::{ErrorKind, SecretAccess, SecretBytes};

use super::*;
use crate::SystemClock;
use crate::login::codes;
use crate::test_phone::{
    ALICE, BOB, KEY, KEY_NAME, NOTE, Phone, Then, World, by_mail, devices_of, eventually, has_note, in_time,
    key_identity, list, no_credential, stands, take_note,
};

/// The server's word that the login of `account` is over.
async fn refusal(account: &Account) -> (DeviceId, UsirError) {
    let login = account.state().login.unwrap();
    let refusal = login.server.takeover().await.unwrap_err();
    assert!(refusal.is_login_over());
    (login.device_id, refusal)
}

/// A phone whose user has logged in as Alice and has messages.
async fn alices_phone(world: &World) -> (Phone, Account) {
    let phone = Phone::new(world);
    let account = phone.open().await;
    world.log_in(&account, ALICE).await.unwrap();
    take_note(&account).await;
    (phone, account)
}

#[tokio::test]
async fn a_new_phone_logs_in_and_stays_logged_in() {
    let world = World::new();
    let phone = Phone::new(&world);
    let account = phone.open().await;
    assert_eq!(stands(&account), (Phase::SignedOut, None));
    assert_eq!(account.login_identity().await.unwrap(), None);
    // Looking at an empty phone leaves it empty.
    assert!(list(phone.dir.path()).is_empty());

    let granted = world.grant(ALICE).await;
    account
        .enter(&world.address(), &granted, &by_mail(ALICE))
        .await
        .unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    let state = account.state();
    let known = Known {
        server: world.address(),
        user_id: granted.user_id.clone(),
    };
    assert_eq!(state.account, Some(known.clone()));
    let login = state.login.unwrap();
    assert_eq!(login.device_id, granted.device_id);
    assert_eq!(devices_of(&login).await, std::slice::from_ref(&granted.device_id));
    assert_eq!(login.server.takeover().await.unwrap(), None);
    take_note(&account).await;
    drop(login);
    drop(state.archive);
    phone.close(account).await;

    // Without a network.
    world.server.set_reachable(false);
    let account = phone.open().await;
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    world.server.set_reachable(true);
    assert_eq!(account.state().account, Some(known));
    assert_eq!(account.login_identity().await.unwrap(), Some(by_mail(ALICE)));
    assert!(has_note(&account).await);
    assert_eq!(devices_of(&account.state().login.unwrap()).await, [granted.device_id]);
    assert_eq!(phone.places(), (1, 1, 2));

    // One account at a time, and one login.
    for email in [ALICE, BOB] {
        let refused = world.log_in(&account, email).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::InvalidInput);
    }
    assert_eq!(phone.places(), (1, 1, 2));
}

#[tokio::test]
async fn what_the_phone_is_logged_in_with_is_found_beside_the_app() {
    let world = World::new();
    let phone = Phone::new(&world);
    let secrets: Arc<dyn SecretStore> = phone.edge.clone();
    let kept = async || kept_login(phone.dir.path(), &secrets).await.unwrap();
    assert!(kept().await.is_none());
    let account = phone.open().await;
    assert!(kept().await.is_none());

    world.log_in(&account, ALICE).await.unwrap();
    let found = kept().await.unwrap();
    let state = account.state();
    assert_eq!(Some(found.account), state.account);
    let login = state.login.unwrap();
    assert_eq!(found.session.device_id, login.device_id);
    assert_eq!(found.store_dir, phone.place("matrix").0);
    // The same stores open with it, and the server knows the token.
    let url = world.address().url;
    let device = Devices::open(&*phone.edge, &url, &found.store_dir, &found.store_key).await;
    let device = device.unwrap();
    device.matrix.restore_session(found.session).await.unwrap();
    assert_eq!(device.matrix.logged_in_devices().await.unwrap().len(), 1);
    // And the archive that the app has open.
    take_note(&account).await;
    let archive = SqlArchive::open_to_read(&found.archive, &*phone.edge).await.unwrap();
    let app = account.state().archive.unwrap();
    assert_eq!(
        archive.unwrap().setting(NOTE).await.unwrap(),
        app.setting(NOTE).await.unwrap()
    );

    // A phone that is taking the account over is logged in as well.
    let new_phone = Phone::new(&world);
    let new_account = new_phone.open().await;
    world.log_in(&new_account, ALICE).await.unwrap();
    assert_eq!(stands(&new_account).0, Phase::TakeoverPending);
    let new_secrets: Arc<dyn SecretStore> = new_phone.edge.clone();
    let found = kept_login(new_phone.dir.path(), &new_secrets).await.unwrap();
    assert!(found.is_some());

    account.log_out(true).await.unwrap();
    assert!(kept().await.is_none());
    // Until the server has taken note, the account is written once more.
    eventually(|| phone.written()["devices"] == json!([])).await;
    fs::write(phone.file(), "{").unwrap();
    assert!(kept_login(phone.dir.path(), &secrets).await.is_err());
}

#[tokio::test]
async fn logging_out_keeps_the_messages_or_nothing() {
    let world = World::new();
    let (phone, account) = alices_phone(&world).await;
    account.log_out(true).await.unwrap();
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LoggedOut)));
    assert!(has_note(&account).await);
    assert_eq!(account.login_identity().await.unwrap(), Some(by_mail(ALICE)));
    // Of the device nothing is left, here or on the server.
    assert_eq!(phone.places(), (1, 0, 1));
    eventually(|| phone.written()["devices"] == json!([])).await;
    assert!(!world.grant(ALICE).await.takeover_required);
    phone.close(account).await;

    let account = phone.open().await;
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LoggedOut)));
    account.log_out(true).await.unwrap();
    assert!(has_note(&account).await);
    account.log_out(false).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedOut, None));
    assert_eq!(account.state().account, None);
    assert_eq!(phone.places(), (0, 0, 0));
    let nothing = json!({ "v": 1, "account": null, "ended": null, "devices": [], "forget_key": null });
    assert_eq!(phone.written(), nothing);

    // From a login everything goes at once, and it goes without the server.
    world.log_in(&account, ALICE).await.unwrap();
    world.server.set_reachable(false);
    account.log_out(false).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedOut, None));
    assert_eq!(phone.places(), (0, 0, 0));
    phone.close(account).await;
    world.server.set_reachable(true);

    // The server still counts on that login. It is no other phone.
    let account = phone.open().await;
    let granted = world.grant(ALICE).await;
    assert!(granted.takeover_required);
    account
        .enter(&world.address(), &granted, &by_mail(ALICE))
        .await
        .unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert_eq!(devices_of(&account.state().login.unwrap()).await, [granted.device_id]);
}

/// The app is shown anew in a process where the one before it has not ended
/// yet.
#[tokio::test]
async fn an_app_that_opens_waits_for_the_one_before_it() {
    let world = World::new();
    let (phone, before) = alices_phone(&world).await;
    let (opened, ()) = join(phone.try_open(), async {
        eventually(|| world.clock.pending_sleeps() == 1).await;
        phone.close(before).await;
        world.clock.advance_to_next();
    })
    .await;
    let account = opened.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(has_note(&account).await);

    // Not for ever, and the one that is open goes on.
    let started = world.clock.now();
    let (opened, ()) = join(phone.try_open(), async {
        while world.clock.now().saturating_duration_since(started) < Duration::from_secs(10) {
            eventually(|| world.clock.pending_sleeps() == 1).await;
            world.clock.advance_to_next();
        }
    })
    .await;
    let busy = opened.err().unwrap();
    assert_eq!(
        (busy.kind, busy.code.as_str()),
        (ErrorKind::Unavailable, archive_codes::BUSY)
    );
    assert!(has_note(&account).await);
    take_note(&account).await;
}

/// The same while somebody logs in there for the first time, when nothing
/// names yet what that login has made.
#[tokio::test]
async fn an_app_that_opens_waits_for_a_login() {
    let world = World::new();
    let phone = Phone::new(&world);
    let before = phone.open().await;
    let ended = before.when_ended();
    let go_on = Arc::new(Notify::new());
    let until = Arc::clone(&go_on);
    phone.set_hook(move |step| match step {
        "have opened the stores" => Then::Wait(Arc::clone(&until)),
        _ => Then::GoOn,
    });
    let login = tokio::spawn({
        let world = world.clone();
        async move { world.log_in(&before, ALICE).await }
    });
    eventually(|| phone.places() == (0, 1, 0)).await;
    let (opened, ()) = join(phone.try_open(), async {
        eventually(|| world.clock.pending_sleeps() == 1).await;
        phone.drop_hook();
        go_on.notify_one();
        login.await.unwrap().unwrap();
        eventually(ended).await;
        world.clock.advance_to_next();
    })
    .await;
    let account = opened.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    take_note(&account).await;
}

/// Somebody who still has it finds nothing any more, and changes nothing for the
/// app that is open instead.
#[tokio::test]
async fn it_closes_for_everybody_who_has_it() {
    let world = World::new();
    let (phone, before) = alices_phone(&world).await;
    let (has, written) = (before.state(), phone.written());
    in_time(&world, before.close()).await;
    let account = phone.open().await;
    assert_eq!(stands(&account), (Phase::SignedIn, None));

    let state = before.state();
    assert_eq!((state.phase, state.account), (Phase::SignedIn, has.account));
    assert!(state.login.is_none() && state.archive.is_none());
    let device = has.login.as_ref().unwrap().device_id.clone();
    let over = UsirError::from_answer(
        "a test",
        401,
        json!({ "errcode": "M_UNKNOWN_TOKEN" }).as_object().unwrap(),
    );
    assert!(over.is_login_over());
    before.refused(&device, &over).await;
    before.set_new_phone(&device, None).await;
    before.set_standing(&device, suspended(suspension(&world))).await;
    let user = before.state().account.unwrap().user_id;
    for refused in [
        before.log_out(false).await,
        before.delete(&no_credential(), false).await,
        before.deleted_at_server(&user).await,
        before.was_deleted(false).await.map(drop),
        before.waiting_key().await.map(drop),
        before.discard_key().await,
        world.log_in(&before, ALICE).await,
        has.archive.unwrap().commit(Vec::new()).await.map(drop),
    ] {
        assert_eq!(refused.unwrap_err().code, error_codes::CLOSED);
    }
    assert_eq!(phone.written(), written);
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(has_note(&account).await);
    take_note(&account).await;
}

/// A login that has begun gets in, and the next app has it.
#[tokio::test]
async fn it_closes_after_what_has_begun() {
    let world = World::new();
    let phone = Phone::new(&world);
    let account = phone.open().await;
    let go_on = Arc::new(Notify::new());
    let until = Arc::clone(&go_on);
    phone.set_hook(move |step| match step {
        "have opened the stores" => Then::Wait(Arc::clone(&until)),
        _ => Then::GoOn,
    });
    let logs_in = async {
        let login = world.log_in(&account, ALICE).await;
        login.unwrap();
    };
    let closes = async {
        eventually(|| phone.places() == (0, 1, 0)).await;
        let mut closes = Box::pin(account.close());
        tokio::select! {
            () = &mut closes => panic!("it does not wait for the login"),
            () = eventually(|| world.clock.pending_sleeps() == 1) => {}
        }
        phone.drop_hook();
        go_on.notify_one();
        in_time(&world, closes).await;
    };
    join(logs_in, closes).await;
    let account = phone.open().await;
    assert_eq!(stands(&account), (Phase::SignedIn, None));
}

/// The next app would have to wait for that as well.
#[tokio::test]
async fn it_does_not_wait_long_for_a_server_when_it_closes() {
    let world = World::new();
    let phone = Phone::new(&world);
    let account = phone.open().await;
    world.server.set_slow_to_log_in(true);
    let granted = world.grant(ALICE).await;
    let (address, identity) = (world.address(), by_mail(ALICE));
    let closes = async {
        eventually(|| phone.places() == (1, 1, 1)).await;
        let began = world.clock.now();
        in_time(&world, account.close()).await;
        world.clock.now().saturating_duration_since(began)
    };
    let (login, took) = join(account.enter(&address, &granted, &identity), closes).await;
    assert_eq!(login.unwrap_err().kind, ErrorKind::Network);
    assert_eq!(took, Duration::from_secs(5));
    assert_eq!(phone.places(), (0, 0, 0));
    let account = phone.open().await;
    assert_eq!(stands(&account), (Phase::SignedOut, None));

    // The server may have deleted the account by then.
    world.server.set_slow_to_log_in(false);
    world.log_in(&account, ALICE).await.unwrap();
    take_note(&account).await;
    world.server.set_slow_to_delete(true);
    let closes = async {
        eventually(|| !phone.written()["account"]["device"]["deletion"].is_null()).await;
        in_time(&world, account.close()).await;
    };
    let (deleted, ()) = join(account.delete(&no_credential(), false), closes).await;
    assert_eq!(deleted.unwrap_err().kind, ErrorKind::Network);
    assert!(!phone.written()["account"]["device"]["deletion"].is_null());
    let account = phone.open().await;
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(has_note(&account).await);
}

#[tokio::test]
async fn the_account_moves_from_phone_to_phone() {
    let world = World::new();
    let (old, on_old) = alices_phone(&world).await;
    let new = Phone::new(&world);
    let on_new = new.open().await;
    world.log_in(&on_new, ALICE).await.unwrap();
    assert_eq!(stands(&on_new), (Phase::TakeoverPending, None));
    let new_device = on_new.state().login.unwrap().device_id;
    // Until that is completed both are there.
    let seen = on_old.state().login.unwrap().server.takeover().await.unwrap().unwrap();
    assert_eq!(seen.new_device, new_device);
    assert_eq!(on_old.complete_takeover().await, Ok(()));
    take_note(&on_new).await;

    on_new.complete_takeover().await.unwrap();
    assert_eq!(stands(&on_new), (Phase::SignedIn, None));
    on_new.complete_takeover().await.unwrap();
    assert_eq!(devices_of(&on_new.state().login.unwrap()).await, [new_device]);
    assert_eq!(new.written()["account"]["device"]["takeover"], Value::Null);
    new.close(on_new).await;
    let on_new = new.open().await;
    assert_eq!(stands(&on_new), (Phase::SignedIn, None));

    // The old one hears of it with its next request.
    let (device, refused) = refusal(&on_old).await;
    on_old.refused(&DeviceId::new("ANOTHER"), &refused).await;
    on_old.refused(&device, &UsirError::network("no answer")).await;
    assert_eq!(stands(&on_old), (Phase::SignedIn, None));
    on_old.refused(&device, &refused).await;
    assert_eq!(stands(&on_old), (Phase::ReadOnly, Some(Reason::DeviceGone)));
    assert!(has_note(&on_old).await);
    let nothing_to_complete = on_old.complete_takeover().await.unwrap_err();
    assert_eq!(nothing_to_complete.code, USIR_AUTH_TAKEOVER_NOT_FOUND);
    old.close(on_old).await;
    let on_old = old.open().await;
    assert_eq!(stands(&on_old), (Phase::ReadOnly, Some(Reason::DeviceGone)));
    // Its keys stay with the messages.
    assert_eq!(old.places(), (1, 1, 2));

    // And back again. The messages are there from the start.
    world.log_in(&on_old, ALICE).await.unwrap();
    assert_eq!(stands(&on_old), (Phase::TakeoverPending, None));
    assert!(has_note(&on_old).await);
    on_old.complete_takeover().await.unwrap();
    assert_eq!(stands(&on_old), (Phase::SignedIn, None));
    eventually(|| old.places() == (1, 1, 2)).await;
}

/// Waits until the phones that are taking an account over have said so, and
/// wait for the next time.
async fn all_wait(world: &World, phones: usize) {
    eventually(|| world.clock.pending_sleeps() == phones).await;
}

#[tokio::test]
async fn a_takeover_holds_while_the_app_is_open() {
    let world = World::new();
    let (_old, on_old) = alices_phone(&world).await;
    let still_at_it = async || {
        let server = on_old.state().login.unwrap().server;
        server.takeover().await.unwrap()
    };
    let new = Phone::new(&world);
    let on_new = new.open().await;
    world.log_in(&on_new, ALICE).await.unwrap();
    // Far longer than the server waits for a word.
    for _ in 0..12 {
        all_wait(&world, 1).await;
        world.clock.advance(Duration::from_secs(150));
    }
    all_wait(&world, 1).await;
    assert_eq!(still_at_it().await.unwrap().valid_for, Duration::from_secs(600));

    // The phone was away for a while, and says so as soon as it is back.
    world.clock.advance(Duration::from_secs(100));
    assert_eq!(still_at_it().await.unwrap().valid_for, Duration::from_secs(500));
    on_new.wake();
    for _ in 0..100 {
        if still_at_it().await.unwrap().valid_for == Duration::from_secs(600) {
            break;
        }
        SystemClock.sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(still_at_it().await.unwrap().valid_for, Duration::from_secs(600));

    // Without a network it asks more often.
    world.server.set_reachable(false);
    world.clock.advance(Duration::from_secs(150));
    all_wait(&world, 1).await;
    world.server.set_reachable(true);
    world.clock.advance(Duration::from_secs(15));
    all_wait(&world, 1).await;
    assert_eq!(still_at_it().await.unwrap().valid_for, Duration::from_secs(600));

    // Closed for a moment.
    new.close(on_new).await;
    world.clock.advance(Duration::from_secs(500));
    let on_new = new.open().await;
    assert_eq!(stands(&on_new), (Phase::TakeoverPending, None));
    all_wait(&world, 1).await;
    assert_eq!(still_at_it().await.unwrap().valid_for, Duration::from_secs(600));

    // Closed for too long.
    take_note(&on_new).await;
    new.close(on_new).await;
    world.clock.advance(Duration::from_secs(601));
    let on_new = new.open().await;
    let mut states = on_new.states();
    let ended = states.wait_for(|state| state.phase == Phase::SignedOut).await.unwrap();
    assert_eq!(ended.reason, Some(Reason::TakeoverEnded));
    drop(ended);
    assert_eq!(
        on_new.complete_takeover().await.unwrap_err().code,
        USIR_AUTH_TAKEOVER_NOT_FOUND
    );
    // It had nothing of this account before.
    eventually(|| new.places() == (0, 0, 0)).await;
    assert_eq!(still_at_it().await, None);
    new.close(on_new).await;
    let on_new = new.open().await;
    assert_eq!(stands(&on_new), (Phase::SignedOut, Some(Reason::TakeoverEnded)));
    world.log_in(&on_new, ALICE).await.unwrap();
    assert_eq!(stands(&on_new), (Phase::TakeoverPending, None));
}

#[tokio::test]
async fn a_takeover_that_ends_leaves_the_messages_that_were_here() {
    let world = World::new();
    let (first, on_first) = alices_phone(&world).await;
    on_first.log_out(true).await.unwrap();
    let (_second, on_second) = alices_phone(&world).await;

    // The user stops it on the other phone.
    world.log_in(&on_first, ALICE).await.unwrap();
    assert_eq!(stands(&on_first), (Phase::TakeoverPending, None));
    all_wait(&world, 1).await;
    let other = on_second.state().login.unwrap().server;
    other.set_login_guard("correct horse battery", None).await.unwrap();
    let ended = on_first.complete_takeover().await.unwrap_err();
    assert_eq!(ended.code, USIR_AUTH_TAKEOVER_NOT_FOUND);
    assert_eq!(stands(&on_first), (Phase::ReadOnly, Some(Reason::TakeoverEnded)));
    assert!(has_note(&on_first).await);
    first.close(on_first).await;
    let on_first = first.open().await;
    assert_eq!(stands(&on_first), (Phase::ReadOnly, Some(Reason::TakeoverEnded)));
    assert!(has_note(&on_first).await);
}

#[tokio::test]
async fn a_takeover_can_be_given_up() {
    let world = World::new();
    let (first, on_first) = alices_phone(&world).await;
    on_first.log_out(true).await.unwrap();
    let (_second, on_second) = alices_phone(&world).await;
    let alone = async || devices_of(&on_second.state().login.unwrap()).await.len() == 1;

    // Whoever had messages keeps them, unless they say otherwise.
    world.log_in(&on_first, ALICE).await.unwrap();
    on_first.log_out(true).await.unwrap();
    assert_eq!(stands(&on_first), (Phase::ReadOnly, Some(Reason::TakeoverEnded)));
    assert!(has_note(&on_first).await);
    assert_eq!(first.places(), (1, 0, 1));
    eventually(|| first.written()["devices"] == json!([])).await;
    assert!(alone().await);
    world.log_in(&on_first, ALICE).await.unwrap();
    on_first.log_out(false).await.unwrap();
    assert_eq!(stands(&on_first), (Phase::SignedOut, Some(Reason::TakeoverEnded)));
    assert_eq!(first.places(), (0, 0, 0));

    // Whoever had none has none again.
    world.log_in(&on_first, ALICE).await.unwrap();
    take_note(&on_first).await;
    on_first.log_out(true).await.unwrap();
    assert_eq!(stands(&on_first), (Phase::SignedOut, Some(Reason::TakeoverEnded)));
    assert_eq!(first.places(), (0, 0, 0));
    eventually(|| first.written()["devices"] == json!([])).await;
    assert!(alone().await);
}

#[tokio::test]
async fn an_answer_that_is_lost_changes_nothing_for_good() {
    let world = World::new();
    let (_old, on_old) = alices_phone(&world).await;
    let new = Phone::new(&world);
    let on_new = new.open().await;

    // The server has the device, and the phone does not know.
    let server = world.server.clone();
    let mut logging_in = false;
    new.set_hook(move |step| {
        // The archive's key is the last thing before the login.
        if step.starts_with("have put archive.") && !logging_in {
            logging_in = true;
            server.lose_next_answer();
        }
        Then::GoOn
    });
    let lost = world.log_in(&on_new, ALICE).await.unwrap_err();
    assert_eq!(lost.kind, ErrorKind::Network);
    assert_eq!(stands(&on_new), (Phase::SignedOut, None));
    assert_eq!(new.places(), (0, 0, 0));
    assert_eq!(devices_of(&on_old.state().login.unwrap()).await.len(), 2);
    new.drop_hook();
    world.log_in(&on_new, ALICE).await.unwrap();
    assert_eq!(stands(&on_new), (Phase::TakeoverPending, None));
    assert_eq!(devices_of(&on_old.state().login.unwrap()).await.len(), 2);

    // The takeover is done, and the phone does not know.
    all_wait(&world, 1).await;
    world.server.lose_next_answer();
    let lost = on_new.complete_takeover().await.unwrap_err();
    assert_eq!(lost.kind, ErrorKind::Network);
    assert_eq!(stands(&on_new), (Phase::TakeoverPending, None));
    on_new.complete_takeover().await.unwrap();
    assert_eq!(stands(&on_new), (Phase::SignedIn, None));

    // The same without the user, whose app asks for more time.
    let (_third, on_third) = {
        let phone = Phone::new(&world);
        let account = phone.open().await;
        world.log_in(&account, ALICE).await.unwrap();
        (phone, account)
    };
    all_wait(&world, 1).await;
    world.server.lose_next_answer();
    on_third.complete_takeover().await.unwrap_err();
    world.clock.advance(Duration::from_secs(150));
    let mut states = on_third.states();
    states.wait_for(|state| state.phase == Phase::SignedIn).await.unwrap();
}

/// The server ends a takeover first, and then logs out the other phone. In
/// between, the new one hears that it is not taking the account over, and
/// both are there.
#[tokio::test]
async fn a_takeover_that_is_just_being_completed_has_not_failed() {
    let world = World::new();
    let _old = alices_phone(&world).await;
    for user_waits in [false, true] {
        let phone = Phone::new(&world);
        let account = phone.open().await;
        world.log_in(&account, ALICE).await.unwrap();
        all_wait(&world, 1).await;
        world.server.set_slow_to_log_out(true);
        world.server.lose_next_answer();
        account.complete_takeover().await.unwrap_err();

        // The phone asks for more time just then.
        account.wake();
        let again = world.clock.now() + Duration::from_secs(15);
        eventually(|| world.clock.next_deadline() == Some(again)).await;
        assert_eq!(stands(&account), (Phase::TakeoverPending, None));
        let completing = user_waits.then(|| {
            let account = account.clone();
            tokio::spawn(async move { account.complete_takeover().await })
        });
        all_wait(&world, 1 + usize::from(user_waits)).await;

        world.server.set_slow_to_log_out(false);
        world
            .clock
            .advance(Duration::from_secs(if user_waits { 1 } else { 15 }));
        if let Some(completing) = completing {
            completing.await.unwrap().unwrap();
        }
        let mut states = account.states();
        states.wait_for(|state| state.phase == Phase::SignedIn).await.unwrap();
        let login = account.state().login.unwrap();
        assert_eq!(devices_of(&login).await, std::slice::from_ref(&login.device_id));
        all_wait(&world, 0).await;
    }
}

#[tokio::test]
async fn an_earlier_login_of_this_phone_is_nobody_to_take_over_from() {
    let world = World::new();
    let (phone, account) = alices_phone(&world).await;
    let user = account.state().account.unwrap().user_id;
    world.server.matrix().expire_logins(&user);
    let (device, refused) = refusal(&account).await;
    account.refused(&device, &refused).await;
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LogInAgain)));
    phone.close(account).await;
    let account = phone.open().await;
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LogInAgain)));

    let granted = world.grant(ALICE).await;
    assert!(granted.takeover_required);
    account
        .enter(&world.address(), &granted, &by_mail(ALICE))
        .await
        .unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(has_note(&account).await);
    assert_eq!(devices_of(&account.state().login.unwrap()).await, [granted.device_id]);
    eventually(|| phone.places() == (1, 1, 2)).await;

    // The same when the server does not say who else is there until later.
    world.server.matrix().expire_logins(&user);
    let (device, refused) = refusal(&account).await;
    account.refused(&device, &refused).await;
    let server = world.server.clone();
    phone.set_hook(move |step| {
        if step == "have logged in" {
            server.lose_next_answer();
        }
        Then::GoOn
    });
    let mut states = account.states();
    world.log_in(&account, ALICE).await.unwrap();
    phone.drop_hook();
    states.wait_for(|state| state.phase == Phase::SignedIn).await.unwrap();
    assert_eq!(devices_of(&account.state().login.unwrap()).await.len(), 1);

    // Removed from the phone instead, it goes from the server as well.
    world.server.matrix().expire_logins(&user);
    let (device, refused) = refusal(&account).await;
    account.refused(&device, &refused).await;
    account.log_out(false).await.unwrap();
    assert_eq!(phone.places(), (0, 0, 0));
    eventually(|| phone.written()["devices"] == json!([])).await;
    assert!(!world.grant(ALICE).await.takeover_required);
}

#[tokio::test]
async fn another_account_does_not_get_in() {
    let world = World::new();
    let (phone, account) = alices_phone(&world).await;
    account.log_out(true).await.unwrap();
    let granted = world.grant(BOB).await;
    let entered = account.enter(&world.address(), &granted, &by_mail(BOB)).await;
    assert_eq!(entered.unwrap_err().code, codes::OTHER_ACCOUNT);
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LoggedOut)));
    assert_eq!(account.login_identity().await.unwrap(), Some(by_mail(ALICE)));
    assert_eq!(phone.places(), (1, 0, 1));
    // The login token still counts.
    account.log_out(false).await.unwrap();
    account.enter(&world.address(), &granted, &by_mail(BOB)).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
}

#[tokio::test]
async fn a_deleted_account_says_so() {
    for is_logged_in in [false, true] {
        let world = World::new();
        let (phone, account) = alices_phone(&world).await;
        if !is_logged_in {
            account.log_out(true).await.unwrap();
        }
        let before = stands(&account);
        let bob = world.grant(BOB).await.user_id;
        account.deleted_at_server(&bob).await.unwrap();
        assert_eq!(stands(&account), before);
        let alice = account.state().account.unwrap().user_id;
        account.deleted_at_server(&alice).await.unwrap();
        assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::AccountGone)));
        phone.close(account).await;
        let account = phone.open().await;
        assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::AccountGone)));
        assert!(has_note(&account).await);
    }
}

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// What the operator says about an account that they suspend now. Its owner
/// has a day to appeal.
fn suspension(world: &World) -> Suspension {
    let since = world.clock.now();
    Suspension {
        since,
        appeal_until: since.saturating_add(DAY),
        reason: None,
        message: Some("三次了。".to_owned()),
    }
}

/// How the account stands with that.
fn suspended(suspension: Suspension) -> Standing {
    Standing {
        suspension: Some(suspension),
        ..Standing::default()
    }
}

/// All that the server says is that it does not know this phone any more.
#[tokio::test]
async fn the_operator_may_have_stopped_an_account_that_was_suspended() {
    for (waited, is_moving, reason) in [
        // Until then they cannot.
        (DAY - Duration::from_millis(1), false, Reason::DeviceGone),
        (DAY, false, Reason::AccountStopped),
        // Another phone was about to have the account.
        (DAY, true, Reason::DeviceGone),
    ] {
        let world = World::new();
        let (phone, account) = alices_phone(&world).await;
        let (login, said) = (account.state().login.unwrap(), suspension(&world));
        account.set_standing(&login.device_id, suspended(said.clone())).await;
        world.clock.advance(waited);
        if is_moving {
            let (device_id, name) = (DeviceId::new("ANOTHER"), None);
            let other = NewPhone { device_id, name };
            account.set_new_phone(&login.device_id, Some(other)).await;
        }
        login.device.matrix.log_out().await.unwrap();
        let (device, refused) = refusal(&account).await;
        account.refused(&device, &refused).await;
        let expected = (Phase::ReadOnly, Some(reason));
        let said = (reason == Reason::AccountStopped).then_some(said);
        assert_eq!((stands(&account), account.state().suspension), (expected, said.clone()));
        drop(login);
        phone.close(account).await;
        let account = phone.open().await;
        assert_eq!((stands(&account), account.state().suspension), (expected, said.clone()));
        assert!(has_note(&account).await);

        // Leaving it does not bring it back either.
        if reason == Reason::AccountStopped {
            account.log_out(true).await.unwrap();
            assert_eq!((stands(&account), account.state().suspension), (expected, said));
        }
        account.log_out(false).await.unwrap();
        assert_eq!(stands(&account), (Phase::SignedOut, None));
    }
}

/// The server does not say who did it, but the phone may know of a reason.
#[tokio::test]
async fn an_account_that_is_gone_says_what_the_operator_had_said() {
    let world = World::new();
    let (phone, account) = alices_phone(&world).await;
    let (device, said) = (account.state().login.unwrap().device_id, suspension(&world));
    account.set_standing(&device, suspended(said.clone())).await;
    account.log_out(true).await.unwrap();
    assert_eq!(account.state().suspension, None);
    let alice = account.state().account.unwrap().user_id;
    account.deleted_at_server(&alice).await.unwrap();
    let gone = (Phase::ReadOnly, Some(Reason::AccountGone));
    assert_eq!(
        (stands(&account), account.state().suspension),
        (gone, Some(said.clone()))
    );
    phone.close(account).await;
    let account = phone.open().await;
    assert_eq!((stands(&account), account.state().suspension), (gone, Some(said)));
}

/// A phone with a key identity: its key is there, and messages.
async fn keys_phone(world: &World) -> (Phone, Account) {
    let phone = Phone::new(world);
    let account = phone.open().await;
    phone.put_key(KEY).await;
    let granted = world.grant_key();
    let entered = account.enter(&world.address(), &granted, &LoginIdentity::Key).await;
    entered.unwrap();
    take_note(&account).await;
    (phone, account)
}

#[tokio::test]
async fn the_key_of_a_key_identity_leaves_the_phone_with_the_login() {
    for keep in [false, true] {
        let world = World::new();
        let (phone, account) = keys_phone(&world).await;
        assert_eq!(account.login_identity().await.unwrap(), Some(LoginIdentity::Key));
        let after = match keep {
            true => (Phase::ReadOnly, Some(Reason::LoggedOut)),
            false => (Phase::SignedOut, None),
        };
        account.log_out(keep).await.unwrap();
        assert_eq!((stands(&account), phone.key().await), (after, None));

        // The secure storage does not do it at first. Whose key it is goes
        // last, as long as that is here the rest is not forgotten.
        let (phone, account) = keys_phone(&World::new()).await;
        phone.fail_at("delete identity.key");
        account.log_out(keep).await.unwrap_err();
        let its_key = Some(key_identity(KEY));
        assert_eq!((stands(&account), phone.key().await), (after, its_key.clone()));
        phone.close(account).await;
        let account = phone.open().await;
        assert_eq!((stands(&account), phone.key().await), (after, its_key));
        phone.close(account).await;
        phone.drop_hook();
        let account = phone.open().await;
        assert_eq!((stands(&account), phone.key().await), (after, None));

        // Once it is done, it is not done to the next key.
        phone.close(account).await;
        phone.put_key(KEY).await;
        phone.open().await;
        assert!(phone.key().await.is_some());
    }
}

#[tokio::test]
async fn logging_out_once_more_deletes_what_was_left() {
    for keep in [false, true] {
        for stuck in ["delete identity.seed", "delete identity.key", "delete matrix."] {
            let (phone, account) = keys_phone(&World::new()).await;
            phone.fail_at(stuck);
            for _ in 0..2 {
                account.log_out(keep).await.unwrap_err();
            }
            phone.drop_hook();
            account.log_out(keep).await.unwrap();
            let archives = usize::from(keep);
            let left = (phone.key().await, phone.places());
            assert_eq!(left, (None, (archives, 0, archives)), "{stuck}");
        }
    }
}

#[tokio::test]
async fn a_login_that_is_over_can_still_be_logged_out() {
    let world = World::new();
    let (phone, account) = keys_phone(&world).await;
    let (device, refusal) = {
        world.server.matrix().expire_logins(&key_identity(KEY));
        refusal(&account).await
    };
    account.refused(&device, &refusal).await;
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LogInAgain)));
    // The server alone does not take the key away: it may be all there is.
    assert!(phone.key().await.is_some());
    account.log_out(true).await.unwrap();
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LoggedOut)));
    assert_eq!((phone.key().await, phone.places()), (None, (1, 0, 1)));
    assert!(has_note(&account).await);
}

#[tokio::test]
async fn only_the_key_of_the_account_goes_with_it() {
    // Made for a new account, and then the user logged in another way.
    let world = World::new();
    let other = [8; 16];
    let (phone, account) = alices_phone(&world).await;
    phone.put_key(other).await;
    account.log_out(false).await.unwrap();
    assert_eq!(phone.key().await, Some(key_identity(other)));
    let (phone, account) = keys_phone(&world).await;
    phone.put_key(other).await;
    account.log_out(false).await.unwrap();
    assert_eq!(phone.key().await, Some(key_identity(other)));

    // The same one again, before the old one has been deleted.
    let (phone, account) = keys_phone(&world).await;
    phone.fail_at("delete identity.key");
    account.log_out(false).await.unwrap_err();
    phone.drop_hook();
    let granted = world.grant_key();
    let entered = account.enter(&world.address(), &granted, &LoginIdentity::Key).await;
    entered.unwrap();
    phone.close(account).await;
    assert_eq!(stands(&phone.open().await).0, Phase::SignedIn);
    assert_eq!(phone.key().await, Some(key_identity(KEY)));
}

/// What can happen to the data of an account, and what this phone says then.
type Damage = (&'static str, fn(&Phone), Reason, /* The account is known. */ bool);

fn lose_secret(phone: &Phone, kind: &str) {
    let (_, name) = phone.place(kind);
    futures::executor::block_on(phone.edge.secrets.delete(&name)).unwrap();
}

/// It is there, but the phone's hardware does not open it any more.
fn seal_secret(phone: &Phone, kind: &str) {
    phone.edge.secrets.lose(&phone.place(kind).1);
}

const DAMAGES: [Damage; 8] = [
    (
        "the archive's key is gone",
        |phone| lose_secret(phone, "archive"),
        Reason::ArchiveKeyMissing,
        true,
    ),
    (
        "nobody can read the archive's key",
        |phone| seal_secret(phone, "archive"),
        Reason::ArchiveKeyMissing,
        true,
    ),
    (
        "the archive is damaged",
        |phone| fs::write(phone.place("archive").0.join("archive.db"), [7; 8192]).unwrap(),
        Reason::ArchiveDamaged,
        true,
    ),
    (
        "the archive is gone",
        |phone| fs::remove_dir_all(phone.place("archive").0).unwrap(),
        Reason::ArchiveDamaged,
        true,
    ),
    (
        "the archive and its key are gone",
        |phone| {
            lose_secret(phone, "archive");
            fs::remove_dir_all(phone.place("archive").0).unwrap();
        },
        Reason::ArchiveDamaged,
        true,
    ),
    (
        "the account is damaged",
        |phone| fs::write(phone.file(), "{\"v\": 1, \"acc").unwrap(),
        Reason::ArchiveDamaged,
        false,
    ),
    (
        "the account is gone",
        |phone| fs::remove_file(phone.file()).unwrap(),
        Reason::ArchiveDamaged,
        false,
    ),
    (
        "a newer app wrote the account",
        |phone| {
            let mut written = phone.written();
            written["v"] = json!(2);
            fs::write(phone.file(), written.to_string()).unwrap();
        },
        Reason::ArchiveTooNew,
        false,
    ),
];

#[tokio::test]
async fn an_account_that_cannot_be_opened_stays_until_the_user_decides() {
    for (what, damage, reason, known) in DAMAGES {
        let world = World::new();
        let (phone, account) = keys_phone(&world).await;
        let before = account.state().account;
        phone.close(account).await;
        damage(&phone);

        let account = phone.open().await;
        let places = phone.places();
        let unavailable = (Phase::ArchiveUnavailable, Some(reason));
        assert_eq!(stands(&account), unavailable, "{what}");
        assert_eq!(account.state().account, before.filter(|_| known), "{what}");
        // Its key is not in the archive.
        let identity = account.login_identity().await.unwrap();
        assert_eq!(identity, Some(LoginIdentity::Key), "{what}");
        account.log_out(true).await.unwrap();
        let refused = world.log_in(&account, ALICE).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::InvalidInput, "{what}");
        phone.close(account).await;
        assert_eq!(phone.places(), places, "{what}");
        let account = phone.open().await;
        assert_eq!(stands(&account), unavailable, "{what}");

        // The user goes on with it, and what is left goes only then.
        let granted = world.grant_key();
        phone.fail_at("put matrix.");
        let entered = account.enter(&world.address(), &granted, &LoginIdentity::Key).await;
        assert!(entered.is_err(), "{what}");
        assert_eq!(stands(&account), unavailable, "{what}");
        assert_eq!(phone.places(), places, "{what}");
        phone.drop_hook();
        let granted = world.grant_key();
        let entered = account.enter(&world.address(), &granted, &LoginIdentity::Key).await;
        if reason == Reason::ArchiveTooNew {
            assert_eq!(entered.unwrap_err().kind, ErrorKind::InvalidInput, "{what}");
            assert_eq!(phone.places(), places, "{what}");
        } else {
            entered.unwrap();
            // Where the account was not known, neither are the phone's earlier
            // logins.
            let expected = if known { Phase::SignedIn } else { Phase::TakeoverPending };
            assert_eq!(stands(&account), (expected, None), "{what}");
            assert!(!has_note(&account).await, "{what}");
            eventually(|| phone.places() == (1, 1, 4)).await;
        }

        // Or they start over.
        account.log_out(false).await.unwrap();
        assert_eq!(account.state().phase, Phase::SignedOut, "{what}");
        assert_eq!(phone.places(), (0, 0, 0), "{what}");
        phone.close(account).await;
        assert_eq!(phone.open().await.state().phase, Phase::SignedOut, "{what}");
    }

    // Whether they can go on with the key.
    let world = World::new();
    let (phone, account) = keys_phone(&world).await;
    phone.close(account).await;
    lose_secret(&phone, "archive");
    let account = phone.open().await;
    phone.put_key([8; 16]).await;
    assert_eq!(account.login_identity().await.unwrap(), None);
    // One that cannot be read shows that when it is used.
    let damaged = SecretBytes::new(b"?".to_vec());
    phone.edge.secrets.put(KEY_NAME, damaged).await.unwrap();
    assert_eq!(account.login_identity().await.unwrap(), Some(LoginIdentity::Key));
    phone.edge.secrets.delete(KEY_NAME).await.unwrap();
    assert_eq!(account.login_identity().await.unwrap(), None);
}

#[tokio::test]
async fn an_archive_that_cannot_be_read_now_opens_when_its_key_is_right_again() {
    let world = World::new();
    let (phone, account) = alices_phone(&world).await;
    phone.close(account).await;
    let (_, name) = phone.place("archive");
    let secret = phone.edge.secrets.get(&name).await.unwrap().unwrap();
    phone
        .edge
        .secrets
        .put(&name, SecretBytes::new(vec![1; 48]))
        .await
        .unwrap();
    let account = phone.open().await;
    let unavailable = (Phase::ArchiveUnavailable, Some(Reason::ArchiveDamaged));
    assert_eq!(stands(&account), unavailable);
    phone.close(account).await;
    phone.edge.secrets.put(&name, secret).await.unwrap();
    assert_eq!(stands(&phone.open().await), (Phase::SignedIn, None));
}

/// The server gives it once more.
#[tokio::test]
async fn what_the_syncs_have_brought_is_no_loss() {
    let world = World::new();
    let (phone, account) = alices_phone(&world).await;
    let device = account.state().login.unwrap().device_id;
    phone.close(account).await;
    fs::write(phone.place("matrix").0.join(FakeDevices::STATE), "?").unwrap();
    for _ in 0..2 {
        let account = phone.open().await;
        assert_eq!(stands(&account), (Phase::SignedIn, None));
        assert_eq!(account.state().login.unwrap().device_id, device);
        phone.close(account).await;
    }
    // Only when it is damaged.
    phone.fail_at("mend the stores");
    assert_eq!(stands(&phone.open().await), (Phase::SignedIn, None));
}

#[tokio::test]
async fn a_damaged_device_only_has_the_user_log_in_again() {
    type Damage = fn(&Phone);
    let damages: [(&str, Damage); 5] = [
        ("its secret is gone", |phone| lose_secret(phone, "matrix")),
        ("nobody can read its secret", |phone| seal_secret(phone, "matrix")),
        ("its secret is damaged", |phone| {
            let (_, name) = phone.place("matrix");
            let damaged = SecretBytes::new(b"{}".to_vec());
            futures::executor::block_on(phone.edge.secrets.put(&name, damaged)).unwrap();
        }),
        ("its stores are damaged", |phone| {
            fs::write(phone.place("matrix").0.join(FakeDevices::FILE), "?").unwrap();
        }),
        ("its stores are gone", |phone| {
            fs::remove_dir_all(phone.place("matrix").0).unwrap();
        }),
    ];
    for (what, damage) in damages {
        let world = World::new();
        let (phone, account) = alices_phone(&world).await;
        phone.close(account).await;
        let good = phone.copy().await;
        damage(&phone);
        let account = phone.open().await;
        let again = (Phase::ReadOnly, Some(Reason::LogInAgain));
        assert_eq!(stands(&account), again, "{what}");
        assert!(has_note(&account).await, "{what}");
        // It may only have been a bad moment.
        assert_eq!(phone.written(), good.written(), "{what}");
        assert_eq!(stands(&good.open().await), (Phase::SignedIn, None), "{what}");

        world.log_in(&account, ALICE).await.unwrap();
        assert_eq!(stands(&account), (Phase::SignedIn, None), "{what}");
        assert!(has_note(&account).await, "{what}");
        eventually(|| phone.places() == (1, 1, 2)).await;
        phone.close(account).await;
        assert_eq!(stands(&phone.open().await), (Phase::SignedIn, None), "{what}");
    }
}

/// Such as before the user has unlocked the phone after a restart.
#[tokio::test]
async fn a_secret_that_cannot_be_read_yet_is_not_lost() {
    for kind in ["archive", "matrix"] {
        let world = World::new();
        let (phone, account) = alices_phone(&world).await;
        phone.close(account).await;
        out_of_reach(&phone, kind).await;
        let secrets: Arc<dyn SecretStore> = phone.edge.clone();
        let kept = async || kept_login(phone.dir.path(), &secrets).await;
        let (written, places) = (phone.written(), phone.places());

        let refusal = phone.try_open().await.err().unwrap();
        assert_eq!(refusal.code, LOCKED, "{kind}");
        // For that only the secret of the device counts.
        let refusal = kept().await.err().map(|refusal| refusal.code);
        assert_eq!(refusal.as_deref(), (kind == "matrix").then_some(LOCKED));
        assert_eq!((phone.written(), phone.places()), (written, places), "{kind}");

        phone.edge.secrets.set_locked(false);
        assert!(kept().await.unwrap().is_some(), "{kind}");
        let account = phone.open().await;
        assert_eq!(stands(&account), (Phase::SignedIn, None), "{kind}");
        assert!(has_note(&account).await, "{kind}");
        phone.close(account).await;
        seal_secret(&phone, kind);
        assert_eq!(kept().await.unwrap().is_none(), kind == "matrix");
    }
}

/// The archive and the stores of the device each write a little as they open,
/// and the last space on a phone can be enough for the archive only.
#[tokio::test]
async fn stores_that_do_not_open_yet_are_not_lost() {
    for step in ["open the stores", "have opened the stores"] {
        let world = World::new();
        let (phone, account) = alices_phone(&world).await;
        phone.close(account).await;
        let (written, places) = (phone.written(), phone.places());

        let full = UsirError::new(ErrorKind::Conflict, archive_codes::STORAGE_FULL, "no space");
        phone.set_hook(move |now| match now == step {
            true => Then::FailWith(full.clone()),
            false => Then::GoOn,
        });
        let refusal = phone.try_open().await.err().unwrap();
        assert_eq!(refusal.code, archive_codes::STORAGE_FULL, "{step}");
        assert_eq!((phone.written(), phone.places()), (written, places), "{step}");

        // The user has made space.
        phone.drop_hook();
        let account = phone.open().await;
        assert_eq!(stands(&account), (Phase::SignedIn, None), "{step}");
        assert!(has_note(&account).await, "{step}");
        phone.close(account).await;

        // Another process lets go of them by itself.
        let busy = UsirError::new(ErrorKind::Unavailable, archive_codes::BUSY, "locked");
        let mut times = 0..2;
        phone.set_hook(move |now| match now == step && times.next().is_some() {
            true => Then::FailWith(busy.clone()),
            false => Then::GoOn,
        });
        let (opened, ()) = join(phone.try_open(), async {
            for _ in 0..2 {
                eventually(|| world.clock.pending_sleeps() == 1).await;
                world.clock.advance_to_next();
            }
        })
        .await;
        assert_eq!(stands(&opened.unwrap()), (Phase::SignedIn, None), "{step}");
    }
}

/// As a phone says it that does not know whether that will pass.
#[tokio::test]
async fn a_secret_that_cannot_be_read_for_whatever_reason_deletes_nothing() {
    let world = World::new();
    let (phone, account) = alices_phone(&world).await;
    phone.close(account).await;
    let (written, places) = (phone.written(), phone.places());

    // The user can read the messages, and log in again.
    phone.fail_at("get matrix.");
    let account = phone.open().await;
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LogInAgain)));
    assert!(has_note(&account).await);
    phone.close(account).await;
    // Without the key of the archive that is no use.
    phone.fail_at("get archive.");
    let refusal = phone.try_open().await.err().unwrap();
    assert_eq!(refusal.message, "it does not work");
    assert_eq!((phone.written(), phone.places()), (written, places));

    phone.drop_hook();
    let account = phone.open().await;
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(has_note(&account).await);
}

/// Locks the phone, and nobody can read that secret until it is unlocked.
async fn out_of_reach(phone: &Phone, kind: &str) {
    let ((_, name), secrets) = (phone.place(kind), &phone.edge.secrets);
    let secret = secrets.get(&name).await.unwrap().unwrap();
    let access = SecretAccess::WhileUnlocked;
    secrets.put_with_access(&name, secret, access).await.unwrap();
    secrets.set_locked(true);
}

/// Then the server does not hear of it from this phone.
#[tokio::test]
async fn who_leaves_does_not_wait_until_a_secret_can_be_read() {
    let world = World::new();
    let (phone, account) = alices_phone(&world).await;
    phone.close(account).await;
    fs::write(phone.place("matrix").0.join(FakeDevices::FILE), "?").unwrap();
    let account = phone.open().await;
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LogInAgain)));
    out_of_reach(&phone, "matrix").await;
    account.log_out(true).await.unwrap();
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LoggedOut)));
    assert!(has_note(&account).await);
}

#[tokio::test]
async fn a_login_that_fails_changes_nothing() {
    /// Where it fails, and whether the server has made the device by then.
    const FAILURES: [(&str, bool); 5] = [
        ("open the stores", false),
        ("put archive.", false),
        ("have put archive.", false),
        ("put matrix.", true),
        ("have put matrix.", true),
    ];
    for (at, logged_in) in FAILURES {
        let world = World::new();
        let phone = Phone::new(&world);
        let account = phone.open().await;
        let granted = world.grant(ALICE).await;
        phone.fail_at(at);
        let entered = account.enter(&world.address(), &granted, &by_mail(ALICE)).await;
        assert_eq!(entered.unwrap_err().message, "it does not work", "{at}");
        phone.drop_hook();
        assert_eq!(stands(&account), (Phase::SignedOut, None), "{at}");
        assert_eq!(phone.places(), (0, 0, 0), "{at}");
        let device = granted.device_id.as_str();
        if logged_in {
            // The server is told, and nothing is left there either.
            eventually(|| phone.written()["devices"] == json!([])).await;
        } else {
            assert_eq!(phone.written()["devices"], json!([device]), "{at}");
        }
        let again = match logged_in {
            true => world.grant(ALICE).await,
            false => granted,
        };
        assert!(!again.takeover_required, "{at}");
        account.enter(&world.address(), &again, &by_mail(ALICE)).await.unwrap();
        assert_eq!(stands(&account), (Phase::SignedIn, None), "{at}");
        assert_eq!(phone.places(), (1, 1, 2), "{at}");
    }
}

#[tokio::test]
async fn without_room_for_the_account_file_nothing_changes() {
    let world = World::new();
    let phone = Phone::new(&world);
    let account = phone.open().await;
    let in_the_way = phone.dir.path().join("account.new");
    fs::create_dir(&in_the_way).unwrap();
    let granted = world.grant(ALICE).await;
    let entered = account.enter(&world.address(), &granted, &by_mail(ALICE)).await;
    assert_eq!(entered.unwrap_err().kind, ErrorKind::Internal);
    assert_eq!(phone.places(), (0, 0, 0));
    fs::remove_dir(&in_the_way).unwrap();

    // Only at the very end.
    let path = in_the_way.clone();
    phone.set_hook(move |step| {
        if step.starts_with("have put matrix.") {
            fs::create_dir(&path).unwrap();
        }
        Then::GoOn
    });
    let entered = account.enter(&world.address(), &granted, &by_mail(ALICE)).await;
    assert_eq!(entered.unwrap_err().kind, ErrorKind::Internal);
    phone.drop_hook();
    assert_eq!(stands(&account), (Phase::SignedOut, None));
    assert_eq!(phone.places(), (0, 0, 0));
    fs::remove_dir(&in_the_way).unwrap();
    world.log_in(&account, ALICE).await.unwrap();
    take_note(&account).await;

    // The user logs out, and stays logged in.
    fs::create_dir(&in_the_way).unwrap();
    account.log_out(false).await.unwrap_err();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert_eq!(phone.places(), (1, 1, 2));
    // The server's word counts anyway, until the next start.
    let user = account.state().account.unwrap().user_id;
    world.server.matrix().expire_logins(&user);
    let (device, refused) = refusal(&account).await;
    account.refused(&device, &refused).await;
    let again = (Phase::ReadOnly, Some(Reason::LogInAgain));
    assert_eq!(stands(&account), again);
    fs::remove_dir(&in_the_way).unwrap();
    phone.close(account).await;
    let account = phone.open().await;
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    let (device, refused) = refusal(&account).await;
    account.refused(&device, &refused).await;
    assert_eq!(stands(&account), again);
    assert!(has_note(&account).await);
}

/// The phone of `account`, whose power was cut at `step` of a login, has power
/// again: the login is there or it is not, and in that case it can be done
/// once more, as the same phone.
async fn goes_on(world: &World, step: &str, phone: &Phone, before: (Phase, Option<Reason>), identity: LoginIdentity) {
    let account = phone.open().await;
    if stands(&account) != (Phase::SignedIn, None) {
        assert_eq!(stands(&account), before, "{step}");
        let granted = world.grant(ALICE).await;
        account.enter(&world.address(), &granted, &identity).await.unwrap();
        assert_eq!(stands(&account), (Phase::SignedIn, None), "{step}");
    }
    assert_eq!(account.login_identity().await.unwrap(), Some(identity), "{step}");
    if before.0 == Phase::ReadOnly {
        assert!(has_note(&account).await, "{step}");
    }
    assert_eq!(devices_of(&account.state().login.unwrap()).await.len(), 1, "{step}");
    eventually(|| phone.places() == (1, 1, 2)).await;
}

#[tokio::test]
async fn a_power_cut_while_logging_in_leaves_nothing_half_done() {
    let enter = |world: &World, account: &Account, granted: LoginResult, identity: LoginIdentity| {
        let (account, address) = (account.clone(), world.address());
        async move { account.enter(&address, &granted, &identity).await }
    };
    // A new phone.
    let mut steps = Vec::new();
    loop {
        let world = World::new();
        let phone = Phone::new(&world);
        let account = phone.open().await;
        let login = enter(&world, &account, world.grant(ALICE).await, by_mail(ALICE));
        let Some((step, cut)) = phone.cut_off(steps.len(), login).await else {
            break;
        };
        goes_on(&world, &step, &cut, (Phase::SignedOut, None), by_mail(ALICE)).await;
        steps.push(step);
    }
    // Before and after the stores and each of two secrets, and the login.
    assert_eq!(steps.len(), 7, "{steps:?}");

    // One that logs in again after the user had logged out, and one that has
    // lost its archive.
    for lost in [false, true] {
        let mut steps = Vec::new();
        loop {
            let world = World::new();
            let (phone, account) = alices_phone(&world).await;
            let (account, before, identity) = if lost {
                phone.close(account).await;
                lose_secret(&phone, "archive");
                let before = (Phase::ArchiveUnavailable, Some(Reason::ArchiveKeyMissing));
                (phone.open().await, before, LoginIdentity::Key)
            } else {
                account.log_out(true).await.unwrap();
                (account, (Phase::ReadOnly, Some(Reason::LoggedOut)), by_mail(ALICE))
            };
            let login = enter(&world, &account, world.grant(ALICE).await, identity.clone());
            let Some((step, cut)) = phone.cut_off(steps.len(), login).await else {
                break;
            };
            goes_on(&world, &step, &cut, before, identity).await;
            steps.push(step);
        }
        // One that lost its archive gets a new one; what is left of the old
        // login goes in the background.
        assert!(steps.len() >= if lost { 7 } else { 5 }, "{steps:?}");
    }
}

#[tokio::test]
async fn a_power_cut_while_logging_out_leaves_nothing_behind() {
    for keep in [false, true] {
        let mut steps = Vec::new();
        loop {
            let world = World::new();
            let (phone, account) = keys_phone(&world).await;
            let log_out = {
                let account = account.clone();
                async move { account.log_out(keep).await }
            };
            let Some((step, cut)) = phone.cut_off(steps.len(), log_out).await else {
                break;
            };
            let account = cut.open().await;
            assert_eq!(cut.key().await, None, "{step}");
            if keep {
                assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LoggedOut)), "{step}");
                assert!(has_note(&account).await, "{step}");
                eventually(|| cut.places() == (1, 0, 1)).await;
            } else {
                assert_eq!(stands(&account), (Phase::SignedOut, None), "{step}");
                eventually(|| cut.places() == (0, 0, 0)).await;
            }
            steps.push(step);
        }
        // Before and after the public part of the key, both places of its seed,
        // and each of two secrets.
        assert_eq!(steps.len(), if keep { 8 } else { 10 }, "{steps:?}");
    }
}
