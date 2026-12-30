// SPDX-License-Identifier: AGPL-3.0-only

//! Logins that go on after the app was closed.

use std::time::Duration;

use usir_types::error_codes::USIR_AUTH_LOGIN_GUARD_REQUIRED;
use usir_types::identity::MnemonicLanguage;
use usir_types::{ErrorKind, SecretStore};

use super::*;
use crate::account::{Account, Phase, Reason};
use crate::login::LoginOutcome;
use crate::test_phone::{ALICE, BOB, NAME, Phone, Then, World, by_mail, link_back, sign_in, stands};

const MINUTE: Duration = Duration::from_secs(60);
/// What passes when the app starts.
const START: Duration = Duration::from_millis(1);

fn mail(address: &str) -> CodeAddress {
    CodeAddress::Email(address.to_owned())
}

/// A phone without an account, and where it logs in.
async fn new_phone(world: &World) -> (Phone, Account, Logins) {
    let phone = Phone::new(world);
    let account = phone.open().await;
    let logins = phone.logins(&account);
    (phone, account, logins)
}

/// The system ends the app, and the user opens it again.
async fn restart(phone: &Phone, account: Account, logins: Logins) -> (Account, Logins) {
    drop(logins);
    phone.close(account).await;
    let account = phone.open().await;
    let logins = phone.logins(&account);
    (account, logins)
}

/// Has a code sent to `to`, and reads it.
async fn code_for(world: &World, logins: &Logins, to: &CodeAddress) -> String {
    world.clock.advance(MINUTE);
    logins.send_code(NAME, to, None).await.unwrap();
    world.server.last_code(to).unwrap()
}

/// Whether anything is written down.
fn is_kept(phone: &Phone) -> bool {
    phone.edge.secrets.names().iter().any(|name| name == NAME_OF_IT)
}

const NAME_OF_IT: &str = super::NAME;

/// Where the code of the login that is under way went.
async fn address(logins: &Logins) -> Option<CodeAddress> {
    match logins.under_way().await? {
        LoginUnderWay::Code { to, .. } => Some(to),
        LoginUnderWay::Service { .. } => panic!("the login is with a service"),
    }
}

#[tokio::test]
async fn a_code_still_counts_after_the_app_was_closed() {
    let world = World::new();
    world.server.add_invite_code("friends", 1);
    for (to, outcome) in [
        (mail(ALICE), LoginOutcome::NewAccount),
        (
            CodeAddress::Phone("+8613800138000".to_owned()),
            LoginOutcome::NewAccount,
        ),
        (mail(ALICE), LoginOutcome::ExistingAccount),
    ] {
        world.clock.advance(MINUTE);
        let (phone, account, logins) = new_phone(&world).await;
        assert!(logins.under_way().await.is_none());
        let invite_code = (outcome == LoginOutcome::NewAccount && to == mail(ALICE)).then_some("friends");
        logins.send_code(NAME, &to, invite_code).await.unwrap();
        let code = world.server.last_code(&to).unwrap();
        assert_eq!(phone.edge.secrets.access(NAME_OF_IT), Some(SecretAccess::WhileUnlocked));

        world.clock.advance(MINUTE / 2);
        let (account, logins) = restart(&phone, account, logins).await;
        let sent = |passed: Duration| LoginUnderWay::Code {
            server: NAME.to_owned(),
            to: to.clone(),
            invite_code: invite_code.map(str::to_owned),
            sent: CodeSent {
                valid_for: 10 * MINUTE - passed,
                resend_after: MINUTE.saturating_sub(passed),
            },
        };
        assert!(logins.under_way().await == Some(sent(MINUTE / 2 + START)));
        // The app can be closed as often as the system likes.
        world.clock.advance(MINUTE);
        let (account, logins) = restart(&phone, account, logins).await;
        assert!(logins.under_way().await == Some(sent(MINUTE * 3 / 2 + 2 * START)));
        assert_eq!(logins.log_in_with_code(&code, None).await.unwrap(), outcome);
        assert_eq!(account.login_identity().await.unwrap(), Some(identity_of(&to)));

        assert!(logins.under_way().await.is_none());
        assert!(!is_kept(&phone));
        account.log_out(false).await.unwrap();
    }
}

