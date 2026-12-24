// SPDX-License-Identifier: AGPL-3.0-only

//! Login passphrases on phones with a fake server.

use std::time::Duration;

use usir_testkit::server_api::solve;
use usir_types::error::codes as error_codes;
use usir_types::error_codes::{USIR_AUTH_CODE_EXPIRED, USIR_AUTH_LOGIN_GUARD_INVALID, USIR_AUTH_LOGIN_GUARD_REQUIRED};
use usir_types::server_api::{CodeAddress, LoginMethod};
use usir_types::{Clock, ErrorKind, ServerApi};

use super::*;
use crate::account::{Phase, Reason};
use crate::test_phone::{ALICE, Phone, World, alices_phone, code_for, keys_phone, stands};

const MINUTE: Duration = Duration::from_secs(60);

fn mail() -> CodeAddress {
    CodeAddress::Email(ALICE.to_owned())
}

async fn set(logins: &Logins, passphrase: &str) -> Result<Option<Reauth>> {
    logins.set_login_guard(Zeroizing::new(passphrase.to_owned())).await
}

/// The user verifies once more, with another code.
async fn verify(world: &World, reauth: &Reauth) -> Result<()> {
    let code = code_for(world, reauth).await;
    reauth.verify_code(&code, None).await
}

/// What the server says to somebody who gets Alice's codes and gives this
/// passphrase.
async fn answer_to(world: &World, passphrase: Option<&str>) -> Result<(), String> {
    world.clock.advance(MINUTE);
    let api = world.server.api(None);
    let challenge = api.challenge(LoginMethod::Email).await.unwrap();
    let sent = api.send_code(&mail(), &solve(&challenge), None).await.unwrap();
    let code = world.server.last_code(&mail()).unwrap();
    let answer = api.verify_code(&sent.session, &code, passphrase).await;
    answer.map(drop).map_err(|refusal| refusal.code)
}

#[tokio::test]
async fn the_first_one_takes_nothing_but_the_login() {
    let world = World::new();
    let (_phone, _account, logins) = alices_phone(&world).await;
    let guard = logins.login_guard().await.unwrap();
    assert!(guard.available && !guard.enabled);
    assert_eq!(answer_to(&world, None).await, Ok(()));

    let refused = set(&logins, "short").await.err().unwrap();
    assert_eq!(refused.code, "M_WEAK_PASSWORD");
    assert!(!logins.login_guard().await.unwrap().enabled);
    assert!(set(&logins, "open sesame").await.unwrap().is_none());
    let guard = logins.login_guard().await.unwrap();
    assert!(guard.enabled && guard.set == Some(world.clock.now()));
    let refused = Err(USIR_AUTH_LOGIN_GUARD_REQUIRED.to_owned());
    assert_eq!(answer_to(&world, None).await, refused);
    assert_eq!(answer_to(&world, Some("open sesame")).await, Ok(()));
}

#[tokio::test]
async fn another_one_takes_a_verification() {
    let world = World::new();
    let (_phone, _account, logins) = alices_phone(&world).await;
    set(&logins, "open sesame").await.unwrap();
    // Nobody has to verify for one that the server does not take.
    let refused = set(&logins, "short").await.err().unwrap();
    assert_eq!(refused.code, "M_WEAK_PASSWORD");

    let reauth = set(&logins, "open barley").await.unwrap().unwrap();
    assert_eq!(answer_to(&world, Some("open sesame")).await, Ok(()));
    verify(&world, &reauth).await.unwrap();
    assert_eq!(answer_to(&world, Some("open barley")).await, Ok(()));
    let refused = Err(USIR_AUTH_LOGIN_GUARD_INVALID.to_owned());
    assert_eq!(answer_to(&world, Some("open sesame")).await, refused);
}

#[tokio::test]
async fn a_change_whose_answer_is_lost_takes_another_verification() {
    let world = World::new();
    let (_phone, _account, logins) = alices_phone(&world).await;
    set(&logins, "open sesame").await.unwrap();
    let reauth = set(&logins, "open barley").await.unwrap().unwrap();
    let code = code_for(&world, &reauth).await;
    // The one to the code arrives.
    world.server.lose_answer_after(1);
    let failed = reauth.verify_code(&code, None).await.unwrap_err();
    assert_eq!(failed.kind, ErrorKind::Network);
    let refused = reauth.verify_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_CODE_EXPIRED);
    verify(&world, &reauth).await.unwrap();
    assert_eq!(answer_to(&world, Some("open barley")).await, Ok(()));
}

#[tokio::test]
async fn it_goes_away_after_a_verification() {
    let world = World::new();
    let (_phone, _account, logins) = alices_phone(&world).await;
    assert!(logins.remove_login_guard().await.unwrap().is_none());
    set(&logins, "open sesame").await.unwrap();
    let reauth = logins.remove_login_guard().await.unwrap().unwrap();
    assert!(logins.login_guard().await.unwrap().enabled);
    let code = code_for(&world, &reauth).await;
    // This can be done twice.
    world.server.lose_answer_after(1);
    let failed = reauth.verify_code(&code, None).await.unwrap_err();
    assert_eq!(failed.kind, ErrorKind::Network);
    reauth.verify_code(&code, None).await.unwrap();
    assert!(!logins.login_guard().await.unwrap().enabled);
    assert_eq!(answer_to(&world, None).await, Ok(()));
}

#[tokio::test]
async fn an_account_without_codes_has_none() {
    let world = World::new();
    let (_phone, _account, logins) = keys_phone(&world).await;
    assert!(!logins.login_guard().await.unwrap().available);
    let refused = set(&logins, "open sesame").await.err().unwrap();
    assert_eq!(refused.code, error_codes::M_FORBIDDEN);
    assert!(logins.remove_login_guard().await.unwrap().is_none());
}

#[tokio::test]
async fn it_takes_a_login_that_counts() {
    let world = World::new();
    let phone = Phone::new(&world);
    let account = phone.open().await;
    let logins = phone.logins(&account);
    let refused = logins.login_guard().await.unwrap_err();
    assert_eq!(refused.code, error_codes::NO_SESSION);
    world.log_in(&account, ALICE).await.unwrap();
    // Another phone sets one, which logs this one out.
    let (_other_phone, other_account, other) = alices_phone(&world).await;
    assert_eq!(stands(&other_account).0, Phase::TakeoverPending);
    other_account.complete_takeover().await.unwrap();
    set(&other, "open sesame").await.unwrap();
    let refused = logins.login_guard().await.unwrap_err();
    assert!(refused.is_login_over());
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::DeviceGone)));
}
