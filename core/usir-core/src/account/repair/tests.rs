// SPDX-License-Identifier: AGPL-3.0-only

//! Phones whose archive has lost some of its pages.

use std::collections::BTreeMap;
use std::pin::pin;
use std::sync::Mutex;

use serde_json::json;
use usir_types::archive::{ConversationKind, ConversationRecord, MessageRecord, Window, codes};
use usir_types::{ConversationId, MessageId, RoomId, SecretStore as _, Timestamp};

use super::*;
use crate::account::Phase;
use crate::test_phone::{
    ALICE, Gone, Phone, World, by_mail, devices_of, eventually, has_note, in_time, is_done_with_before, stands,
    take_note,
};

const MESSAGES: u64 = 300;

fn garden() -> RoomId {
    RoomId::new("!garden:fake.usir.test")
}

/// The archive has messages, a setting, and something that only the app knows
/// of.
async fn fill(account: &Account) {
    let conversation = ConversationId::of_channel(&garden());
    let mut rows = vec![Mutation::PutConversation(ConversationRecord {
        id: conversation.clone(),
        kind: ConversationKind::Channel,
        room_id: Some(garden()),
        last_activity: Timestamp::from_millis(0),
        data: json!({"name": "The garden"}),
    })];
    rows.extend((0..MESSAGES).map(|n| {
        Mutation::InsertMessage(MessageRecord {
            conversation: conversation.clone(),
            id: MessageId::new(format!("m{n}")),
            sender: "@bob:fake.usir.test".into(),
            timestamp: Timestamp::from_millis(n.cast_signed()),
            event_id: None,
            content: json!({"body": "x".repeat(400)}),
        })
    }));
    rows.push(Mutation::SetRecord {
        module: "channel".to_owned(),
        key: format!("here/{}", garden()),
        value: Some(b"{}".to_vec()),
    });
    account.state().archive.unwrap().commit(rows).await.unwrap();
    take_note(account).await;
}

/// How many messages of [`fill`] the archive has.
async fn count(account: &Account) -> u64 {
    let archive = account.state().archive.unwrap();
    let all = Window::Latest { limit: 1000 };
    let messages = archive.messages(&ConversationId::of_channel(&garden()), all).await;
    messages.unwrap().len() as u64
}

/// A phone of Alice's with all that, on which the app is closed, and how many
/// pages its archive has.
async fn alices_phone(world: &World) -> (Phone, DeviceId, u64) {
    let phone = Phone::new(world);
    let account = phone.open().await;
    world.log_in(&account, ALICE).await.unwrap();
    fill(&account).await;
    let device = account.state().login.unwrap().device_id;
    phone.close(account).await;
    let pages = phone.pages();
    (phone, device, pages)
}

async fn repair(account: &Account) -> Result<()> {
    account.repair_archive(|_, _| Ok(())).await
}

const SIGNED_IN: (Phase, Option<Reason>) = (Phase::SignedIn, None);
const DAMAGED: (Phase, Option<Reason>) = (Phase::ArchiveUnavailable, Some(Reason::ArchiveDamaged));
const LOG_IN: (Phase, Option<Reason>) = (Phase::ReadOnly, Some(Reason::LogInAgain));

#[tokio::test]
async fn an_archive_that_cannot_be_opened_comes_back() {
    let world = World::new();
    let (phone, device, _) = alices_phone(&world).await;
    phone.lose_page(1);
    let account = phone.open().await;
    assert_eq!(stands(&account), DAMAGED);

    let states = Arc::new(Mutex::new(Vec::new()));
    let progress = {
        let (account, states) = (account.clone(), states.clone());
        move |done, all| {
            assert_eq!(stands(&account), DAMAGED);
            states.lock().unwrap().push((done, all));
            Ok(())
        }
    };
    account.repair_archive(progress).await.unwrap();
    let heard = states.lock().unwrap().clone();
    let all = heard[0].1;
    assert!(
        heard.first() == Some(&(0, all)) && heard.last() == Some(&(all, all)),
        "{heard:?}"
    );

    // Nothing stood there that anybody needs.
    let mut account = account;
    for _ in 0..2 {
        assert_eq!(stands(&account), SIGNED_IN);
        let state = account.state();
        assert!(state.is_logged_in_as(&device) && !state.is_damaged);
        assert_eq!(state.losses, None);
        drop(state);
        assert_eq!((count(&account).await, has_note(&account).await), (MESSAGES, true));
        assert_eq!(phone.places(), (1, 1, 2));
        phone.close(account).await;
        account = phone.open().await;
    }
}

