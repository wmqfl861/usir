// SPDX-License-Identifier: AGPL-3.0-only

//! Phones on which the user logs in again, and what they still have of the
//! login before.

use std::num::NonZeroU32;
use std::pin::pin;
use std::slice;
use std::time::Duration;

use serde_json::json;

use super::*;
use crate::account::Phase;
use crate::test_phone::{
    ALICE, Phone, Then, World, code_for, devices_of, eventually, in_time, is_done_with_before, login_expires, stands,
    take_note,
};

const SIGNED_IN: (Phase, Option<Reason>) = (Phase::SignedIn, None);
const PENDING: (Phase, Option<Reason>) = (Phase::TakeoverPending, None);
const LOG_IN: (Phase, Option<Reason>) = (Phase::ReadOnly, Some(Reason::LogInAgain));
const GIVEN_UP: (Phase, Option<Reason>) = (Phase::ReadOnly, Some(Reason::TakeoverEnded));
const NONE: [DeviceId; 0] = [];

/// A phone that Alice is logged in on.
async fn alices_phone(world: &World) -> (Phone, Account) {
    let phone = Phone::new(world);
    let account = phone.open().await;
    world.log_in(&account, ALICE).await.unwrap();
    take_note(&account).await;
    (phone, account)
}

/// The same once she has to log in again, and the device that it was.
async fn to_log_in_again(world: &World) -> (Phone, Account, DeviceId) {
    let (phone, account) = alices_phone(world).await;
    let device = login_expires(world, &account).await;
    (phone, account, device)
}

/// Those that the phone of `account` takes keys over from.
async fn before(account: &Account) -> Vec<DeviceId> {
    let present = account.state().login.unwrap().device_id;
    account.devices_before(&present).await.unwrap()
}

/// The server cannot be reached any more once it has let the next login in.
fn goes_silent_after_the_login(world: &World, phone: &Phone) {
    let server = world.server.clone();
    phone.set_hook(move |step| {
        if step == "have logged in" {
            server.set_reachable(false);
        }
        Then::GoOn
    });
}

/// `account` gets on with what it does in the background, until it stands
/// `like` that.
async fn comes_to(world: &World, account: &Account, like: (Phase, Option<Reason>)) {
    let mut states = account.states();
    let mut comes = pin!(states.wait_for(|state| (state.phase, state.reason) == like));
    // It asks again every few minutes.
    for _ in 0..50 {
        tokio::select! {
            biased;
            come = &mut comes => return drop(come.unwrap()),
            () = eventually(|| world.clock.pending_sleeps() > 0) => {
                world.clock.advance_to_next();
            }
        }
    }
    panic!("it still stands like {:?}", stands(account));
}

#[tokio::test]
async fn the_login_before_stays_until_it_is_of_no_more_use() {
    let world = World::new();
    let (phone, mut account, old) = to_log_in_again(&world).await;
    world.log_in(&account, ALICE).await.unwrap();
    let new = account.state().login.unwrap().device_id;
    for _ in 0..2 {
        assert_eq!(stands(&account), SIGNED_IN);
        assert_eq!(before(&account).await, slice::from_ref(&old));
        // It is the one from before, with its keys.
        let device = account.open_before(&old).await.unwrap().unwrap();
        assert_eq!(device.matrix.session().unwrap().device_id, old);
        drop(device);
        // Nobody else gets anything from it.
        assert_eq!(account.devices_before(&old).await.unwrap(), NONE);
        assert!(account.open_before(&new).await.unwrap().is_none());
        assert_eq!(phone.places(), (1, 2, 3));
        phone.close(account).await;
        account = phone.open().await;
    }
    account.forget_before(&old).await.unwrap();
    assert_eq!(before(&account).await, NONE);
    assert!(account.open_before(&old).await.unwrap().is_none());
    eventually(|| phone.places() == (1, 1, 2)).await;
    phone.close(account).await;
    assert_eq!(stands(&phone.open().await), SIGNED_IN);
}

