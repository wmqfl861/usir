// SPDX-License-Identifier: AGPL-3.0-only

//! Accounts that are deleted from a phone with a fake server.

use std::pin::pin;

use futures::future::join;
use usir_types::ErrorKind;
use usir_types::error::codes as error_codes;
use usir_types::error_codes::USIR_AUTH_OWNS_COMMUNITIES;

use super::*;
use crate::account::{LoginIdentity, Phase, Reason};
use crate::test_phone::{ALICE, World, alices_phone, code_for, eventually, has_note, keys_phone, stands, take_note};

const DELETED: (Phase, Option<Reason>) = (Phase::ReadOnly, Some(Reason::AccountDeleted));

/// Does `action`, for which time passes whenever it waits for that.
async fn in_time<T>(world: &World, action: impl Future<Output = T>) -> T {
    let mut action = pin!(action);
    loop {
        tokio::select! {
            biased;
            done = &mut action => return done,
            () = eventually(|| world.clock.pending_sleeps() > 0) => {
                world.clock.advance_to_next();
            }
        }
    }
}

/// The user confirms with a code that the account goes.
async fn confirm(world: &World, reauth: &Reauth) -> Result<()> {
    let code = code_for(world, reauth).await;
    in_time(world, reauth.verify_code(&code, None)).await
}

/// Whether the server has let the owner of [`ALICE`] into an account that was
/// not there before.
async fn is_new_to_the_server(world: &World) -> bool {
    world.grant(ALICE).await.new_account
}

#[tokio::test]
async fn nothing_is_left_of_it_here_or_on_the_server() {
    let world = World::new();
    let (phone, account, logins) = alices_phone(&world).await;
    let reauth = logins.delete_account(false).await.unwrap().unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    confirm(&world, &reauth).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedOut, None));
    assert_eq!(phone.places(), (0, 0, 0));
    assert_eq!(phone.written()["devices"], serde_json::json!([]));
    assert!(is_new_to_the_server(&world).await);
}

#[tokio::test]
async fn the_messages_stay_when_the_user_keeps_them() {
    let world = World::new();
    let (phone, account, logins) = alices_phone(&world).await;
    take_note(&account).await;
    let reauth = logins.delete_account(true).await.unwrap().unwrap();
    confirm(&world, &reauth).await.unwrap();
    assert_eq!(stands(&account), DELETED);
    assert!(has_note(&account).await);
    assert!(is_new_to_the_server(&world).await);

    drop((logins, reauth));
    phone.close(account).await;
    let account = phone.open().await;
    assert_eq!(stands(&account), DELETED);
    assert!(has_note(&account).await);
    assert_eq!(phone.places(), (1, 0, 1));
}

#[tokio::test]
async fn the_key_of_a_key_identity_goes_with_it() {
    for keep in [false, true] {
        let world = World::new();
        let (phone, account, logins) = keys_phone(&world).await;
        take_note(&account).await;
        // Nobody asks the user for anything more.
        assert!(logins.delete_account(keep).await.unwrap().is_none());
        assert_eq!(phone.key().await, None);
        if keep {
            assert_eq!(stands(&account), DELETED);
            assert!(has_note(&account).await);
        } else {
            assert_eq!(stands(&account), (Phase::SignedOut, None));
            assert_eq!(phone.places(), (0, 0, 0));
        }
    }
}

#[tokio::test]
async fn an_answer_that_gets_lost_makes_no_difference() {
    let world = World::new();
    let (_phone, account, logins) = alices_phone(&world).await;
    let reauth = logins.delete_account(true).await.unwrap().unwrap();
    // The one to the code arrives.
    let code = code_for(&world, &reauth).await;
    world.server.lose_answer_after(1);
    in_time(&world, reauth.verify_code(&code, None)).await.unwrap();
    assert_eq!(stands(&account), DELETED);

    // The key identity signs, and the server answers to that twice.
    let world = World::new();
    let (_phone, account, logins) = keys_phone(&world).await;
    world.server.lose_answer_after(2);
    in_time(&world, logins.delete_account(true)).await.unwrap();
    assert_eq!(stands(&account), DELETED);
}

