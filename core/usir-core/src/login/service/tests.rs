// SPDX-License-Identifier: AGPL-3.0-only

//! Logins with a Google or an Apple account on a phone with a fake server,
//! which knows what the two services say.

use std::pin::pin;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Notify;
use usir_types::error::codes as error_codes;
use usir_types::error_codes::USIR_AUTH_OIDC_TOKEN_INVALID;
use usir_types::server_api::{CodeAddress, FoundServer, LoginMethod, ServerAddress, ServerInfo, Servers};

use super::*;
use crate::account::{Account, Phase, Reason};
use crate::test_phone::{
    ALICE, BOB, Edge, NAME, Phone, Then, World, asked, googles_phone, has_note, link_back, sign_in, stands, take_note,
};

const GOOGLE: LoginService = LoginService::Google;
const APPLE: LoginService = LoginService::Apple;

/// A phone without an account, and where it logs in.
async fn new_phone(world: &World) -> (Phone, Account, Logins) {
    let phone = Phone::new(world);
    let account = phone.open().await;
    let logins = phone.logins(&account);
    (phone, account, logins)
}

/// Whose answer the user has come back with.
fn email(answer: Result<Option<ServiceAnswer>>) -> Option<String> {
    answer.unwrap().expect("a login that waits for it").email
}

/// How logging in with what came with a link fails.
async fn refusal(logins: &Logins, invite_code: Option<&str>) -> String {
    logins.log_in_with_service(None, invite_code).await.unwrap_err().code
}

#[tokio::test]
async fn the_page_in_the_browser_signs_up_and_logs_in() {
    for (service, person, address) in [(GOOGLE, ALICE, Some(ALICE)), (APPLE, "Alice", None)] {
        let world = World::new();
        let (_phone, account, logins) = new_phone(&world).await;
        let address = address.map(str::to_owned);
        for outcome in [LoginOutcome::NewAccount, LoginOutcome::ExistingAccount] {
            let prompt = logins.start_service_login(NAME, service).await.unwrap();
            assert_eq!(asked(&prompt, "nonce"), prompt.nonce);
            let back = sign_in(&world, &prompt, service, person);
            assert_eq!(email(logins.service_answered(back.clone()).await), address);
            // Nobody is logged in before the user has seen whose it is.
            assert_eq!(stands(&account).0, Phase::SignedOut);
            assert_eq!(logins.log_in_with_service(None, None).await.unwrap(), outcome);
            assert_eq!(stands(&account), (Phase::SignedIn, None));
            let identity = match service {
                GOOGLE => LoginIdentity::Google { email: address.clone() },
                APPLE => LoginIdentity::Apple { email: address.clone() },
            };
            assert_eq!(account.login_identity().await.unwrap(), Some(identity));
            // That is over: the same link does nothing any more.
            assert!(logins.service_answered(back).await.unwrap().is_none());
            let refused = logins.log_in_with_service(None, None).await.unwrap_err();
            assert_eq!(refused.kind, ErrorKind::InvalidInput);
            account.log_out(false).await.unwrap();
        }
    }
}

#[tokio::test]
async fn a_component_of_the_phone_does_as_well() {
    let world = World::new();
    let (_phone, account, _logins) = googles_phone(&world).await;
    let email = Some(ALICE.to_owned());
    let identity = account.login_identity().await.unwrap();
    assert_eq!(identity, Some(LoginIdentity::Google { email }));

    // It is the same account in the browser.
    let (_phone, other, logins) = new_phone(&world).await;
    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    email_of(&logins, sign_in(&world, &prompt, GOOGLE, ALICE)).await;
    let outcome = logins.log_in_with_service(None, None).await.unwrap();
    assert_eq!(outcome, LoginOutcome::ExistingAccount);
    assert_eq!(stands(&other), (Phase::TakeoverPending, None));
}

async fn email_of(logins: &Logins, back: OidcCallback) -> Option<String> {
    email(logins.service_answered(back).await)
}

