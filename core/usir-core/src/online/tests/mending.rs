// SPDX-License-Identifier: AGPL-3.0-only

//! The phone's storage loses a part of what the SDK keeps there.

use std::fs;

use usir_testkit::matrix::FakeDevices;
use usir_types::matrix::codes::STORES_DAMAGED;

use super::modules::{PASSWORD, in_time};
use super::repairing::Talk;
use super::*;

/// The storage has lost a part of what is in `files` of the directory of
/// `app`'s device, and a sync finds that out.
fn finds_damage(talk: &Talk, app: &App, files: &[&str]) {
    let stores = app.phone.place("matrix").0;
    for file in files {
        fs::write(stores.join(file), "?").unwrap();
    }
    let error = UsirError::new(ErrorKind::Internal, STORES_DAMAGED, "a store of the phone");
    talk.world
        .server
        .matrix()
        .fail_syncs(&app.login().device_id, Some(error));
}

/// Nobody has to do anything, and the user hears nothing of it.
#[tokio::test]
async fn a_talk_goes_on_when_a_sync_finds_damage() {
    let (talk, mut alice) = Talk::begins().await;
    let (world, device) = (&talk.world, alice.login().device_id);
    let before = talk.said(&alice).await;
    let mut states = alice.account.states();
    let shown = tokio::spawn(async move {
        let mut shown = Vec::new();
        while states.changed().await.is_ok() {
            let state = states.borrow_and_update();
            let (now, user) = (state.login.is_some(), state.to_the_user());
            shown.push((now, user.phase, user.reason));
        }
        shown
    });

    // The others go on meanwhile.
    let hears = async |alice: &App, what: &str| {
        talk.bob.writes(world, &talk.room, what).await;
        in_time(world, async || {
            talk.said(alice).await[1].last().is_some_and(|last| last == what)
        })
        .await;
    };

    finds_damage(&talk, &alice, &[FakeDevices::STATE]);
    hears(&alice, "Bob: still there?").await;
    talk.goes_on(&alice, "three").await;
    assert_eq!(alice.login().device_id, device);
    let after = talk.said(&alice).await;
    for (after, before) in after.iter().zip(&before) {
        assert_eq!(after[..before.len()], before[..], "nothing is there twice");
    }

    // A storage that goes on failing is not asked for everything each time.
    finds_damage(&talk, &alice, &[FakeDevices::STATE]);
    for _ in 0..20 {
        eventually(|| world.clock.pending_sleeps() > 0).await;
        world.clock.advance(Duration::from_secs(15));
        all_rest().await;
        assert!(alice.account.state().is_logged_in_as(&device));
    }
    world.clock.advance(Duration::from_secs(300));
    hears(&alice, "Bob: and now?").await;
    talk.goes_on(&alice, "four").await;

    alice = App::open(world, talk.closes(alice).await).await;
    assert_eq!(alice.login().device_id, device);
    talk.goes_on(&alice, "five").await;
    let signed_in = |with| (with, Phase::SignedIn, None);
    let mended = [signed_in(false), signed_in(true)];
    assert_eq!(shown.await.unwrap(), [mended, mended].concat());
}

/// Without its keys the phone has to become another device.
#[tokio::test]
async fn the_user_logs_in_again_when_the_keys_are_damaged() {
    let (talk, alice) = Talk::begins().await;
    let world = &talk.world;
    let (device, before) = (alice.login().device_id, talk.said(&alice).await);
    finds_damage(&talk, &alice, &[FakeDevices::STATE, FakeDevices::FILE]);
    let again = (Phase::ReadOnly, Some(Reason::LogInAgain));
    in_time(world, async || {
        stands(&alice.account) == again && alice.account.state().before_repair.is_none()
    })
    .await;
    assert_eq!(talk.said(&alice).await, before, "it is there to read");

    world.log_in(&alice.account, ALICE).await.unwrap();
    assert_ne!(alice.login().device_id, device);
    alice.shows(Connection::Connected).await;
    alice.recover(PASSWORD).await;
    talk.goes_on(&alice, "three").await;
}
