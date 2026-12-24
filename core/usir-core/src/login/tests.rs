// SPDX-License-Identifier: AGPL-3.0-only

//! Logins on a phone with a fake server, from what the user types to the
//! account.

use usir_types::error_codes::{
    USIR_AUTH_CODE_EXPIRED, USIR_AUTH_CODE_INVALID, USIR_AUTH_INVITE_CODE_INVALID, USIR_AUTH_LOGIN_GUARD_INVALID,
    USIR_AUTH_LOGIN_GUARD_REQUIRED, USIR_AUTH_METHOD_DISABLED,
};
use usir_types::server_api::codes as server_codes;

use super::*;
use crate::account::{Phase, Reason};
use crate::test_phone::{ALICE, BOB, NAME, Phone, Then, World, by_mail, eventually, has_note, stands, take_note};

const MINUTE: Duration = Duration::from_secs(60);

fn mail(address: &str) -> CodeAddress {
    CodeAddress::Email(address.to_owned())
}

/// A phone without an account, and where it logs in.
async fn new_phone(world: &World) -> (Phone, Account, Logins) {
    let phone = Phone::new(world);
    let (account, logins) = start(world, &phone).await;
    (phone, account, logins)
}

/// The app starts on `phone`.
async fn start(world: &World, phone: &Phone) -> (Account, Logins) {
    let account = phone.open().await;
    let logins = Logins::new(&account, phone.edge.clone(), Arc::new(world.clock.clone()));
    (account, logins)
}

/// Has a code sent to `to`, one minute after the last one, and reads it.
async fn code_for(world: &World, logins: &Logins, to: &str) -> String {
    world.clock.advance(MINUTE);
    logins.send_code(NAME, &mail(to), None).await.unwrap();
    world.server.last_code(&mail(to)).unwrap()
}

/// A code of six digits that is none of `codes`.
fn wrong_code(codes: &[&String]) -> String {
    let mut others = (100_000..).map(|n: u32| n.to_string());
    others.find(|other| codes.iter().all(|code| *code != other)).unwrap()
}

/// Gives the account of `email` the login passphrase `passphrase`, on a
/// phone that has it for that long.
async fn protect(world: &World, email: &str, passphrase: &str) {
    let phone = Phone::new(world);
    let account = phone.open().await;
    world.log_in(&account, email).await.unwrap();
    let server = account.state().login.unwrap().server;
    server.set_login_guard(passphrase, None).await.unwrap();
    account.log_out(false).await.unwrap();
    phone.close(account).await;
}

#[tokio::test]
async fn a_code_signs_up_and_logs_in() {
    let world = World::new();
    let (_phone, account, logins) = new_phone(&world).await;
    let info = logins.server_info(&format!(" {} ", NAME.to_uppercase())).await.unwrap();
    assert_eq!(info.server_name, NAME);
    let check = logins.prepare_human_check(NAME, LoginMethod::Email).await.unwrap();
    check.solved().await.unwrap();
    assert!(check.tries() > 0 && check.average_tries() == 4);

    let typed = CodeAddress::Email(" alice\u{ff20}mail.test ".to_owned());
    let sent = logins.send_code(NAME, &typed, None).await.unwrap();
    assert_eq!((sent.valid_for, sent.resend_after), (10 * MINUTE, MINUTE));
    let code = world.server.last_code(&mail(ALICE)).unwrap();
    let typed = format!("{} {}", &code[..3], &code[3..]);
    let outcome = logins.log_in_with_code(&typed, None).await.unwrap();
    assert_eq!(outcome, LoginOutcome::NewAccount);
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert_eq!(account.login_identity().await.unwrap(), Some(by_mail(ALICE)));
    // That login is over.
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::InvalidInput);

    // The same address again, on another phone.
    let (_phone, other, logins) = new_phone(&world).await;
    let code = code_for(&world, &logins, ALICE).await;
    let outcome = logins.log_in_with_code(&code, None).await.unwrap();
    assert_eq!(outcome, LoginOutcome::ExistingAccount);
    assert_eq!(stands(&other), (Phase::TakeoverPending, None));
}