#[tokio::test]
async fn codes_from_before_and_after_add_up() {
    for which in 0..3 {
        let world = World::new();
        let (phone, account, logins) = new_phone(&world).await;
        let to = mail(ALICE);
        let first = code_for(&world, &logins, &to).await;
        let second = code_for(&world, &logins, &to).await;
        let (_account, logins) = restart(&phone, account, logins).await;
        assert_eq!(address(&logins).await.as_ref(), Some(&to));
        let third = code_for(&world, &logins, &to).await;
        let given = [first, second, third];
        logins.log_in_with_code(&given[which], None).await.unwrap();
        assert!(!is_kept(&phone));
    }
}

#[tokio::test]
async fn the_login_passphrase_is_asked_for_once_more() {
    let world = World::new();
    {
        let phone = Phone::new(&world);
        let account = phone.open().await;
        world.log_in(&account, ALICE).await.unwrap();
        let server = account.state().login.unwrap().server;
        server.set_login_guard("open sesame", None).await.unwrap();
        account.log_out(false).await.unwrap();
    }
    let (phone, account, logins) = new_phone(&world).await;
    let code = code_for(&world, &logins, &mail(ALICE)).await;
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_LOGIN_GUARD_REQUIRED);
    // What the user has given for it is not written down.
    logins.log_in_with_code(&code, Some("open it")).await.unwrap_err();
    let kept = phone.edge.secrets.get(NAME_OF_IT).await.unwrap().unwrap();
    let kept = str::from_utf8(kept.expose()).unwrap();
    assert!(kept.contains(ALICE) && !kept.contains(&code) && !kept.contains("open it"));

    let (account, logins) = restart(&phone, account, logins).await;
    assert_eq!(address(&logins).await, Some(mail(ALICE)));
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_LOGIN_GUARD_REQUIRED);
    logins.log_in_with_code(&code, Some("open sesame")).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
}

#[tokio::test]
async fn the_answer_of_a_service_can_start_the_app() {
    for asks_first in [true, false] {
        let world = World::new();
        let (phone, account, logins) = new_phone(&world).await;
        let service = LoginService::Google;
        let prompt = logins.start_service_login(NAME, service).await.unwrap();
        let (account, logins) = restart(&phone, account, logins).await;
        let under_way = LoginUnderWay::Service {
            server: NAME.to_owned(),
            service,
            url: prompt.url.clone(),
        };
        if asks_first {
            assert!(logins.under_way().await == Some(under_way.clone()));
        }
        // Whoever cancels it there can go back to the same page.
        let failed = link_back(&prompt, "error=access_denied");
        assert!(logins.service_answered(failed).await.is_err());
        let hers = sign_in(&world, &prompt, service, ALICE);
        let answer = logins.service_answered(hers).await.unwrap().unwrap();
        assert_eq!(answer.email.as_deref(), Some(ALICE));
        assert!(logins.under_way().await == Some(under_way));
        logins.log_in_with_service(None, None).await.unwrap();
        assert_eq!(stands(&account), (Phase::SignedIn, None));
        assert!(!is_kept(&phone));
    }
}

/// Somebody has seen the link, and sends it once more with another account.
#[tokio::test]
async fn a_second_answer_counts_as_little_as_without_a_restart() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    let service = LoginService::Google;
    let prompt = logins.start_service_login(NAME, service).await.unwrap();
    let hers = sign_in(&world, &prompt, service, ALICE);
    assert!(logins.service_answered(hers).await.unwrap().is_some());
    let (_account, logins) = restart(&phone, account, logins).await;
    let theirs = sign_in(&world, &prompt, service, BOB);
    assert!(logins.service_answered(theirs).await.unwrap().is_none());
    assert!(logins.under_way().await.is_none());
}

