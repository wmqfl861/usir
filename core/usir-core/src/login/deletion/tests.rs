// SPDX-License-Identifier: AGPL-3.0-only

//! Accounts that are deleted from a phone with a fake server.

use std::time::Duration;

use futures::future::join;
use serde_json::{Value, json};
use usir_types::error::codes as error_codes;
use usir_types::error_codes::{USIR_AUTH_OWNS_COMMUNITIES, USIR_AUTH_REAUTH_INVALID};
use usir_types::{Clock, ErrorKind, Timestamp};

use super::*;
use crate::account::{LoginIdentity, NewPhone, Phase, Reason};
use crate::test_phone::{
    ALICE, Phone, World, alices_phone, code_for, delete_unheard, eventually, has_note, in_time, keys_phone,
    no_credential, stands, take_note,
};

const DELETED: (Phase, Option<Reason>) = (Phase::ReadOnly, Some(Reason::AccountDeleted));
const DEVICE_GONE: (Phase, Option<Reason>) = (Phase::ReadOnly, Some(Reason::DeviceGone));

/// The user confirms with a code that the account goes.
async fn confirm(world: &World, reauth: &Reauth) -> Result<()> {
    let code = code_for(world, reauth).await;
    in_time(world, reauth.verify_code(&code, None)).await
}

/// The user has confirmed that the account goes, and the request for it does
/// not get to the server.
async fn ask_in_vain(world: &World, account: &Account, keep_messages: bool) {
    world.server.set_reachable(false);
    let failed = in_time(world, account.delete(&no_credential(), keep_messages)).await;
    assert_eq!(failed.unwrap_err().kind, ErrorKind::Network);
    world.server.set_reachable(true);
    assert_eq!(stands(account), (Phase::SignedIn, None));
}

/// What the phone has written down about a deletion that nobody answered.
fn open_deletion(phone: &Phone) -> Value {
    phone.written()["account"]["device"]["deletion"].clone()
}

/// The phone hears from the server that it is logged out.
async fn hear(account: &Account) {
    let login = account.state().login.unwrap();
    let refusal = login.device.matrix.logged_in_devices().await.unwrap_err();
    account.refused(&login.device_id, &refusal).await;
}

/// Another phone gets the account of Alice.
async fn move_away(world: &World) {
    let (_phone, account, _) = alices_phone(world).await;
    account.complete_takeover().await.unwrap();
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
    assert_eq!(phone.written()["devices"], json!([]));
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

/// The server says at the next occasion that there is no such account.
#[tokio::test]
async fn it_was_the_user_who_did_it() {
    let world = World::new();
    let (_phone, account, _) = alices_phone(&world).await;
    let user_id = account.state().account.unwrap().user_id;
    ask_in_vain(&world, &account, true).await;
    account.deleted_at_server(&user_id).await.unwrap();
    assert_eq!(stands(&account), DELETED);
    account.log_out(true).await.unwrap();
    account.deleted_at_server(&user_id).await.unwrap();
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
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert_eq!((phone.places(), phone.written()), (places, written));

    // The user is still verified, and has given the communities away.
    world.server.set_owned_communities(&user_id, 0);
    world.server.set_reachable(false);
    let failed = in_time(&world, reauth.verify_code("", None)).await.unwrap_err();
    assert_eq!(failed.kind, ErrorKind::Network);
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert_eq!(phone.places(), places);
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
    delete_unheard(&world, 2, logins.delete_account(false)).await;
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(logins.delete_account(false).await.unwrap().is_none());
    assert_eq!(stands(&account), (Phase::SignedOut, None));
    assert_eq!((phone.places(), phone.key().await), ((0, 0, 0), None));

    // Nobody can be sent a code any more: on the same page the user only
    // tries again, and nobody asks them for one when they start again.
    for starts_again in [false, true] {
        let world = World::new();
        let (_phone, account, logins) = alices_phone(&world).await;
        let reauth = logins.delete_account(true).await.unwrap().unwrap();
        let code = code_for(&world, &reauth).await;
        delete_unheard(&world, 1, reauth.verify_code(&code, None)).await;
        assert_eq!(stands(&account), (Phase::SignedIn, None));
        if starts_again {
            assert!(logins.delete_account(false).await.unwrap().is_none());
            assert_eq!(stands(&account), (Phase::SignedOut, None));
        } else {
            reauth.verify_code("", None).await.unwrap();
            assert_eq!(stands(&account), DELETED);
        }
    }
}

/// The next request of the phone shows it, also when the app was closed.
#[tokio::test]
async fn the_phone_finds_out_when_it_is_done_already() {
    for (keep, is_closed) in [(false, false), (false, true), (true, false), (true, true)] {
        let world = World::new();
        let (phone, mut account, logins) = keys_phone(&world).await;
        take_note(&account).await;
        delete_unheard(&world, 2, logins.delete_account(keep)).await;
        drop(logins);
        if is_closed {
            phone.close(account).await;
            account = phone.open().await;
        }
        assert_eq!(stands(&account), (Phase::SignedIn, None));
        hear(&account).await;

        // Whoever does not see it on the page where they asked for it is
        // told.
        let (after, places) = match keep {
            true => (DELETED, (1, 0, 1)),
            false => ((Phase::SignedOut, Some(Reason::AccountDeleted)), (0, 0, 0)),
        };
        assert_eq!(
            (stands(&account), phone.places(), phone.key().await),
            (after, places, None)
        );
        phone.close(account).await;
        let account = phone.open().await;
        assert_eq!(stands(&account), after);
        assert_eq!(keep, account.state().archive.is_some() && has_note(&account).await);
    }
}

/// The page on which the user asked for it is still open when the phone finds
/// out.
#[tokio::test]
async fn trying_again_is_fine_when_the_phone_knows_already() {
    for starts_again in [false, true] {
        let world = World::new();
        let (phone, account, logins) = alices_phone(&world).await;
        let reauth = logins.delete_account(true).await.unwrap().unwrap();
        let code = code_for(&world, &reauth).await;
        delete_unheard(&world, 1, reauth.verify_code(&code, None)).await;
        hear(&account).await;
        assert_eq!(stands(&account), DELETED);
        if starts_again {
            // Without the messages this time.
            assert!(logins.delete_account(false).await.unwrap().is_none());
            assert_eq!(
                (stands(&account), phone.places()),
                ((Phase::SignedOut, None), (0, 0, 0))
            );
        } else {
            reauth.verify_code("", None).await.unwrap();
            assert_eq!(stands(&account), DELETED);
        }
    }
}

/// Whatever else ends the login leaves the messages here.
#[tokio::test]
async fn another_end_of_the_login_is_not_taken_for_it() {
    // The server has refused it.
    let world = World::new();
    let (phone, account, _) = alices_phone(&world).await;
    take_note(&account).await;
    let refused = account.delete(&no_credential(), false).await;
    assert_eq!(refused.unwrap_err().code, USIR_AUTH_REAUTH_INVALID);
    assert_eq!(open_deletion(&phone), Value::Null);
    move_away(&world).await;
    // Neither does it prove anything that this one does not count.
    let refused = account.delete(&no_credential(), false).await;
    assert_eq!(refused.unwrap_err().code, USIR_AUTH_REAUTH_INVALID);
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    hear(&account).await;
    assert_eq!(stands(&account), DEVICE_GONE);
    assert!(has_note(&account).await);

    // A phone was about to get the account.
    let world = World::new();
    let (_phone, account, _) = alices_phone(&world).await;
    take_note(&account).await;
    ask_in_vain(&world, &account, false).await;
    let new = NewPhone {
        device_id: usir_types::DeviceId::new("NEW"),
        name: None,
    };
    let device = account.state().login.unwrap().device_id;
    account.set_new_phone(&device, Some(new)).await;
    move_away(&world).await;
    hear(&account).await;
    assert_eq!(stands(&account), DEVICE_GONE);
    assert!(has_note(&account).await);

    // Everybody has to log in again.
    let world = World::new();
    let (_phone, account, _) = alices_phone(&world).await;
    take_note(&account).await;
    ask_in_vain(&world, &account, false).await;
    let user_id = account.state().account.unwrap().user_id;
    world.server.matrix().expire_logins(&user_id);
    hear(&account).await;
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LogInAgain)));
    assert!(has_note(&account).await);
}