#[tokio::test]
async fn a_text_message_does_as_well() {
    let world = World::new();
    let (_phone, account, logins) = new_phone(&world).await;
    let typed = CodeAddress::Phone("+86 138-0013-8000".to_owned());
    logins.send_code(NAME, &typed, None).await.unwrap();
    let number = "+8613800138000".to_owned();
    let code = world.server.last_code(&CodeAddress::Phone(number.clone())).unwrap();
    logins.log_in_with_code(&code, None).await.unwrap();
    let identity = account.login_identity().await.unwrap();
    assert_eq!(identity, Some(LoginIdentity::Phone { number }));
}

#[tokio::test]
async fn every_code_for_the_address_counts_as_long_as_it_is_valid() {
    let world = World::new();
    let (_phone, _account, logins) = new_phone(&world).await;
    let first = code_for(&world, &logins, ALICE).await;
    let second = code_for(&world, &logins, ALICE).await;
    let wrong = wrong_code(&[&first, &second]);
    let tries = async |code: &str| {
        let refused = logins.log_in_with_code(code, None).await.unwrap_err();
        (refused.code, refused.params.unwrap_or_default().attempts_left)
    };
    let invalid = |left| (USIR_AUTH_CODE_INVALID.to_owned(), Some(left));
    assert_eq!(tries("12345").await, (USIR_AUTH_CODE_INVALID.to_owned(), None));
    assert_eq!(tries(&wrong).await, invalid(4));
    assert_eq!(tries(&wrong).await, invalid(3));
    // One more has all its tries.
    let third = code_for(&world, &logins, ALICE).await;
    let wrong = wrong_code(&[&first, &second, &third]);
    assert_eq!(tries(&wrong).await, invalid(4));

    // The first two have expired.
    world.clock.advance(10 * MINUTE - Duration::from_secs(1));
    if first != third {
        assert_eq!(tries(&first).await, invalid(3));
    }
    logins.log_in_with_code(&third, None).await.unwrap();

    let (_phone, _account, logins) = new_phone(&world).await;
    let first = code_for(&world, &logins, BOB).await;
    code_for(&world, &logins, BOB).await;
    logins.log_in_with_code(&first, None).await.unwrap();
}

#[tokio::test]
async fn codes_that_do_not_count_any_more_say_so() {
    let world = World::new();
    let (_phone, _account, logins) = new_phone(&world).await;
    let refused = logins.log_in_with_code("123456", None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::InvalidInput);

    let code = code_for(&world, &logins, ALICE).await;
    let wrong = wrong_code(&[&code]);
    for _ in 0..5 {
        logins.log_in_with_code(&wrong, None).await.unwrap_err();
    }
    // It has been guessed at too often.
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_CODE_EXPIRED);

    let code = code_for(&world, &logins, ALICE).await;
    world.clock.advance(10 * MINUTE);
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_CODE_EXPIRED);
    // The next one gets the user in.
    let code = code_for(&world, &logins, ALICE).await;
    logins.log_in_with_code(&code, None).await.unwrap();
}

#[tokio::test]
async fn the_login_passphrase_goes_with_the_code_that_was_right() {
    let world = World::new();
    protect(&world, ALICE, "open sesame").await;
    let (_phone, account, logins) = new_phone(&world).await;
    let first = code_for(&world, &logins, ALICE).await;
    let second = code_for(&world, &logins, ALICE).await;
    if first == second {
        return;
    }
    let refused = logins.log_in_with_code(&first, None).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_LOGIN_GUARD_REQUIRED);
    // More often than the second code could be wrong.
    for _ in 0..6 {
        let refused = logins.log_in_with_code(&first, Some("open")).await.unwrap_err();
        assert_eq!(refused.code, USIR_AUTH_LOGIN_GUARD_INVALID);
    }
    logins.log_in_with_code(&first, Some("open sesame")).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
}