/// However often that happens before the phone gets to it.
#[tokio::test]
async fn several_logins_before_stay_the_latest_first() {
    let world = World::new();
    let (phone, account) = alices_phone(&world).await;
    let mut devices = Vec::new();
    for n in 1..=5 {
        devices.insert(0, login_expires(&world, &account).await);
        world.log_in(&account, ALICE).await.unwrap();
        devices.truncate(KEPT);
        assert_eq!(before(&account).await, devices);
        let stores = 1 + n.min(KEPT);
        eventually(|| phone.places() == (1, stores, 1 + stores)).await;
    }
    account.forget_before(&devices[1]).await.unwrap();
    let left = [devices[0].clone(), devices[2].clone()];
    assert_eq!(before(&account).await, left);
    assert_eq!(is_done_with_before(&account).await, left.map(|device| (device, true)));
    eventually(|| phone.places() == (1, 1, 2)).await;
}

/// Somebody removes the device of this phone, or the user logs out there. Who
/// logs in on it after that gets what every other phone would get.
#[tokio::test]
async fn nothing_stays_of_a_login_that_somebody_has_ended() {
    for reason in [Reason::DeviceGone, Reason::LoggedOut] {
        let world = World::new();
        let (phone, account) = alices_phone(&world).await;
        let login = account.state().login.unwrap();
        if reason == Reason::LoggedOut {
            account.log_out(true).await.unwrap();
        } else {
            login.device.matrix.log_out().await.unwrap();
            let refusal = login.server.takeover().await.unwrap_err();
            account.refused(&login.device_id, &refusal).await;
        }
        drop(login);
        assert_eq!(stands(&account), (Phase::ReadOnly, Some(reason)));
        world.log_in(&account, ALICE).await.unwrap();
        assert_eq!(stands(&account), SIGNED_IN);
        assert_eq!(before(&account).await, NONE, "{reason:?}");
        eventually(|| phone.places() == (1, 1, 2)).await;
    }
}

/// How far somebody else comes with the account of Alice on another phone,
/// after her login on this one has run out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Other {
    /// They have it.
    HasIt,
    /// They had it, and have logged out.
    HadIt,
    /// They would like to have it, and are not done with that.
    WantsIt,
    /// They have given that up.
    GaveUp,
}

impl Other {
    const ALL: [Self; 4] = [Self::HasIt, Self::HadIt, Self::WantsIt, Self::GaveUp];

    async fn comes(self, world: &World) -> (Phone, Account) {
        let phone = Phone::new(world);
        let account = phone.open().await;
        world.log_in(&account, ALICE).await.unwrap();
        assert_eq!(stands(&account), PENDING);
        if matches!(self, Self::HasIt | Self::HadIt) {
            account.complete_takeover().await.unwrap();
            assert_eq!(stands(&account), SIGNED_IN);
        }
        if matches!(self, Self::HadIt | Self::GaveUp) {
            account.log_out(false).await.unwrap();
            eventually(|| phone.written()["devices"] == json!([])).await;
        }
        (phone, account)
    }

    fn had_it(self) -> bool {
        matches!(self, Self::HasIt | Self::HadIt)
    }
}

/// The phone may have been in other hands since, or that one.
#[tokio::test]
async fn nothing_is_taken_over_when_another_phone_had_the_account_since() {
    for other in Other::ALL {
        for server_says in [true, false] {
            let what = format!("{other:?}, {server_says}");
            let world = World::new();
            let (phone, account, old) = to_log_in_again(&world).await;
            let _other = other.comes(&world).await;
            if !server_says {
                goes_silent_after_the_login(&world, &phone);
            }
            world.log_in(&account, ALICE).await.unwrap();
            phone.drop_hook();
            if !server_says {
                // Nobody had to be asked where the account has no other device.
                let expected = if other == Other::HadIt { SIGNED_IN } else { PENDING };
                assert_eq!(stands(&account), expected, "{what}");
                assert_eq!(before(&account).await, NONE, "{what}");
                world.server.set_reachable(true);
            }
            if other == Other::HasIt {
                // Its stores are of no more use, however this goes on.
                in_time(&world, eventually(|| phone.places() == (1, 1, 2))).await;
                assert_eq!(stands(&account), PENDING, "{what}");
                assert_eq!(before(&account).await, NONE, "{what}");
                account.complete_takeover().await.unwrap();
            }
            comes_to(&world, &account, SIGNED_IN).await;
            let expected = if other.had_it() { vec![] } else { vec![old] };
            assert_eq!(before(&account).await, expected, "{what}");
            let stores = 1 + expected.len();
            eventually(|| phone.places() == (1, stores, 1 + stores)).await;
        }
    }
}