#[tokio::test]
async fn nothing_changes_as_long_as_the_server_has_not_done_it() {
    let world = World::new();
    let (phone, account, logins) = alices_phone(&world).await;
    take_note(&account).await;
    let (places, written) = (phone.places(), phone.written());
    let reauth = logins.delete_account(false).await.unwrap().unwrap();
    let user_id = account.state().account.unwrap().user_id;
    world.server.set_owned_communities(&user_id, 2);
    let refused = confirm(&world, &reauth).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_OWNS_COMMUNITIES);
    assert_eq!(refused.params.unwrap().count, Some(2));

    // The user is still verified, and has given the communities away.
    world.server.set_owned_communities(&user_id, 0);
    world.server.set_reachable(false);
    let failed = in_time(&world, reauth.verify_code("", None)).await.unwrap_err();
    assert_eq!(failed.kind, ErrorKind::Network);
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert_eq!((phone.places(), phone.written()), (places, written));
    assert!(has_note(&account).await);

    world.server.set_reachable(true);
    reauth.verify_code("", None).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedOut, None));
}

/// The server has done it, and the phone could not hear of that for a while.
#[tokio::test]
async fn the_user_tries_again_when_it_is_done_already() {
    let world = World::new();
    let (phone, account, logins) = keys_phone(&world).await;
    world.server.lose_answer_after(2);
    let (failed, ()) = join(logins.delete_account(false), async {
        for _ in 0..3 {
            eventually(|| world.clock.pending_sleeps() == 1).await;
            world.server.set_reachable(false);
            world.clock.advance_to_next();
        }
    })
    .await;
    let failed = failed.err().unwrap();
    assert_eq!(failed.kind, ErrorKind::Network);
    assert_eq!(stands(&account), (Phase::SignedIn, None));

    world.server.set_reachable(true);
    assert!(logins.delete_account(false).await.unwrap().is_none());
    assert_eq!(stands(&account), (Phase::SignedOut, None));
    assert_eq!(phone.places(), (0, 0, 0));
}

#[tokio::test]
async fn only_the_phone_that_has_the_account_deletes_it() {
    let world = World::new();
    let (_phone, account, logins) = alices_phone(&world).await;
    let (_new_phone, new_account, new_logins) = alices_phone(&world).await;
    assert_eq!(stands(&new_account), (Phase::TakeoverPending, None));
    let refused = new_logins.delete_account(true).await.err().unwrap();
    assert_eq!(refused.code, error_codes::NO_SESSION);

    // The new one gets it while the user of the old one is at it.
    let reauth = logins.delete_account(true).await.unwrap().unwrap();
    let code = code_for(&world, &reauth).await;
    new_account.complete_takeover().await.unwrap();
    account.log_out(true).await.unwrap();
    let refused = reauth.verify_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, error_codes::NO_SESSION);
    assert_eq!(stands(&new_account), (Phase::SignedIn, None));
    assert_eq!(
        new_account.login_identity().await.unwrap(),
        Some(LoginIdentity::Email {
            address: ALICE.to_owned()
        })
    );
}

#[tokio::test]
async fn a_power_cut_while_it_goes_leaves_nothing_behind() {
    for keep in [false, true] {
        let mut steps = Vec::new();
        loop {
            let world = World::new();
            let (phone, account, logins) = keys_phone(&world).await;
            take_note(&account).await;
            let delete = async move { logins.delete_account(keep).await.map(drop) };
            let Some((step, cut)) = phone.cut_off(steps.len(), delete).await else {
                break;
            };
            let account = cut.open().await;
            assert_eq!(cut.key().await, None, "{step}");
            if keep {
                assert_eq!(stands(&account), DELETED, "{step}");
                assert!(has_note(&account).await, "{step}");
                eventually(|| cut.places() == (1, 0, 1)).await;
            } else {
                assert_eq!(stands(&account), (Phase::SignedOut, None), "{step}");
                eventually(|| cut.places() == (0, 0, 0)).await;
            }
            steps.push(step);
        }
        assert_eq!(steps.len(), if keep { 4 } else { 6 }, "{steps:?}");
    }
}
