// SPDX-License-Identifier: AGPL-3.0-only

//! Second verifications on a phone with a fake server, for something that
//! fails when the test wants it to.

use std::sync::Mutex as Lock;
use std::time::Duration;

use usir_security::stored_key::{self, codes as key_codes};
use usir_testkit::clock::ManualClock;
use usir_types::crypto::CrossSigningReset;
use usir_types::error::codes as error_codes;
use usir_types::error_codes::{
    USIR_AUTH_CODE_EXPIRED, USIR_AUTH_CODE_INVALID, USIR_AUTH_LOGIN_GUARD_INVALID, USIR_AUTH_LOGIN_GUARD_REQUIRED,
    USIR_AUTH_OIDC_NONCE_MISMATCH, USIR_AUTH_REAUTH_WRONG_ACCOUNT,
};
use usir_types::identity::codes as identity_codes;
use usir_types::secret_store::codes as store_codes;
use usir_types::{Clock, CryptoGateway, ErrorKind, MasterKey};

use super::*;
use crate::account::{Account, Phase, Reason};
use crate::test_phone::{
    ALICE, BOB, KEY, World, alices_phone, by_mail, code_for, googles_phone, key_identity, keys_phone, sign_in, stands,
};

const MINUTE: Duration = Duration::from_secs(60);

/// What the user verifies for.
#[derive(Clone)]
struct Errand {
    scope: ReauthScope,
    /// The credentials that it was given, one each time.
    given: Arc<Lock<Vec<String>>>,
    /// What it fails with, the last one first.
    errors: Arc<Lock<Vec<UsirError>>>,
}

impl Errand {
    fn new(scope: ReauthScope) -> Self {
        Self {
            scope,
            given: Arc::default(),
            errors: Arc::default(),
        }
    }

    fn fail_with(&self, error: UsirError) {
        self.errors.lock().unwrap().push(error);
    }

    fn given(&self) -> Vec<String> {
        self.given.lock().unwrap().clone()
    }
}

#[async_trait]
impl Operation for Errand {
    fn scope(&self) -> ReauthScope {
        self.scope.clone()
    }

    async fn run(&self, credential: &ReauthCredential) -> Result<()> {
        self.given.lock().unwrap().push(credential.expose().to_owned());
        self.errors.lock().unwrap().pop().map_or(Ok(()), Err)
    }
}

/// How trying `code` fails.
async fn refusal(reauth: &Reauth, code: &str, login_guard: Option<&str>) -> String {
    reauth.verify_code(code, login_guard).await.unwrap_err().code
}

#[tokio::test]
async fn a_code_verifies_the_user_and_then_it_is_done() {
    let world = World::new();
    let (_phone, _account, logins) = alices_phone(&world).await;
    let errand = Errand::new(ReauthScope::LoginGuard);
    let reauth = logins.confirm(errand.clone()).await.unwrap().unwrap();
    assert_eq!(reauth.identity(), &by_mail(ALICE));
    let too_early = reauth.verify_code("123456", None).await.unwrap_err();
    assert_eq!(too_early.kind, ErrorKind::InvalidInput);

    world.clock.advance(MINUTE);
    let sent = reauth.send_code().await.unwrap();
    assert_eq!((sent.valid_for, sent.resend_after), (10 * MINUTE, MINUTE));
    let first = code_for(&world, &reauth).await;
    let second = code_for(&world, &reauth).await;
    let mut others = (100_000..).map(|n: u32| n.to_string());
    let wrong = others.find(|other| *other != first && *other != second).unwrap();
    assert_eq!(refusal(&reauth, &wrong, None).await, USIR_AUTH_CODE_INVALID);
    assert_eq!(errand.given().len(), 0);

    // The earlier one counts as well, and a space in it does not matter.
    let typed = format!("{} {}", &first[..3], &first[3..]);
    reauth.verify_code(&typed, None).await.unwrap();
    assert_eq!(errand.given().len(), 1);
    // It is not done twice.
    reauth.verify_code(&second, None).await.unwrap();
    assert_eq!(errand.given().len(), 1);
}