#[tokio::test]
async fn the_latest_login_is_the_one_that_goes_on() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    let alices = code_for(&world, &logins, &mail(ALICE)).await;
    let bobs = code_for(&world, &logins, &mail(BOB)).await;
    let (account, logins) = restart(&phone, account, logins).await;
    assert_eq!(address(&logins).await, Some(mail(BOB)));
    if alices != bobs {
        logins.log_in_with_code(&alices, None).await.unwrap_err();
    }

    let service = LoginService::Apple;
    logins.start_service_login(NAME, service).await.unwrap();
    let (account, logins) = restart(&phone, account, logins).await;
    let is_apple =
        |login| matches!(login, Some(LoginUnderWay::Service { service, .. }) if service == LoginService::Apple);
    assert!(is_apple(logins.under_way().await));

    let code = code_for(&world, &logins, &mail(ALICE)).await;
    let (account, logins) = restart(&phone, account, logins).await;
    logins.under_way().await.unwrap();
    logins.log_in_with_code(&code, None).await.unwrap();
    assert_eq!(account.login_identity().await.unwrap(), Some(by_mail(ALICE)));
}

#[tokio::test]
async fn what_cannot_go_on_is_gone() {
    let world = World::new();
    // No code counts any more.
    let (phone, account, logins) = new_phone(&world).await;
    code_for(&world, &logins, &mail(ALICE)).await;
    world.clock.advance(10 * MINUTE - START - START);
    let (account, logins) = restart(&phone, account, logins).await;
    assert_eq!(address(&logins).await, Some(mail(ALICE)));
    world.clock.advance(START);
    assert!(logins.under_way().await.is_none());
    let (account, logins) = restart(&phone, account, logins).await;
    assert!(is_kept(&phone));
    assert!(logins.under_way().await.is_none());
    assert!(!is_kept(&phone));
    logins.log_in_with_code("123456", None).await.unwrap_err();

    // The same for Google and Apple.
    let service = LoginService::Google;
    let prompt = logins.start_service_login(NAME, service).await.unwrap();
    world.clock.advance(10 * MINUTE);
    let (account, logins) = restart(&phone, account, logins).await;
    let late = sign_in(&world, &prompt, service, ALICE);
    assert!(logins.service_answered(late).await.unwrap().is_none());
    assert!(!is_kept(&phone));

    // The user has made a key identity instead.
    code_for(&world, &logins, &mail(ALICE)).await;
    let key = account.create_key(NAME, MnemonicLanguage::English).await.unwrap();
    account.key_is_backed_up(key.user_id()).await.unwrap();
    logins.register_key(None).await.unwrap();
    assert!(!is_kept(&phone));
}

#[tokio::test]
async fn it_goes_on_where_the_account_logs_in_again() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    let code = code_for(&world, &logins, &mail(ALICE)).await;
    logins.log_in_with_code(&code, None).await.unwrap();
    account.log_out(true).await.unwrap();
    let code = code_for(&world, &logins, &mail(ALICE)).await;
    let (account, logins) = restart(&phone, account, logins).await;
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LoggedOut)));
    assert_eq!(address(&logins).await, Some(mail(ALICE)));
    logins.log_in_with_code(&code, None).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));

    // Not while somebody is logged in.
    code_for(&world, &logins, &mail(BOB)).await;
    let (_account, logins) = restart(&phone, account, logins).await;
    assert!(is_kept(&phone));
    assert!(logins.under_way().await.is_none());
    assert!(!is_kept(&phone));
}