/// Every page of the archive is lost once. Whatever stood there, the user can
/// go on with the account, and hears what is gone, also after a restart.
#[tokio::test]
async fn whatever_page_is_lost_the_account_goes_on() {
    let world = World::new();
    let (whole, _, pages) = alices_phone(&world).await;
    world.server.set_reachable(false);
    let mut times = BTreeMap::new();
    for page in 1..=pages {
        let phone = whole.copy().await;
        phone.lose_page(page);
        let mut account = phone.open().await;
        assert!([SIGNED_IN, DAMAGED].contains(&stands(&account)), "{page}");
        repair(&account).await.unwrap();
        let gone = Gone::of(&account);
        *times.entry(gone).or_insert(0) += 1;
        for _ in 0..2 {
            assert_eq!(Gone::of(&account), gone);
            assert_eq!(stands(&account), if gone == Gone::Login { LOG_IN } else { SIGNED_IN });
            assert!(!account.state().is_damaged);
            let losses = account.state().losses.unwrap_or_default();
            assert_eq!(count(&account).await + losses.messages, MESSAGES, "{page}");
            assert_eq!(has_note(&account).await, !losses.settings, "{page}");
            let identity = account.login_identity().await.unwrap();
            assert_eq!(identity, Some(by_mail(ALICE)), "{page}");
            phone.close(account).await;
            account = phone.open().await;
        }
    }
    // Most pages have messages, and few have what the app cannot do without.
    let all = [Gone::Nothing, Gone::Messages, Gone::Settings, Gone::Login];
    assert!(times.keys().eq(&all) && times[&Gone::Messages] > pages / 2, "{times:?}");
    assert!(times[&Gone::Login] <= 2, "{times:?}");
}

/// What the app itself keeps in the archive is gone, and the server does not
/// say it again to the device that this phone is.
#[tokio::test]
async fn a_login_that_cannot_go_on_is_followed_by_another_one() {
    for server_hears in [true, false] {
        let world = World::new();
        let (phone, device, _) = alices_phone(&world).await;
        phone.loses(&world, Gone::Login).await;
        world.server.set_reachable(server_hears);
        let account = phone.open().await;
        repair(&account).await.unwrap();
        assert_eq!(stands(&account), LOG_IN);
        if server_hears {
            eventually(|| phone.written()["devices"] == json!([])).await;
        }
        // That the user has seen something makes nothing better.
        account.forget_losses().await.unwrap();
        phone.close(account).await;
        let account = phone.open().await;
        assert_eq!(stands(&account), LOG_IN);

        world.server.set_reachable(true);
        world.log_in(&account, ALICE).await.unwrap();
        assert_eq!(stands(&account), SIGNED_IN);
        assert_eq!(count(&account).await, MESSAGES);
        assert!(!account.state().is_logged_in_as(&device));
        // That one still has its keys, which did not help to go on with it.
        assert_eq!(is_done_with_before(&account).await, [(device, true)]);
        eventually(|| phone.places() == (1, 1, 2)).await;
        phone.close(account).await;
        assert_eq!(stands(&phone.open().await), SIGNED_IN);
    }
}

/// The phone has logged its device out itself, so that the server does not
/// have it says nothing. It goes by the other phone that it has seen with the
/// account since, also when the user turned back then and that one is gone now.
#[tokio::test]
async fn nothing_comes_from_that_login_once_another_phone_had_the_account() {
    let world = World::new();
    let (phone, _, _) = alices_phone(&world).await;
    phone.loses(&world, Gone::Login).await;
    let account = phone.open().await;
    repair(&account).await.unwrap();
    assert_eq!(stands(&account), LOG_IN);
    eventually(|| phone.written()["devices"] == json!([])).await;
    let other_phone = Phone::new(&world);
    let other = other_phone.open().await;
    world.log_in(&other, ALICE).await.unwrap();
    assert_eq!(stands(&other), SIGNED_IN);

    world.log_in(&account, ALICE).await.unwrap();
    assert_eq!(stands(&account), (Phase::TakeoverPending, None));
    account.log_out(true).await.unwrap();
    other.log_out(false).await.unwrap();
    eventually(|| other_phone.written()["devices"] == json!([])).await;
    world.log_in(&account, ALICE).await.unwrap();
    assert_eq!(stands(&account), SIGNED_IN);
    assert_eq!(is_done_with_before(&account).await, []);
}