#[tokio::test]
async fn whoever_is_verified_stays_so_until_it_is_done() {
    let world = World::new();
    let (_phone, _account, logins) = alices_phone(&world).await;
    let errand = Errand::new(ReauthScope::LoginGuard);
    let reauth = logins.confirm(errand.clone()).await.unwrap().unwrap();
    let code = code_for(&world, &reauth).await;
    errand.fail_with(UsirError::network("no answer"));
    errand.fail_with(UsirError::not_found("not here"));
    assert_eq!(refusal(&reauth, &code, None).await, error_codes::NOT_FOUND);
    // The code is used up, and nobody asks for another one.
    assert_eq!(refusal(&reauth, "", None).await, error_codes::NETWORK);
    reauth.verify_code(&code, None).await.unwrap();
    let given = errand.given();
    assert_eq!(given.len(), 3);
    assert!(given.iter().all(|credential| *credential == given[0]));

    // But only for ten minutes.
    let errand = Errand::new(ReauthScope::LoginGuard);
    let reauth = logins.confirm(errand.clone()).await.unwrap().unwrap();
    let code = code_for(&world, &reauth).await;
    errand.fail_with(UsirError::network("no answer"));
    assert_eq!(refusal(&reauth, &code, None).await, error_codes::NETWORK);
    world.clock.advance(10 * MINUTE);
    assert_eq!(refusal(&reauth, &code, None).await, USIR_AUTH_CODE_EXPIRED);
    assert_eq!(errand.given().len(), 1);
}

#[tokio::test]
async fn the_user_starts_again_when_the_server_does_not_take_the_credential() {
    let world = World::new();
    let (_phone, _account, logins) = alices_phone(&world).await;
    for refused in [USIR_AUTH_REAUTH_INVALID, matrix_codes::REAUTH_REFUSED] {
        let errand = Errand::new(ReauthScope::LoginGuard);
        let reauth = logins.confirm(errand.clone()).await.unwrap().unwrap();
        let code = code_for(&world, &reauth).await;
        errand.fail_with(UsirError::new(ErrorKind::Forbidden, refused, "not this one"));
        assert_eq!(refusal(&reauth, &code, None).await, USIR_AUTH_CODE_EXPIRED);
        assert_eq!(refusal(&reauth, &code, None).await, USIR_AUTH_CODE_EXPIRED);
        assert_eq!(errand.given().len(), 1);
        let code = code_for(&world, &reauth).await;
        reauth.verify_code(&code, None).await.unwrap();
        let given = errand.given();
        assert!(given.len() == 2 && given[0] != given[1]);
    }
}

#[tokio::test]
async fn only_deleting_the_account_takes_the_login_passphrase_as_well() {
    let world = World::new();
    let (_phone, account, logins) = alices_phone(&world).await;
    let server = account.state().login.unwrap().server;
    server.set_login_guard("open sesame", None).await.unwrap();

    let errand = Errand::new(ReauthScope::Deactivate);
    let reauth = logins.confirm(errand.clone()).await.unwrap().unwrap();
    let code = code_for(&world, &reauth).await;
    assert_eq!(refusal(&reauth, &code, None).await, USIR_AUTH_LOGIN_GUARD_REQUIRED);
    let refused = refusal(&reauth, &code, Some("open")).await;
    assert_eq!(refused, USIR_AUTH_LOGIN_GUARD_INVALID);
    reauth.verify_code(&code, Some("open sesame")).await.unwrap();
    assert_eq!(errand.given().len(), 1);

    let errand = Errand::new(ReauthScope::LoginGuard);
    let reauth = logins.confirm(errand.clone()).await.unwrap().unwrap();
    let code = code_for(&world, &reauth).await;
    reauth.verify_code(&code, None).await.unwrap();
    assert_eq!(errand.given().len(), 1);
}

const GOOGLE: LoginService = LoginService::Google;

/// `person` goes to Google for `reauth`, and comes back with a link. How
/// verifying with that ends.
async fn go_to_google(world: &World, logins: &Logins, reauth: &Reauth, person: &str) -> Result<(), String> {
    let prompt = reauth.start_service().await.unwrap();
    let back = sign_in(world, &prompt, GOOGLE, person);
    let answer = logins.service_answered(back).await.unwrap().unwrap();
    assert_eq!(answer.email.as_deref(), Some(person));
    reauth.verify_with_service(None).await.map_err(|refusal| refusal.code)
}