/// Another phone has the account when the user logs in on this one, and logs
/// out before this one has heard of it.
#[tokio::test]
async fn nothing_is_taken_over_when_another_phone_has_just_gone() {
    let world = World::new();
    let (phone, account, _) = to_log_in_again(&world).await;
    let (_, other) = Other::HasIt.comes(&world).await;
    let devices = other.state().login.unwrap().device.matrix;
    goes_silent_after_the_login(&world, &phone);
    world.log_in(&account, ALICE).await.unwrap();
    phone.drop_hook();
    assert_eq!(stands(&account), PENDING);
    // It asks again after a while.
    eventually(|| world.clock.pending_sleeps() > 0).await;
    world.server.set_reachable(true);
    devices.log_out().await.unwrap();
    comes_to(&world, &account, SIGNED_IN).await;
    assert_eq!(before(&account).await, NONE);
    eventually(|| phone.places() == (1, 1, 2)).await;
}

/// The user does not wait until the phone has found out by itself that there is
/// no other one.
#[tokio::test]
async fn a_takeover_from_nobody_loses_nothing() {
    for server_says in [true, false] {
        let world = World::new();
        let (phone, account, old) = to_log_in_again(&world).await;
        goes_silent_after_the_login(&world, &phone);
        world.log_in(&account, ALICE).await.unwrap();
        phone.drop_hook();
        assert_eq!(stands(&account), PENDING);
        assert_eq!(before(&account).await, NONE);
        // The phone asks again by itself after a while.
        eventually(|| world.clock.pending_sleeps() > 0).await;
        world.server.set_reachable(true);
        if !server_says {
            world.server.lose_next_answer();
        }
        account.complete_takeover().await.unwrap();
        assert_eq!(stands(&account), SIGNED_IN);
        // There may have been one, for all that anybody knows.
        let expected = if server_says { vec![old] } else { vec![] };
        assert_eq!(before(&account).await, expected);
    }
}

/// The server says that there is no other phone, and then nothing more, whether
/// or not it still hears that this one has the account. The user need not do
/// anything about that.
#[tokio::test]
async fn who_is_alone_need_not_wait_for_the_end_of_the_takeover() {
    for (is_heard, is_closed) in [(true, false), (true, true), (false, false), (false, true)] {
        let what = format!("{is_heard}, {is_closed}");
        let world = World::new();
        let (phone, mut account, old) = to_log_in_again(&world).await;
        let server = world.server.clone();
        phone.set_hook(move |step| {
            if step == "have logged in" {
                // The first answer is the list of the devices. The phone asks
                // again as soon as it is logged in.
                server.lose_answer_after(1);
                let requests = if is_heard { 2 } else { 1 };
                server.set_unreachable_after(NonZeroU32::new(requests).unwrap());
            }
            Then::GoOn
        });
        world.log_in(&account, ALICE).await.unwrap();
        phone.drop_hook();
        assert_eq!(stands(&account), PENDING, "{what}");
        assert_eq!(before(&account).await, slice::from_ref(&old), "{what}");
        world.server.set_reachable(true);
        if is_closed {
            phone.close(account).await;
            account = phone.open().await;
        }
        comes_to(&world, &account, SIGNED_IN).await;
        assert_eq!(before(&account).await, [old], "{what}");
        assert_eq!(devices_of(&account.state().login.unwrap()).await.len(), 1, "{what}");
    }
}

/// A new login that comes to nothing leaves everything as it was.
#[tokio::test]
async fn a_takeover_that_ends_keeps_the_logins_from_before() {
    for user_gives_up in [true, false] {
        let world = World::new();
        let (phone, account, old) = to_log_in_again(&world).await;
        goes_silent_after_the_login(&world, &phone);
        world.log_in(&account, ALICE).await.unwrap();
        phone.drop_hook();
        assert_eq!(stands(&account), PENDING);
        if user_gives_up {
            account.log_out(true).await.unwrap();
        } else {
            // The server has not heard of this phone for too long.
            world.clock.advance(Duration::from_secs(60 * 60));
        }
        world.server.set_reachable(true);
        comes_to(&world, &account, GIVEN_UP).await;
        world.log_in(&account, ALICE).await.unwrap();
        comes_to(&world, &account, SIGNED_IN).await;
        assert_eq!(before(&account).await, [old], "{user_gives_up}");
        eventually(|| phone.places() == (1, 2, 3)).await;
    }
}