#[tokio::test]
async fn what_is_gone_is_said_until_the_user_has_seen_it() {
    let world = World::new();
    let (phone, ..) = alices_phone(&world).await;
    phone.loses(&world, Gone::Settings).await;
    let mut account = phone.open().await;
    assert_eq!(stands(&account), SIGNED_IN);
    repair(&account).await.unwrap();
    let losses = Losses {
        messages: 0,
        settings: true,
    };
    for says in [Some(losses), None] {
        for _ in 0..2 {
            assert_eq!(account.state().losses, says);
            // That was a setting as well. The login has said it again.
            let identity = account.login_identity().await.unwrap();
            assert_eq!(identity, Some(by_mail(ALICE)));
            phone.close(account).await;
            account = phone.open().await;
        }
        let mut states = account.states();
        states.mark_unchanged();
        account.forget_losses().await.unwrap();
        assert_eq!(states.has_changed().unwrap(), says.is_some());
    }
}

/// The login is over before the repair, and nobody says any more how the user
/// did that. They can all the same.
#[tokio::test]
async fn what_can_only_be_read_stays_so() {
    const LOGGED_OUT: (Phase, Option<Reason>) = (Phase::ReadOnly, Some(Reason::LoggedOut));
    let world = World::new();
    let (phone, ..) = alices_phone(&world).await;
    phone.loses(&world, Gone::Settings).await;
    let mut account = phone.open().await;
    account.log_out(true).await.unwrap();
    repair(&account).await.unwrap();
    for _ in 0..2 {
        assert_eq!(stands(&account), LOGGED_OUT);
        assert!(account.state().losses.unwrap().settings);
        assert_eq!(account.login_identity().await.unwrap(), None);
        phone.close(account).await;
        account = phone.open().await;
    }
    world.log_in(&account, ALICE).await.unwrap();
    assert_eq!(stands(&account), SIGNED_IN);
    assert_eq!(count(&account).await, MESSAGES);
    assert_eq!(account.login_identity().await.unwrap(), Some(by_mail(ALICE)));
}

/// A damaged page shows only when somebody asks for what is on it.
#[tokio::test]
async fn damage_shows_while_the_archive_is_open() {
    let world = World::new();
    let (whole, device, pages) = alices_phone(&world).await;
    let garden = ConversationId::of_channel(&garden());
    let reads = async |account: &Account, limit| {
        let archive = account.state().archive?;
        let window = Window::Latest { limit };
        Some(archive.messages(&garden, window).await.map_err(|e| e.code))
    };
    let mut found = None;
    for page in 1..=pages {
        let phone = whole.copy().await;
        phone.lose_page(page);
        let account = phone.open().await;
        if matches!(reads(&account, 1).await, Some(Ok(_))) && matches!(reads(&account, 1000).await, Some(Err(_))) {
            found = Some((phone, account));
            break;
        }
    }
    let (_phone, account) = found.unwrap();
    eventually(|| account.state().is_damaged).await;

    // It stays so when nothing comes of the repair, and to the user all the
    // while.
    let unwanted = || UsirError::internal("the user does not want that");
    let (repairing, shown) = (account.clone(), Arc::new(Mutex::new(None)));
    let stopped = account.repair_archive({
        let shown = shown.clone();
        move |_, _| {
            assert_eq!(stands(&repairing), DAMAGED);
            *shown.lock().unwrap() = Some(repairing.state().to_the_user().clone());
            Err(unwanted())
        }
    });
    assert_eq!(stopped.await.unwrap_err(), unwanted());
    let shown = shown.lock().unwrap().take().unwrap();
    assert!(shown.is_damaged && (shown.phase, shown.reason) == SIGNED_IN);
    assert!(shown.archive.is_none() && shown.login.is_none());
    let state = account.state();
    assert!(state.is_damaged && state.is_logged_in_as(&device));
    assert_eq!(state.losses, None);
    drop(state);

    repair(&account).await.unwrap();
    let state = account.state();
    assert!(!state.is_damaged && state.is_logged_in_as(&device));
    assert_eq!(count(&account).await + state.losses.unwrap().messages, MESSAGES);
    assert_eq!(devices_of(&state.login.unwrap()).await, [device]);
}