#[tokio::test]
async fn the_google_account_verifies_its_user() {
    let world = World::new();
    let (_phone, _account, logins) = googles_phone(&world).await;
    let errand = Errand::new(ReauthScope::Deactivate);
    let reauth = logins.confirm(errand.clone()).await.unwrap().unwrap();
    let email = Some(ALICE.to_owned());
    assert_eq!(reauth.identity(), &LoginIdentity::Google { email });
    for refused in [
        reauth.send_code().await.err(),
        reauth.verify_code("123456", None).await.err(),
        reauth.verify_with_service(Some("a.b.c")).await.err(),
    ] {
        assert_eq!(refused.unwrap().kind, ErrorKind::InvalidInput);
    }

    // Another account there does not.
    let refused = go_to_google(&world, &logins, &reauth, BOB).await;
    assert_eq!(refused.unwrap_err(), USIR_AUTH_REAUTH_WRONG_ACCOUNT);
    // The user has to start again after that.
    let prompt = reauth.start_service().await.unwrap();
    reauth.start_service().await.unwrap();
    let late = world.server.sign_in(GOOGLE, ALICE, &prompt.nonce);
    let refused = reauth.verify_with_service(Some(&late)).await.unwrap_err();
    assert_eq!(refused.code, USIR_AUTH_OIDC_NONCE_MISMATCH);
    assert_eq!(errand.given().len(), 0);
    go_to_google(&world, &logins, &reauth, ALICE).await.unwrap();
    assert_eq!(errand.given().len(), 1);

    // With what a component of the phone gives as well.
    let reauth = logins.confirm(errand.clone()).await.unwrap().unwrap();
    let prompt = reauth.start_service().await.unwrap();
    let token = world.server.sign_in(GOOGLE, ALICE, &prompt.nonce);
    reauth.verify_with_service(Some(&token)).await.unwrap();
    assert_eq!(errand.given().len(), 2);
    // Nobody waits for a link once the page is closed.
    let reauth = logins.confirm(errand.clone()).await.unwrap().unwrap();
    let prompt = reauth.start_service().await.unwrap();
    drop(reauth);
    let back = sign_in(&world, &prompt, GOOGLE, ALICE);
    assert!(logins.service_answered(back).await.unwrap().is_none());
}

#[tokio::test]
async fn nobody_goes_to_google_twice_for_one_thing() {
    let world = World::new();
    let (_phone, _account, logins) = googles_phone(&world).await;
    let errand = Errand::new(ReauthScope::Deactivate);
    let reauth = logins.confirm(errand.clone()).await.unwrap().unwrap();
    errand.fail_with(UsirError::network("no answer"));
    let failed = go_to_google(&world, &logins, &reauth, ALICE).await;
    assert_eq!(failed.unwrap_err(), error_codes::NETWORK);
    reauth.verify_with_service(None).await.unwrap();
    let given = errand.given();
    assert!(given.len() == 2 && given[0] == given[1]);

    // Except when the server does not take the credential any more.
    let reauth = logins.confirm(errand.clone()).await.unwrap().unwrap();
    errand.fail_with(UsirError::new(
        ErrorKind::Forbidden,
        USIR_AUTH_REAUTH_INVALID,
        "not this one",
    ));
    let failed = go_to_google(&world, &logins, &reauth, ALICE).await;
    assert_eq!(failed.unwrap_err(), USIR_AUTH_OIDC_NONCE_MISMATCH);
    go_to_google(&world, &logins, &reauth, ALICE).await.unwrap();
    assert_eq!(errand.given().len(), 4);
}

#[tokio::test]
async fn an_account_that_somebody_deletes_meanwhile_is_gone() {
    let world = World::new();
    let (_phone, account, logins) = googles_phone(&world).await;
    // An Apple account without an address, as far as this phone knows.
    let user_id = account.state().account.unwrap().user_id;
    let reauth = Reauth {
        logins: logins.clone(),
        server: account.state().login.unwrap().server,
        user_id,
        identity: LoginIdentity::Apple { email: None },
        operation: Box::new(Errand::new(ReauthScope::Deactivate)),
        progress: Mutex::default(),
    };
    let deleted = || UsirError::new(ErrorKind::Forbidden, error_codes::M_USER_DEACTIVATED, "deleted");
    reauth.verified(world.clock.now(), Err(deleted())).await.err().unwrap();
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::AccountGone)));
}

/// Another identity for an account that has one.
struct NewIdentity {
    crypto: Arc<dyn CryptoGateway>,
    session: String,
}