#[tokio::test]
async fn only_the_first_answer_with_the_right_state_counts() {
    let world = World::new();
    let (_phone, account, logins) = new_phone(&world).await;
    let earlier = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    assert_ne!(asked(&earlier, "state"), asked(&prompt, "state"));
    let old = sign_in(&world, &earlier, GOOGLE, BOB);
    assert!(logins.service_answered(old).await.unwrap().is_none());
    let refused = logins.log_in_with_service(None, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::InvalidInput);

    // The user goes back there after they have cancelled.
    let cancelled = logins.service_answered(link_back(&prompt, "error=access_denied"));
    assert_eq!(cancelled.await.err().unwrap().code, codes::SERVICE_FAILED);
    let hers = sign_in(&world, &prompt, GOOGLE, ALICE);
    assert_eq!(email_of(&logins, hers).await.as_deref(), Some(ALICE));
    // Somebody has seen that link, and puts another answer into it.
    let theirs = sign_in(&world, &prompt, GOOGLE, BOB);
    assert!(logins.service_answered(theirs).await.unwrap().is_none());
    let failed = link_back(&prompt, "error=access_denied");
    assert!(logins.service_answered(failed).await.unwrap().is_none());
    logins.log_in_with_service(None, None).await.unwrap();
    let email = Some(ALICE.to_owned());
    let identity = account.login_identity().await.unwrap();
    assert_eq!(identity, Some(LoginIdentity::Google { email }));
}

#[tokio::test]
async fn another_way_to_log_in_takes_its_place() {
    let world = World::new();
    let (_phone, _account, logins) = new_phone(&world).await;
    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    let mail = CodeAddress::Email(ALICE.to_owned());
    // An address that no code can go to does not.
    let typo = CodeAddress::Email("alice".to_owned());
    logins.send_code(NAME, &typo, None).await.unwrap_err();
    assert!(
        email_of(&logins, sign_in(&world, &prompt, GOOGLE, ALICE))
            .await
            .is_some()
    );

    logins.send_code(NAME, &mail, None).await.unwrap();
    let refused = logins.log_in_with_service(None, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::InvalidInput);
    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    let refused = logins.log_in_with_code("123456", None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::InvalidInput);
    world.clock.advance(Duration::from_secs(60));
    logins.send_code(NAME, &mail, None).await.unwrap();
    let late = sign_in(&world, &prompt, GOOGLE, ALICE);
    assert!(logins.service_answered(late).await.unwrap().is_none());
}

/// The servers of a phone. The first one that it looks for is found late.
struct LateServers {
    edge: Arc<Edge>,
    until: Mutex<Option<Arc<Notify>>>,
}

#[async_trait]
impl Servers for LateServers {
    async fn find(&self, name: &str) -> Result<FoundServer> {
        let until = self.until.lock().unwrap().take();
        if let Some(until) = until {
            until.notified().await;
        }
        self.edge.find(name).await
    }

    fn open(&self, address: &ServerAddress, access_token: Option<&str>) -> Arc<dyn ServerApi> {
        self.edge.open(address, access_token)
    }
}

/// The user has gone back before the server has answered, and logs in in
/// another way.
#[tokio::test]
async fn a_late_beginning_does_not_take_the_place_of_a_later_one() {
    let mail = CodeAddress::Email(ALICE.to_owned());
    for with_code in [false, true] {
        let world = World::new();
        let phone = Phone::new(&world);
        let account = phone.open().await;
        let until = Arc::new(Notify::new());
        let servers = LateServers {
            edge: phone.edge.clone(),
            until: Mutex::new(Some(until.clone())),
        };
        let logins = Logins::new(&account, Arc::new(servers), Arc::new(world.clock.clone()));
        let mut google = pin!(logins.start_service_login(NAME, GOOGLE));
        assert!(futures::poll!(&mut google).is_pending());

        let apple = logins.start_service_login(NAME, APPLE).await.unwrap();
        if with_code {
            logins.send_code(NAME, &mail, None).await.unwrap();
        }
        until.notify_one();
        assert_eq!(google.await.err().unwrap().code, error_codes::CANCELLED);
        let outcome = if with_code {
            let code = world.server.last_code(&mail).unwrap();
            logins.log_in_with_code(&code, None).await
        } else {
            email_of(&logins, sign_in(&world, &apple, APPLE, "Alice")).await;
            logins.log_in_with_service(None, None).await
        };
        assert_eq!(outcome.unwrap(), LoginOutcome::NewAccount);
    }
}