#[tokio::test]
async fn whoever_logs_out_has_given_it_up() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    let code = code_for(&world, &logins, &mail(ALICE)).await;
    logins.log_in_with_code(&code, None).await.unwrap();
    logins.log_out(true).await.unwrap();
    for (keep_messages, phase) in [(true, Phase::ReadOnly), (false, Phase::SignedOut)] {
        let code = code_for(&world, &logins, &mail(ALICE)).await;
        assert!(is_kept(&phone));
        logins.log_out(keep_messages).await.unwrap();
        assert_eq!(account.state().phase, phase);
        assert!(!is_kept(&phone));
        assert!(logins.under_way().await.is_none());
        logins.log_in_with_code(&code, None).await.unwrap_err();
    }
}

#[tokio::test]
async fn a_phone_that_cannot_keep_it_goes_on_without() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    code_for(&world, &logins, &mail(ALICE)).await;
    phone.fail_at("put login");
    let code = code_for(&world, &logins, &mail(BOB)).await;
    // Better none than the wrong one.
    assert!(!is_kept(&phone));
    phone.drop_hook();
    logins.log_in_with_code(&code, None).await.unwrap();
    account.log_out(false).await.unwrap();

    // The secure storage answers later, or never.
    code_for(&world, &logins, &mail(ALICE)).await;
    let (account, logins) = restart(&phone, account, logins).await;
    phone.edge.secrets.set_locked(true);
    assert!(logins.under_way().await.is_none());
    phone.fail_at("get login");
    phone.edge.secrets.set_locked(false);
    assert!(logins.under_way().await.is_none());
    phone.drop_hook();
    assert_eq!(address(&logins).await, Some(mail(ALICE)));
    let (account, logins) = restart(&phone, account, logins).await;
    phone.edge.secrets.lose(NAME_OF_IT);
    assert!(logins.under_way().await.is_none());
    assert!(!is_kept(&phone));

    // Another version of the app has written it.
    let (mut account, mut logins) = (account, logins);
    for odd in [
        "",
        "{}",
        r#"{"v":2}"#,
        r#"{"v":1,"server":{"name":"a","url":"b"},"way":"other"}"#,
    ] {
        let odd = SecretBytes::new(odd.as_bytes().to_vec());
        phone.edge.put(NAME_OF_IT, odd).await.unwrap();
        (account, logins) = restart(&phone, account, logins).await;
        assert!(logins.under_way().await.is_none());
        assert!(!is_kept(&phone));
    }
}

/// The user asks for a code while the app still looks at what it had.
#[tokio::test]
async fn a_login_that_begins_meanwhile_stays() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    code_for(&world, &logins, &mail(ALICE)).await;
    let (_account, logins) = restart(&phone, account, logins).await;
    let go_on = Arc::new(tokio::sync::Notify::new());
    let until = Arc::clone(&go_on);
    phone.set_hook(move |step| match step {
        "get login" => Then::Wait(Arc::clone(&until)),
        _ => Then::GoOn,
    });
    let bob = mail(BOB);
    let (looked, sent) = tokio::join!(logins.under_way(), async {
        world.clock.advance(MINUTE);
        let sending = tokio::spawn({
            let (logins, bob) = (logins.clone(), bob.clone());
            async move { logins.send_code(NAME, &bob, None).await }
        });
        crate::test_phone::eventually(|| logins.state().under_way.is_some()).await;
        go_on.notify_one();
        sending.await.unwrap()
    });
    sent.unwrap();
    assert!(matches!(looked, Some(LoginUnderWay::Code { to, .. }) if to == bob));
    let code = world.server.last_code(&bob).unwrap();
    logins.log_in_with_code(&code, None).await.unwrap();
}

/// Whatever goes wrong with the storage is no reason to fail.
#[tokio::test]
async fn a_storage_that_does_not_delete_costs_nothing() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    let code = code_for(&world, &logins, &mail(ALICE)).await;
    phone.fail_at("delete login");
    logins.log_in_with_code(&code, None).await.unwrap();
    assert!(is_kept(&phone));
    phone.drop_hook();
    let (account, logins) = restart(&phone, account, logins).await;
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(logins.under_way().await.is_none());
    assert!(!is_kept(&phone));
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::InvalidInput);
}