impl NewIdentity {
    /// The keys are there, and the server asks for a verification.
    async fn new(account: &Account) -> (Self, MasterKey) {
        let crypto = account.state().login.unwrap().device.crypto;
        crypto.bootstrap_cross_signing().await.unwrap();
        let key = crypto.start_cross_signing_reset().await.unwrap();
        let reset = crypto.submit_cross_signing_reset().await.unwrap();
        let CrossSigningReset::NeedsReauth { uia_session } = reset else {
            panic!("the server asks for nothing");
        };
        let session = uia_session;
        (Self { crypto, session }, key)
    }
}

#[async_trait]
impl Operation for NewIdentity {
    fn scope(&self) -> ReauthScope {
        let session = self.session.clone();
        ReauthScope::MatrixUia { session }
    }

    async fn run(&self, credential: &ReauthCredential) -> Result<()> {
        self.crypto.finish_cross_signing_reset(credential).await
    }
}

async fn master_key(account: &Account) -> Option<MasterKey> {
    let crypto = account.state().login.unwrap().device.crypto;
    crypto.own_cross_signing().await.unwrap().master_key
}

#[tokio::test]
async fn it_does_for_what_matrix_itself_asks_about() {
    let world = World::new();
    let (_phone, account, logins) = alices_phone(&world).await;
    let (reset, key) = NewIdentity::new(&account).await;
    let reauth = logins.confirm(reset).await.unwrap().unwrap();
    let code = code_for(&world, &reauth).await;
    assert_ne!(master_key(&account).await.as_ref(), Some(&key));
    reauth.verify_code(&code, None).await.unwrap();
    assert_eq!(master_key(&account).await, Some(key));

    let (_phone, account, logins) = keys_phone(&world).await;
    let (reset, key) = NewIdentity::new(&account).await;
    assert!(logins.confirm(reset).await.unwrap().is_none());
    assert_eq!(master_key(&account).await, Some(key));
}

#[tokio::test]
async fn the_key_of_a_key_identity_signs() {
    let world = World::new();
    let (phone, account, logins) = keys_phone(&world).await;
    let errand = Errand::new(ReauthScope::Deactivate);
    assert!(logins.confirm(errand.clone()).await.unwrap().is_none());
    assert_eq!(errand.given().len(), 1);
    errand.fail_with(UsirError::network("no answer"));
    let failed = logins.confirm(errand.clone()).await.err().unwrap();
    assert_eq!(failed.kind, ErrorKind::Network);

    // Such an account has no login passphrase.
    let errand = Errand::new(ReauthScope::LoginGuard);
    let refused = logins.confirm(errand.clone()).await.err().unwrap();
    assert_eq!(refused.kind, ErrorKind::Unsupported);

    // The clock of the phone is wrong.
    let errand = Errand::new(ReauthScope::Deactivate);
    let clock = ManualClock::new(world.clock.now().saturating_add(11 * MINUTE));
    let elsewhen = Logins::new(&account, phone.edge.clone(), Arc::new(clock));
    let refused = elsewhen.confirm(errand.clone()).await.err().unwrap();
    assert_eq!(refused.code, key_codes::CLOCK_WRONG);

    // Nobody unlocks the phone, and then the key is gone.
    phone.edge.secrets.set_locked(true);
    let refused = logins.confirm(errand.clone()).await.err().unwrap();
    assert_eq!(refused.code, store_codes::LOCKED);
    phone.edge.secrets.set_locked(false);
    stored_key::delete(&*phone.edge, None).await.unwrap();
    let refused = logins.confirm(errand.clone()).await.err().unwrap();
    assert_eq!(refused.code, identity_codes::NO_KEY_IDENTITY);
    // Neither does another key.
    phone.put_key([8; 16]).await;
    let refused = logins.confirm(errand.clone()).await.err().unwrap();
    assert_eq!(refused.code, identity_codes::NO_KEY_IDENTITY);
    assert_ne!(key_identity(KEY), key_identity([8; 16]));
    assert_eq!(errand.given().len(), 0);
}

#[tokio::test]
async fn it_takes_a_login() {
    let world = World::new();
    let (_phone, account, logins) = alices_phone(&world).await;
    account.log_out(true).await.unwrap();
    let errand = Errand::new(ReauthScope::Deactivate);
    let refused = logins.confirm(errand).await.err().unwrap();
    assert_eq!(refused.code, error_codes::NO_SESSION);
}