#[tokio::test]
async fn the_same_answer_does_once_the_invite_code_is_right() {
    let world = World::new();
    world.server.set_info(|info| info.invite_code_required = true);
    world.server.add_invite_code("welcome", 1);
    let (_phone, _account, logins) = new_phone(&world).await;
    let check = logins.prepare_human_check(NAME, LoginMethod::Google).await.unwrap();
    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    email_of(&logins, sign_in(&world, &prompt, GOOGLE, ALICE)).await;
    assert_eq!(refusal(&logins, None).await, USIR_AUTH_INVITE_CODE_REQUIRED);
    assert_eq!(refusal(&logins, Some("hello")).await, USIR_AUTH_INVITE_CODE_INVALID);
    // One puzzle is enough for all of that.
    let waiting = logins.prepare_human_check(NAME, LoginMethod::Google).await.unwrap();
    assert!(waiting.is(&check));
    let outcome = logins.log_in_with_service(None, Some(" welcome ")).await.unwrap();
    assert_eq!(outcome, LoginOutcome::NewAccount);
}

#[tokio::test]
async fn an_answer_that_is_not_for_this_login_is_refused() {
    let world = World::new();
    let (_phone, _account, logins) = new_phone(&world).await;
    world
        .server
        .set_info(|info| info.login_methods.retain(|method| *method != LoginMethod::Apple));
    world
        .server
        .set_info(|info| info.sign_up_methods.retain(|method| *method != LoginMethod::Apple));
    let refused = logins.start_service_login(NAME, APPLE).await.err().unwrap();
    assert_eq!(refused.code, USIR_AUTH_METHOD_DISABLED);

    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    email_of(&logins, link_back(&prompt, "id_token=a.b.c")).await;
    assert_eq!(refusal(&logins, None).await, USIR_AUTH_OIDC_TOKEN_INVALID);
    let for_another = world.server.sign_in(GOOGLE, ALICE, "another nonce");
    let refused = logins.log_in_with_service(Some(&for_another), None).await;
    assert_eq!(refused.unwrap_err().code, USIR_AUTH_OIDC_NONCE_MISMATCH);

    // The user takes too long.
    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    email_of(&logins, sign_in(&world, &prompt, GOOGLE, ALICE)).await;
    world.clock.advance(Duration::from_secs(600));
    assert_eq!(refusal(&logins, None).await, USIR_AUTH_OIDC_NONCE_MISMATCH);
}

#[tokio::test]
async fn it_goes_on_after_something_failed_on_the_phone() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    email_of(&logins, sign_in(&world, &prompt, GOOGLE, ALICE)).await;
    world.server.set_reachable(false);
    let refused = logins.log_in_with_service(None, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Network);
    world.server.set_reachable(true);
    phone.fail_at("open the stores");
    let refused = logins.log_in_with_service(None, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Internal);
    phone.drop_hook();
    // The server has used the nonce up, and the phone has what it gave.
    logins.log_in_with_service(None, None).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
}