#[tokio::test]
async fn the_same_code_goes_on_after_something_failed_on_the_phone() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    let code = code_for(&world, &logins, ALICE).await;
    phone.fail_at("open the stores");
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Internal);
    assert_eq!(stands(&account), (Phase::SignedOut, None));
    phone.drop_hook();
    // A code that the user mistypes now is asked about.
    let refused = logins.log_in_with_code(&wrong_code(&[&code]), None).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_CODE_EXPIRED);
    let outcome = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(outcome.code, USIR_AUTH_CODE_EXPIRED);

    let code = code_for(&world, &logins, ALICE).await;
    phone.fail_at("open the stores");
    logins.log_in_with_code(&code, None).await.unwrap_err();
    logins.log_in_with_code(&code, None).await.unwrap_err();
    phone.drop_hook();
    logins.log_in_with_code(&code, None).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
}

#[tokio::test]
async fn an_answer_that_is_lost_takes_another_code_at_most() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    // The answer to the code itself: the server has used it up.
    let code = code_for(&world, &logins, ALICE).await;
    world.server.lose_next_answer();
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Network);
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_CODE_EXPIRED);

    // The one to the login after it.
    let code = code_for(&world, &logins, ALICE).await;
    let server = world.server.clone();
    phone.set_hook(move |step| {
        if step.starts_with("have put archive.") {
            server.lose_next_answer();
        }
        Then::GoOn
    });
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Network);
    phone.drop_hook();
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_CODE_EXPIRED);
    assert_eq!(stands(&account), (Phase::SignedOut, None));

    let code = code_for(&world, &logins, ALICE).await;
    let outcome = logins.log_in_with_code(&code, None).await.unwrap();
    assert_eq!(outcome, LoginOutcome::ExistingAccount);
    // The device whose login got lost was this phone too.
    assert_eq!(stands(&account), (Phase::SignedIn, None));
}

#[tokio::test]
async fn a_puzzle_is_solved_once_for_each_time_it_is_used_up() {
    let world = World::new();
    world.server.set_info(|info| info.invite_code_required = true);
    world.server.add_invite_code("welcome", 1);
    let (_phone, _account, logins) = new_phone(&world).await;
    let check = logins.prepare_human_check(NAME, LoginMethod::Email).await.unwrap();
    let again = async |method| logins.prepare_human_check(NAME, method).await.unwrap();
    assert!(again(LoginMethod::Email).await.is(&check));

    // It waits as long as the server has not used it up.
    let refused = logins.send_code(NAME, &mail("alice"), None).await.unwrap_err();
    assert_eq!(refused.code, codes::ADDRESS_INVALID);
    let refused = logins.send_code(NAME, &mail(ALICE), Some("hello")).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_INVITE_CODE_INVALID);
    world.server.set_reachable(false);
    let refused = logins.send_code(NAME, &mail(ALICE), None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Network);
    world.server.set_reachable(true);
    assert!(again(LoginMethod::Email).await.is(&check));
    logins.send_code(NAME, &mail(ALICE), Some(" ")).await.unwrap();
    let next = again(LoginMethod::Email).await;
    assert!(!next.is(&check));

    // One a minute: that one is gone as well.
    let refused = logins.send_code(NAME, &mail(ALICE), None).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_DELIVERY_LIMIT_EXCEEDED);
    assert!(!again(LoginMethod::Email).await.is(&next));

    // The server took it, and the phone does not know: it solves another.
    world.clock.advance(MINUTE);
    world.server.lose_next_answer();
    logins.send_code(NAME, &mail(ALICE), None).await.unwrap_err();
    world.clock.advance(MINUTE);
    logins.send_code(NAME, &mail(ALICE), Some("welcome")).await.unwrap();
    let code = world.server.last_code(&mail(ALICE)).unwrap();
    logins.log_in_with_code(&code, None).await.unwrap();
}