/// The user leaves the account, and nothing of it stays but the messages that
/// they want to keep.
#[tokio::test]
async fn whoever_leaves_takes_the_logins_from_before_along() {
    for keep in [true, false] {
        for deletes in [true, false] {
            let world = World::new();
            let (phone, account, _) = to_log_in_again(&world).await;
            world.log_in(&account, ALICE).await.unwrap();
            assert_eq!(phone.places(), (1, 2, 3));
            if deletes {
                let logins = phone.logins(&account);
                let reauth = logins.delete_account(keep).await.unwrap().unwrap();
                let code = code_for(&world, &reauth).await;
                reauth.verify_code(&code, None).await.unwrap();
            } else {
                account.log_out(keep).await.unwrap();
            }
            let messages = usize::from(keep);
            assert_eq!(phone.places(), (messages, 0, messages));
        }
    }
}

/// Its stores were damaged, and could not be mended because a request still
/// waited for its answer. The keys may be all right.
#[tokio::test]
async fn a_login_that_somebody_still_uses_is_not_lost() {
    let world = World::new();
    let (_phone, account) = alices_phone(&world).await;
    let used = account.state().login.unwrap();
    let old = used.device_id.clone();
    account.mend(&old);
    eventually(|| stands(&account) == LOG_IN).await;
    in_time(&world, world.log_in(&account, ALICE)).await.unwrap();
    assert_eq!(before(&account).await, slice::from_ref(&old));
    let refused = account.open_before(&old).await.err().unwrap();
    assert_eq!(
        (refused.code.as_str(), refused.is_retryable()),
        (archive_codes::BUSY, true)
    );
    drop(used);
    assert!(account.open_before(&old).await.unwrap().is_some());
}

/// The phone is stopped while the user logs in again, or while it throws away
/// what it does not need any more. Nothing is lost, and nothing is left over.
#[tokio::test]
async fn a_power_cut_loses_no_login_from_before() {
    let mut steps = Vec::new();
    loop {
        let world = World::new();
        let (phone, account, old) = to_log_in_again(&world).await;
        let logs_in = {
            let (world, account) = (world.clone(), account.clone());
            async move { world.log_in(&account, ALICE).await }
        };
        let Some((step, cut)) = phone.cut_off(steps.len(), logs_in).await else {
            break;
        };
        let account = cut.open().await;
        if stands(&account) != SIGNED_IN {
            assert_eq!(stands(&account), LOG_IN, "{step}");
            world.log_in(&account, ALICE).await.unwrap();
        }
        assert_eq!(stands(&account), SIGNED_IN, "{step}");
        assert_eq!(is_done_with_before(&account).await, [(old, true)], "{step}");
        eventually(|| cut.places() == (1, 1, 2)).await;
        steps.push(step);
    }
    assert!(steps.len() >= 5, "{steps:?}");

    let mut steps = Vec::new();
    loop {
        let world = World::new();
        let (phone, account, old) = to_log_in_again(&world).await;
        world.log_in(&account, ALICE).await.unwrap();
        let forgets = {
            let (phone, account) = (phone.edge.clone(), account.clone());
            async move {
                account.forget_before(&old).await?;
                // The stores go in the background.
                eventually(|| phone.secrets.names().len() == 2).await;
                Ok(())
            }
        };
        let Some((step, cut)) = phone.cut_off(steps.len(), forgets).await else {
            break;
        };
        let account = cut.open().await;
        assert_eq!(stands(&account), SIGNED_IN, "{step}");
        assert_eq!(before(&account).await, NONE, "{step}");
        eventually(|| cut.places() == (1, 1, 2)).await;
        steps.push(step);
    }
    assert!(!steps.is_empty());
}