#[tokio::test]
async fn an_answer_of_the_server_that_is_lost_takes_another_visit_at_most() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    email_of(&logins, sign_in(&world, &prompt, GOOGLE, ALICE)).await;
    // The server asks for a puzzle and gives one, and the account is there.
    let server = world.server.clone();
    server.lose_answer_after(2);
    let refused = logins.log_in_with_service(None, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Network);
    assert_eq!(refusal(&logins, None).await, USIR_AUTH_OIDC_NONCE_MISMATCH);

    // The one to the login after it.
    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    email_of(&logins, sign_in(&world, &prompt, GOOGLE, ALICE)).await;
    phone.set_hook(move |step| {
        if step.starts_with("have put archive.") {
            server.lose_next_answer();
        }
        Then::GoOn
    });
    let refused = logins.log_in_with_service(None, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Network);
    phone.drop_hook();
    assert_eq!(refusal(&logins, None).await, USIR_AUTH_OIDC_NONCE_MISMATCH);
    assert_eq!(stands(&account), (Phase::SignedOut, None));

    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    email_of(&logins, sign_in(&world, &prompt, GOOGLE, ALICE)).await;
    let outcome = logins.log_in_with_service(None, None).await.unwrap();
    assert_eq!(outcome, LoginOutcome::ExistingAccount);
}

#[tokio::test]
async fn a_phone_with_an_account_does_not_make_another() {
    let world = World::new();
    let (_phone, account, logins) = googles_phone(&world).await;
    take_note(&account).await;
    account.log_out(true).await.unwrap();
    // Bob takes the wrong Google account, one that this server does not know,
    // whatever it says to those.
    let info = world.server.api(None).server_info().await.unwrap();
    let cases: [(fn(&mut ServerInfo), _); 4] = [
        (|_| {}, None),
        (|info| info.invite_code_required = true, None),
        (|_| {}, Some("wrong")),
        (|info| info.sign_up_methods.clear(), None),
    ];
    for (change, invite_code) in cases {
        world.server.set_info(change);
        let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
        email_of(&logins, sign_in(&world, &prompt, GOOGLE, BOB)).await;
        assert_eq!(refusal(&logins, invite_code).await, codes::OTHER_ACCOUNT);
        assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LoggedOut)));
        world.server.set_info(|now| *now = info.clone());
    }

    let (_other_phone, _, elsewhere) = new_phone(&world).await;
    let prompt = elsewhere.start_service_login(NAME, GOOGLE).await.unwrap();
    email_of(&elsewhere, sign_in(&world, &prompt, GOOGLE, BOB)).await;
    let outcome = elsewhere.log_in_with_service(None, None).await.unwrap();
    assert_eq!(outcome, LoginOutcome::NewAccount);
    // And then one that it does know.
    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    email_of(&logins, sign_in(&world, &prompt, GOOGLE, BOB)).await;
    assert_eq!(refusal(&logins, None).await, codes::OTHER_ACCOUNT);

    let prompt = logins.start_service_login(NAME, GOOGLE).await.unwrap();
    email_of(&logins, sign_in(&world, &prompt, GOOGLE, ALICE)).await;
    let outcome = logins.log_in_with_service(None, None).await.unwrap();
    assert_eq!(outcome, LoginOutcome::ExistingAccount);
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(has_note(&account).await);
}

#[test]
fn an_address_that_could_mislead_is_not_shown() {
    let token = |claims: &str| format!("e30.{}.c2ln", b64::encode(claims.as_bytes()));
    let shown = |claims: &str| email_in(&token(claims));
    assert_eq!(
        shown(r#"{"sub":"1","email":"a.b+c@mail.test"}"#).as_deref(),
        Some("a.b+c@mail.test")
    );
    for odd in [
        "alice",
        "@mail.test",
        r"alice@mail.test\nbob",
        r"\u202etset.liam@ecila",
        r"\u0430lice@mail.test",
        "ａlice@mail.test",
        "",
    ] {
        assert_eq!(shown(&format!(r#"{{"email":"{odd}"}}"#)), None, "{odd:?}");
    }
    for odd in ["{}", r#"{"email":null}"#, r#"{"email":7}"#, "[]", "no JSON"] {
        assert_eq!(shown(odd), None, "{odd:?}");
    }
    for odd in ["", "a.b.c", "e30", "e30.e30=.c2ln"] {
        assert_eq!(email_in(odd), None, "{odd:?}");
    }
}
