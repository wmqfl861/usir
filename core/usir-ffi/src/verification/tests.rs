// SPDX-License-Identifier: AGPL-3.0-only

//! What the app shows on two phones of an account that are side by side.

use std::time::Duration;

use usir_core::SystemClock;
use usir_types::error::codes;
use usir_types::{Clock, ErrorKind, UserId};

use super::*;
use crate::api::security::SecurityApi;
use crate::session::tests::{Phone, Screen, World};

const ALICE: &str = "alice@mail.test";

/// The phone that has the account, and a new one that has just logged in.
async fn two_phones(world: &World) -> [Phone; 2] {
    let [old, new] = [world.phone().await, world.phone().await];
    old.chats_as(world, ALICE).await;
    new.log_in(world, ALICE).await;
    [old, new]
}

/// `new` asks for the keys, and `old` shows that.
async fn ask(new: &Phone, old: &mut Screen<Vec<VerificationRequest>>) -> (Verification, VerificationRequest) {
    let asks = Verification::ask(&new.core).await.unwrap();
    let requests = old.shows(|requests| !requests.is_empty()).await;
    let [request] = <[_; 1]>::try_from(requests).unwrap();
    (asks, request)
}

fn compares(state: &VerificationState) -> bool {
    matches!(state, VerificationState::Compare { .. })
}

#[tokio::test]
async fn both_phones_show_the_same() {
    let world = World::new();
    let [old, new] = two_phones(&world).await;
    let user = UserId::new(new.core.user_id().unwrap());
    let device = new.core.account.state().login.unwrap().device_id;
    let mut requests = Screen::of(requests(&old.core));
    for (name, shown) in [(" ", None), ("Pixel", Some("Pixel"))] {
        world.matrix.describe_device(&user, &device, Some(name), None).unwrap();
        let (asks, request) = ask(&new, &mut requests).await;
        assert_eq!(
            (request.device_id.as_str(), request.device_name.as_deref()),
            (device.as_str(), shown)
        );
        drop(asks);
        requests.shows(Vec::is_empty).await;
    }

    let (asks, request) = ask(&new, &mut requests).await;
    let mut hers = Screen::of(asks.states());
    hers.shows(|state| *state == VerificationState::Waiting).await;
    let early = asks.confirm(true).await.unwrap_err();
    assert_eq!(early.code, codes::INVALID_INPUT);
    let answers = Verification::accept(&old.core, &request.request_id).await.unwrap();
    let mut his = Screen::of(answers.states());
    let compared = hers.shows(compares).await;
    assert_eq!(his.shows(compares).await, compared);
    let VerificationState::Compare { emoji } = compared else {
        unreachable!();
    };
    assert_eq!(emoji.len(), 7);
    answers.confirm(true).await.unwrap();
    his.shows(|state| *state == VerificationState::WaitingForOther).await;
    asks.confirm(true).await.unwrap();
    for screen in [hers, his] {
        assert_eq!(screen.ends().await, Some(VerificationState::Done));
    }
}

#[tokio::test]
async fn either_phone_can_end_it() {
    let world = World::new();
    let [old, new] = two_phones(&world).await;
    let mut requests = Screen::of(requests(&old.core));
    for (differed, how) in [(true, 0), (false, 1), (false, 2)] {
        let (asks, request) = ask(&new, &mut requests).await;
        let answers = Verification::accept(&old.core, &request.request_id).await.unwrap();
        let mut screens = [&asks, &answers].map(|phone| Screen::of(phone.states()));
        for screen in &mut screens {
            screen.shows(compares).await;
        }
        match how {
            0 => answers.confirm(false).await.unwrap(),
            1 => answers.cancel().await.unwrap(),
            // The app is done with it.
            _ => drop(answers),
        }
        for screen in screens {
            assert_eq!(screen.ends().await, Some(VerificationState::Ended { differed }));
        }
    }
}

#[tokio::test]
async fn the_app_hears_why_it_cannot_start() {
    let world = World::new();
    let nobody = SecurityApi::new(world.phone().await.core.clone());
    let refused = [
        nobody.start_verification().await.map(drop),
        nobody.accept_verification("1".to_owned()).await.map(drop),
        nobody.decline_verification("1".to_owned()).await,
    ];
    for result in refused {
        assert_eq!(result.unwrap_err().code, codes::NO_SESSION);
    }
    let [old, new] = two_phones(&world).await;
    let [old_api, new_api] = [&old, &new].map(|phone| SecurityApi::new(phone.core.clone()));
    let has_keys = old_api.start_verification().await.map(drop);
    assert_eq!(has_keys.unwrap_err().kind, ErrorKind::InvalidInput);
    let gone = old_api.accept_verification("1".to_owned()).await.map(drop);
    assert_eq!(gone.unwrap_err().kind, ErrorKind::NotFound);
    old_api.decline_verification("1".to_owned()).await.unwrap();
    drop(new_api.start_verification().await.unwrap());
    old.auth.log_out(true).await.unwrap();
    // Nobody waits for the server to hear of it.
    let server = new.core.account.state().login.unwrap().device.matrix;
    for _ in 0..2000 {
        if server.logged_in_devices().await.unwrap().len() == 1 {
            break;
        }
        SystemClock.sleep(Duration::from_millis(5)).await;
    }
    let alone = new_api.start_verification().await.map(drop);
    assert_eq!(alone.unwrap_err().kind, ErrorKind::NotFound);
}

#[test]
fn each_number_has_its_emoji() {
    for (number, symbol) in [
        (0, "\u{1f436}"),
        (16, "\u{1f333}"),
        (29, "\u{2764}\u{fe0f}"),
        (37, "\u{2602}\u{fe0f}"),
        (47, "\u{1f511}"),
        (63, "\u{1f4cc}"),
    ] {
        let expected = VerificationEmoji {
            symbol: symbol.to_owned(),
            number: number.into(),
        };
        assert_eq!(emoji_of(number), expected);
    }
}