/// The server still knows the phone minutes later: it has not done it, and
/// what ends the login after that is something else.
#[tokio::test]
async fn a_login_that_goes_on_has_not_been_deleted() {
    let world = World::new();
    let (phone, account, _) = alices_phone(&world).await;
    take_note(&account).await;
    let (written, device) = (phone.written(), account.state().login.unwrap().device_id);
    ask_in_vain(&world, &account, false).await;
    let open = open_deletion(&phone);
    let asked_at = Timestamp::from_millis(open["asked_at"].as_i64().unwrap());
    let after = |seconds| asked_at.saturating_add(Duration::from_secs(seconds));

    // The server may still be at it, or was not yet.
    world.clock.advance(Duration::from_secs(600));
    account
        .is_served(&device, asked_at.saturating_sub(Duration::from_secs(30)))
        .await;
    account.is_served(&device, after(299)).await;
    account.is_served(&usir_types::DeviceId::new("OTHER"), after(300)).await;
    assert_eq!(open_deletion(&phone), open);
    account.is_served(&device, after(300)).await;
    assert_eq!(phone.written(), written);

    // The same when nobody can tell any more how long ago it was.
    ask_in_vain(&world, &account, false).await;
    assert_ne!(open_deletion(&phone), Value::Null);
    world.clock.set(asked_at);
    account.is_served(&device, world.clock.now()).await;
    assert_eq!(phone.written(), written);

    move_away(&world).await;
    hear(&account).await;
    assert_eq!(stands(&account), DEVICE_GONE);
    assert!(has_note(&account).await);
}

/// The server takes the request, and then nothing comes from it.
#[tokio::test]
async fn nobody_waits_for_long() {
    let world = World::new();
    let (_phone, account, logins) = keys_phone(&world).await;
    world.server.lose_answer_after(2);
    let clock = &world.clock;
    let (failed, ()) = join(logins.delete_account(false), async {
        eventually(|| clock.pending_sleeps() == 2).await;
        world.server.set_slow_to_delete(true);
        let lost_at = clock.now();
        clock.advance_to_next();
        let given_up_at = clock.advance_to_next();
        assert_eq!(given_up_at, Some(lost_at.saturating_add(Duration::from_secs(30))));
    })
    .await;
    assert_eq!(failed.err().unwrap().kind, ErrorKind::Network);
    assert_eq!(stands(&account), (Phase::SignedIn, None));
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
        assert_eq!(steps.len(), if keep { 8 } else { 10 }, "{steps:?}");
    }
}