#[tokio::test]
async fn a_puzzle_is_for_one_server_and_one_method_and_expires() {
    let world = World::new();
    let (_phone, _account, logins) = new_phone(&world).await;
    let mails = logins.prepare_human_check(NAME, LoginMethod::Email).await.unwrap();
    mails.solved().await.unwrap();
    let texts = logins.prepare_human_check(NAME, LoginMethod::Phone).await.unwrap();
    assert!(!texts.is(&mails));
    texts.solved().await.unwrap();
    world.clock.advance(10 * MINUTE);
    let later = logins.prepare_human_check(NAME, LoginMethod::Phone).await.unwrap();
    assert!(!later.is(&texts));

    world
        .server
        .set_info(|info| info.login_methods.retain(|method| *method != LoginMethod::Email));
    world
        .server
        .set_info(|info| info.sign_up_methods.retain(|method| *method != LoginMethod::Email));
    let refused = logins
        .prepare_human_check(NAME, LoginMethod::Email)
        .await
        .err()
        .unwrap();
    assert_eq!(refused.code, USIR_AUTH_METHOD_DISABLED);
}

#[tokio::test]
async fn nobody_works_on_a_puzzle_for_ever() {
    let world = World::new();
    // No phone solves that.
    world.server.set_difficulty(60);
    let (_phone, _account, logins) = new_phone(&world).await;
    let check = logins.prepare_human_check(NAME, LoginMethod::Email).await.unwrap();
    eventually(|| check.tries() > 0 && world.clock.pending_sleeps() == 1).await;
    world.clock.advance(3 * MINUTE);
    let refused = check.solved().await.unwrap_err();
    assert_eq!(refused.code, server_codes::SERVER_UNSUPPORTED);

    // The user goes back before it is solved.
    let next = logins.prepare_human_check(NAME, LoginMethod::Email).await.unwrap();
    assert!(!next.is(&check));
    next.stop();
    let another = logins.prepare_human_check(NAME, LoginMethod::Email).await.unwrap();
    assert!(!another.is(&next));
    assert_eq!(next.solved().await.unwrap_err().kind, ErrorKind::Cancelled);

    // Or chooses another way to log in.
    world.server.set_difficulty(1);
    let texts = logins.prepare_human_check(NAME, LoginMethod::Phone).await.unwrap();
    assert_eq!(another.solved().await.unwrap_err().kind, ErrorKind::Cancelled);
    texts.solved().await.unwrap();
    texts.stop();
    texts.solved().await.unwrap();
    eventually(|| world.clock.pending_sleeps() == 0).await;
}

#[tokio::test]
async fn another_address_starts_another_login() {
    let world = World::new();
    let (_phone, account, logins) = new_phone(&world).await;
    let alices = code_for(&world, &logins, ALICE).await;
    // One that the server does not take does not count.
    logins.send_code(NAME, &mail("bob"), None).await.unwrap_err();
    // She has typed her code in, and somebody goes back to log Bob in.
    let hers = logins.state().under_way.clone().unwrap();
    let busy = hers.progress.lock().await;
    let logging_in = tokio::spawn({
        let logins = logins.clone();
        let code = alices.clone();
        async move { logins.log_in_with_code(&code, None).await }
    });
    let bobs = code_for(&world, &logins, BOB).await;
    drop(busy);
    let refused = logging_in.await.unwrap().unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Cancelled);
    assert_eq!(stands(&account), (Phase::SignedOut, None));
    logins.log_in_with_code(&bobs, None).await.unwrap();
    assert_eq!(account.login_identity().await.unwrap(), Some(by_mail(BOB)));
}

#[tokio::test]
async fn only_the_account_that_is_here_gets_in_again() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    let code = code_for(&world, &logins, ALICE).await;
    logins.log_in_with_code(&code, None).await.unwrap();
    take_note(&account).await;
    // Nobody logs in while somebody is.
    let code = code_for(&world, &logins, BOB).await;
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::InvalidInput);

    account.log_out(true).await.unwrap();
    drop(logins);
    phone.close(account).await;
    let (account, logins) = start(&world, &phone).await;
    let code = code_for(&world, &logins, BOB).await;
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, codes::OTHER_ACCOUNT);
    // The code has told the server who that is, so it is used up.
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::InvalidInput);
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LoggedOut)));
    let code = code_for(&world, &logins, ALICE).await;
    let outcome = logins.log_in_with_code(&code, None).await.unwrap();
    assert_eq!(outcome, LoginOutcome::ExistingAccount);
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(has_note(&account).await);
}