/// Somebody still has the login when the archive is there again. It goes on
/// only when they have let go of it.
#[tokio::test]
async fn no_login_is_there_twice() {
    let world = World::new();
    let (phone, ..) = alices_phone(&world).await;
    let account = phone.open().await;
    let login = account.state().login;
    for _ in 0..2 {
        in_time(&world, repair(&account)).await.unwrap();
        assert_eq!(stands(&account), LOG_IN);
    }
    let restarted = phone.copy().await;
    assert_eq!(stands(&restarted.open().await), SIGNED_IN);
    drop(login);
    repair(&account).await.unwrap();
    assert_eq!(stands(&account), SIGNED_IN);
}

/// While the phone is taking the account over, that goes on, or it comes to
/// nothing as any other takeover does.
#[tokio::test]
async fn a_takeover_goes_on_or_comes_to_nothing() {
    for gone in [Gone::Messages, Gone::Login] {
        let world = World::new();
        let other = Phone::new(&world);
        let on_other = other.open().await;
        world.log_in(&on_other, ALICE).await.unwrap();
        let (phone, device, _) = alices_phone(&world).await;
        phone.loses(&world, gone).await;
        let account = phone.open().await;
        assert_eq!(stands(&account), (Phase::TakeoverPending, None));
        in_time(&world, repair(&account)).await.unwrap();
        if gone == Gone::Login {
            assert_eq!(stands(&account), (Phase::SignedOut, Some(Reason::TakeoverEnded)));
            eventually(|| phone.places() == (0, 0, 0) && phone.written()["devices"] == json!([])).await;
            assert_eq!(devices_of(&on_other.state().login.unwrap()).await.len(), 1);
        } else {
            assert_eq!(stands(&account), (Phase::TakeoverPending, None));
            assert!(account.state().is_logged_in_as(&device));
            account.complete_takeover().await.unwrap();
            assert_eq!(stands(&account), SIGNED_IN);
        }
    }
}

/// The phone is about to look who has the account when the repair begins. That
/// does not wait with the login in its hands for the repair, which waits for
/// the login.
#[tokio::test]
async fn a_takeover_lets_go_of_the_login() {
    let world = World::new();
    let other = Phone::new(&world);
    world.log_in(&other.open().await, ALICE).await.unwrap();
    let (phone, device, _) = alices_phone(&world).await;
    world.server.set_reachable(false);
    let account = phone.open().await;
    eventually(|| world.clock.pending_sleeps() == 1).await;

    let held = account.inner.file.lock().await;
    let mut repairing = pin!(in_time(&world, repair(&account)));
    let both_wait = async {
        eventually(|| world.clock.pending_sleeps() == 0).await;
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
    };
    tokio::select! {
        _ = &mut repairing => panic!("it does not have the file"),
        () = both_wait => {}
    }
    drop(held);
    repairing.await.unwrap();
    assert_eq!(stands(&account), (Phase::TakeoverPending, None));
    assert!(account.state().is_logged_in_as(&device));
}

#[tokio::test]
async fn what_cannot_be_repaired_stays_as_it_is() {
    let world = World::new();
    let phone = Phone::new(&world);
    let account = phone.open().await;
    assert_eq!(repair(&account).await.unwrap_err(), UsirError::no_session());
    assert_eq!(stands(&account), (Phase::SignedOut, None));

    let (whole, _, pages) = alices_phone(&world).await;
    let key = whole.place("archive").1;
    let missing = (Phase::ArchiveUnavailable, Some(Reason::ArchiveKeyMissing));
    for (what, code) in [
        ("its key", codes::KEY_MISSING),
        ("every page", codes::UNREADABLE),
        ("the file", UsirError::not_found("").code.as_str()),
    ] {
        let phone = whole.copy().await;
        match what {
            "its key" => phone.edge.secrets.delete(&key).await.unwrap(),
            "every page" => (1..=pages).for_each(|page| phone.lose_page(page)),
            _ => std::fs::remove_dir_all(phone.place("archive").0).unwrap(),
        }
        let account = phone.open().await;
        let before = stands(&account);
        assert!([DAMAGED, missing].contains(&before), "{what}");
        assert_eq!(repair(&account).await.unwrap_err().code, code, "{what}");
        assert_eq!(stands(&account), before, "{what}");
        assert!(account.state().account.is_some(), "{what}");
    }
}
