// SPDX-License-Identifier: AGPL-3.0-only

//! A new encryption identity for the account, while everything else goes on.

use usir_security::provider::{Concern, Recovery, ResetStarted, SetUp};
use usir_types::clock::timeout;
use usir_types::error::codes as error_codes;
use usir_types::identity::{DeclarationStatus, codes};
use usir_types::matrix::codes as matrix_codes;
use usir_types::{ErrorKind, IdentityProvider, MasterKey};

use super::modules::{self, TENTH, in_time, takes};
use super::security::Heard;
use super::standing::suspended;
use super::*;
use crate::SystemClock;
use crate::account::LoginIdentity;
use crate::login::Logins;
use crate::reauth::Reauth;
use crate::test_phone::{BOB, KEY, keys_phone};

/// What recovers the account before, and after.
const OLD: &str = "correct horse battery";
const SECOND: &str = "a kite above the harbour";
const NEW: &str = "seven boats at midnight";

/// What a new secret storage needs first of all, after the server has taken
/// the new identity.
const DEFAULT_KEY: &str = "m.secret_storage.default_key";

impl App {
    /// The app on a phone of Alice, who can recover the account.
    pub(super) async fn of_careful_alice(world: &World) -> Self {
        let app = Self::set_up(world, ALICE).await;
        app.online.set_recovery(OLD).await.unwrap();
        app
    }

    pub(super) fn logins(&self) -> Logins {
        self.phone.logins(&self.account)
    }

    /// The identity that this phone holds.
    pub(super) async fn holds(&self) -> MasterKey {
        let held = self.login().device.crypto.held_master_key().await;
        held.unwrap().unwrap()
    }

    /// The user starts over, and is to show that the account is theirs.
    pub(super) async fn starts_over(&self, secret: &str) -> Reauth {
        let started = self.online.reset_identity(&self.logins(), Some(secret)).await;
        started.unwrap().unwrap()
    }

    async fn refuses(&self, secret: Option<&str>) -> String {
        let refused = self.online.reset_identity(&self.logins(), secret).await;
        refused.err().unwrap().code
    }

    /// Whether the user of a new phone gets this identity there with `secret`.
    async fn comes_back_with(&self, world: &World, secret: &str) {
        let new = Self::open(world, Phone::new(world)).await;
        world.log_in(&new.account, ALICE).await.unwrap();
        new.shows(Connection::Connected).await;
        new.recover(secret).await;
        assert_eq!(new.holds().await, self.holds().await);
    }
}

/// Waits until the app has heard of another identity than the one `before`,
/// with which everything else is as it was.
#[track_caller]
fn is_another<'a>(heard: &'a Heard, before: &'a Security) -> impl Future<Output = ()> + 'a {
    heard.is(|now| {
        let same = Security {
            link: before.link.clone(),
            ..now.clone()
        };
        now.link.is_some() && now.link != before.link && same == *before
    })
}

#[tokio::test]
async fn a_regular_account_starts_over_once_the_user_is_verified() {
    let world = World::new();
    let app = App::of_careful_alice(&world).await;
    let heard = Heard::by(&app);
    heard.is(|now| now.recovery == Some(Recovery::Password)).await;
    let (before, held) = (heard.last(), app.holds().await);
    assert_eq!(app.refuses(None).await, error_codes::INVALID_INPUT);
    assert_eq!(
        app.refuses(Some("short")).await,
        usir_security::backup::codes::PASSWORD_WEAK
    );
    assert_eq!(app.refuses(Some(OLD)).await, codes::RECOVERY_SECRET_REUSED);

    let reauth = app.starts_over(NEW).await;
    let code = code_for(&world, &reauth).await;
    all_rest().await;
    assert_eq!((heard.last(), app.holds().await), (before.clone(), held.clone()));

    reauth.verify_code(&code, None).await.unwrap();
    assert_ne!(app.holds().await, held);
    is_another(&heard, &before).await;
    app.comes_back_with(&world, NEW).await;
}

/// Its key signs for it, and opens the new identity as well.
#[tokio::test]
async fn a_key_identity_starts_over_at_once() {
    let world = World::new();
    let (phone, account, _) = keys_phone(&world).await;
    phone.close(account).await;
    let app = App::open(&world, phone).await;
    let heard = Heard::by(&app);
    heard.is(|now| now.shows_qr_code).await;
    app.has_set_up(SetUp::Ready).await;
    let (before, held) = (heard.last(), app.holds().await);
    assert_eq!(app.refuses(Some(NEW)).await, error_codes::INVALID_INPUT);

    let started = app.online.reset_identity(&app.logins(), None).await;
    assert!(started.unwrap().is_none());
    let new = app.holds().await;
    assert_ne!(new, held);
    is_another(&heard, &before).await;
    // Others see it, and the declaration that goes with it, which this phone
    // publishes next.
    let bob = App::set_up(&world, BOB).await;
    let (user, others) = (app.modules().await.user_id, bob.modules().await.identity);
    let vouches = || async {
        let seen = others.check_contact(&user).await.unwrap();
        assert_eq!(seen.master_key.as_ref(), Some(&new));
        let declaration = seen.key_identity.unwrap().declaration;
        matches!(declaration, DeclarationStatus::Valid { .. })
    };
    in_time(&world, vouches).await;
}

/// The 12 words alone let the user in on another phone and open the key backup.
/// So no message from before is lost when they start over there, although this
/// phone has fetched nothing yet, and has not even heard of the rooms.
#[tokio::test]
async fn a_key_identity_that_starts_over_keeps_its_messages() {
    let world = World::new();
    let (phone, account, _) = keys_phone(&world).await;
    phone.close(account).await;
    let old = App::open(&world, phone).await;
    old.has_set_up(SetUp::Ready).await;
    let (message, held) = (old.write_message(&world).await, old.holds().await);

    let phone = Phone::new(&world);
    phone.put_key(KEY).await;
    let new = App::open(&world, phone).await;
    // Nothing syncs here.
    new.host.set_lifecycle(LifecycleState::Background);
    let (server, granted) = (world.address(), world.grant_key());
    new.account.enter(&server, &granted, &LoginIdentity::Key).await.unwrap();
    let logins = new.logins();
    let mut starting = Box::pin(new.online.reset_identity(&logins, None));
    let waits = timeout(&SystemClock, Duration::from_secs(1), &mut starting).await;
    assert!(waits.is_err());
    new.host.set_lifecycle(LifecycleState::Foreground);
    assert!(starting.await.unwrap().is_none());
    assert_ne!(new.holds().await, held);
    assert!(new.reads(&message).await);
}

/// The server would not let a key identity whose account is suspended declare
/// the new identity in its profile. A regular account declares nothing.
#[tokio::test]
async fn a_suspended_key_identity_cannot_start_over() {
    let world = World::new();
    let (phone, account, _) = keys_phone(&world).await;
    phone.close(account).await;
    let (keys, alice) = (App::open(&world, phone).await, App::of_careful_alice(&world).await);
    keys.has_set_up(SetUp::Ready).await;
    let (kept, held) = (keys.holds().await, alice.holds().await);
    keys.is_told(&world, Some(suspended(&world))).await;
    alice.is_told(&world, Some(suspended(&world))).await;
    assert_eq!(keys.refuses(None).await, error_codes::M_USER_SUSPENDED);
    assert_eq!(keys.holds().await, kept);

    let reauth = alice.starts_over(NEW).await;
    let code = code_for(&world, &reauth).await;
    reauth.verify_code(&code, None).await.unwrap();
    assert_ne!(alice.holds().await, held);

    keys.is_told(&world, None).await;
    let started = keys.online.reset_identity(&keys.logins(), None).await;
    assert!(started.unwrap().is_none());
    assert_ne!(keys.holds().await, kept);
}

/// Nothing brings the keys to a new phone. It starts over before it has the
/// account, and the phone before stays out.
#[tokio::test]
async fn a_new_phone_starts_over() {
    let world = World::new();
    let old = App::of_careful_alice(&world).await;
    let held = old.holds().await;
    let new = App::open(&world, Phone::new(&world)).await;
    let heard = Heard::by(&new);
    world.log_in(&new.account, ALICE).await.unwrap();
    heard.is(|now| now.encryption == Encryption::NotHeld).await;
    // Whoever remembers it brings the old identity here instead.
    assert_eq!(new.refuses(Some(OLD)).await, codes::RECOVERY_SECRET_REUSED);

    let reauth = new.starts_over(NEW).await;
    let code = code_for(&world, &reauth).await;
    reauth.verify_code(&code, None).await.unwrap();
    assert_eq!(stands(&new.account).0, Phase::TakeoverPending);
    assert_ne!(new.holds().await, held);
    let is_ready = |now: &Security| now.encryption == Encryption::Ready && now.shows_qr_code;
    heard
        .is(|now| is_ready(now) && now.recovery == Some(Recovery::Password))
        .await;
    let ready = heard.last();
    in_time(&world, async || {
        let mut now = old.online.security();
        now.next().await.unwrap().concerns == [Concern::IdentityReplaced]
    })
    .await;

    new.account.complete_takeover().await.unwrap();
    new.has_set_up(SetUp::Ready).await;
    all_rest().await;
    assert_eq!(heard.last(), ready);
    new.comes_back_with(&world, NEW).await;
}

/// A password that the account had may open an identity from before. No phone
/// takes one again: neither the one where the user set them all, nor a new one,
/// which has only ever seen the last.
#[tokio::test]
async fn no_password_of_before_will_do() {
    let world = World::new();
    let old = App::of_careful_alice(&world).await;
    old.online.set_recovery(SECOND).await.unwrap();
    let old = App::open(&world, old.close().await).await;
    old.has_set_up(SetUp::Ready).await;
    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    new.shows(Connection::Connected).await;
    new.recover(SECOND).await;
    for phone in [&old, &new] {
        for before in [OLD, SECOND] {
            assert_eq!(phone.refuses(Some(before)).await, codes::RECOVERY_SECRET_REUSED);
        }
    }

    let reauth = new.starts_over(NEW).await;
    let code = code_for(&world, &reauth).await;
    reauth.verify_code(&code, None).await.unwrap();
    for before in [OLD, SECOND] {
        let refused = new.online.set_recovery(before).await.unwrap_err();
        assert_eq!(refused.code, codes::RECOVERY_SECRET_REUSED);
    }
    new.online.set_recovery(NEW).await.unwrap();
    new.account.complete_takeover().await.unwrap();
    new.has_set_up(SetUp::Ready).await;
    new.comes_back_with(&world, NEW).await;
}

/// The user leaves the app to read the code, and what works for the account
/// ends meanwhile.
#[tokio::test]
async fn the_user_reads_the_code_somewhere_else() {
    let world = World::new();
    let app = App::of_careful_alice(&world).await;
    let held = app.holds().await;
    let reauth = app.starts_over(NEW).await;
    let code = code_for(&world, &reauth).await;
    let rests = takes(&world, TENTH, app.online.resting.rest()).await.0.unwrap();
    let refused = reauth.verify_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, error_codes::CLOSED);
    assert_eq!(app.holds().await, held);
    drop(rests);
    // The code was good.
    reauth.verify_code("", None).await.unwrap();
    assert_ne!(app.holds().await, held);
    let heard = Heard::by(&app);
    heard.is(|now| now.recovery == Some(Recovery::Password)).await;
    app.comes_back_with(&world, NEW).await;
}

/// The connection breaks after the server has taken the new identity. The
/// phone goes on with it as soon as it can, whether or not the user does.
#[tokio::test]
async fn a_phone_finishes_what_the_user_began() {
    for user_goes_on in [false, true] {
        let world = World::new();
        let app = App::of_careful_alice(&world).await;
        let (heard, held) = (Heard::by(&app), app.holds().await);
        heard.is(|now| now.recovery == Some(Recovery::Password)).await;
        let before = heard.last();
        let reauth = app.starts_over(NEW).await;
        let code = code_for(&world, &reauth).await;
        let user = app.modules().await.user_id;
        world.server.matrix().lose_next_identity_answer(&user).unwrap();
        let failed = reauth.verify_code(&code, None).await.unwrap_err();
        assert_eq!(failed.kind, ErrorKind::Network);
        if user_goes_on {
            reauth.verify_code(&code, None).await.unwrap();
        }
        is_another(&heard, &before).await;
        heard.blames_nobody();
        assert_ne!(app.holds().await, held);
        app.comes_back_with(&world, NEW).await;
    }
}

/// Another phone is taking the account over by then, and this one finishes it
/// all the same, soon: until it has, everything that it sends opens with the
/// keys from before, and what the user gave brings nothing to the other phone.
#[tokio::test]
async fn a_phone_finishes_it_while_another_takes_the_account_over() {
    let world = World::new();
    let app = App::of_careful_alice(&world).await;
    let (heard, held) = (Heard::by(&app), app.holds().await);
    heard.is(|now| now.recovery == Some(Recovery::Password)).await;
    let before = heard.last();
    let reauth = app.starts_over(NEW).await;
    let code = code_for(&world, &reauth).await;
    let user = app.modules().await.user_id;
    let matrix = world.server.matrix();
    matrix.lose_account_data_writes(&user, DEFAULT_KEY, usize::MAX).unwrap();
    reauth.verify_code(&code, None).await.unwrap_err();
    let other = App::open(&world, Phone::new(&world)).await;
    world.log_in(&other.account, ALICE).await.unwrap();
    assert_eq!(stands(&other.account).0, Phase::TakeoverPending);
    in_time(&world, async || app.account.state().new_phone.is_some()).await;
    assert_eq!(heard.last().encryption, Encryption::SettingUp);

    matrix.lose_account_data_writes(&user, DEFAULT_KEY, 0).unwrap();
    let ((), waited) = takes(&world, modules::SECOND, is_another(&heard, &before)).await;
    assert!(waited < Duration::from_secs(120), "{waited:?}");
    assert_ne!(app.holds().await, held);
    other.recover(NEW).await;
    assert_eq!(other.holds().await, app.holds().await);
}

/// The server has taken the new identity and nothing else, which the app
/// says. Then it is closed, and nobody has what the user gave any more.
#[tokio::test]
async fn a_phone_asks_again_for_what_it_has_lost() {
    let world = World::new();
    let app = App::of_careful_alice(&world).await;
    let held = app.holds().await;
    let heard = Heard::by(&app);
    heard.is(|now| now.encryption == Encryption::Ready).await;
    let reauth = app.starts_over(NEW).await;
    let code = code_for(&world, &reauth).await;
    let user = app.modules().await.user_id;
    let matrix = world.server.matrix();
    matrix.lose_account_data_writes(&user, DEFAULT_KEY, usize::MAX).unwrap();
    reauth.verify_code(&code, None).await.unwrap_err();
    // The app tells the user by this that it is not finished.
    let is_lost = |now: &Security| now.recovery == Some(Recovery::Missing) && now.reminds_of_recovery;
    heard
        .is(|now| now.encryption == Encryption::SettingUp && is_lost(now))
        .await;
    let App {
        phone, account, online, ..
    } = app;
    drop(online);
    in_time(&world, async || {
        let refused = reauth.verify_code(&code, None).await.unwrap_err();
        refused.code == error_codes::CLOSED
    })
    .await;
    drop(reauth);
    phone.close(account).await;

    matrix.lose_account_data_writes(&user, DEFAULT_KEY, 0).unwrap();
    let app = App::open(&world, phone).await;
    let heard = Heard::by(&app);
    app.has_set_up(SetUp::Ready).await;
    assert_ne!(app.holds().await, held);
    heard
        .is(|now| now.encryption == Encryption::Ready && is_lost(now))
        .await;
    let refused = app.online.set_recovery(OLD).await.unwrap_err();
    assert_eq!(refused.code, codes::RECOVERY_SECRET_REUSED);
    app.online.set_recovery(NEW).await.unwrap();
    heard
        .is(|now| now.recovery == Some(Recovery::Password) && !now.reminds_of_recovery)
        .await;
    app.comes_back_with(&world, NEW).await;
}

/// The app is closed in the moment in which the server has taken the new
/// identity and the phone does not know it yet. It goes on with that when it is
/// opened again, and never takes it for what somebody else has done.
#[tokio::test]
async fn a_phone_finishes_it_after_it_was_closed() {
    for is_key in [false, true] {
        let world = World::new();
        let app = match is_key {
            false => App::of_careful_alice(&world).await,
            true => {
                let (phone, account, _) = keys_phone(&world).await;
                phone.close(account).await;
                let app = App::open(&world, phone).await;
                app.has_set_up(SetUp::Ready).await;
                app
            }
        };
        let (held, modules) = (app.holds().await, app.modules().await);
        let (identity, matrix) = (&modules.identity, world.server.matrix());
        let started = identity.start_reset((!is_key).then_some(NEW)).await.unwrap();
        let ResetStarted::NeedsReauth(pending) = started else {
            panic!("the account has an identity");
        };
        let credential = matrix.reauth_credential(&modules.user_id, &pending.uia_session);
        matrix.lose_next_identity_answer(&modules.user_id).unwrap();
        let lost = identity.finish_reset(&pending, &credential.unwrap()).await;
        assert_eq!(lost.unwrap_err().kind, ErrorKind::Network);
        assert_eq!(app.login().device.crypto.held_master_key().await.unwrap(), None);
        drop(modules);
        let phone = app.close().await;

        let app = App::open(&world, phone).await;
        let heard = Heard::by(&app);
        app.has_set_up(SetUp::Ready).await;
        // What the user gave was in memory alone. The server says so a moment
        // after the phone has the identity.
        let recovery = (!is_key).then_some(Recovery::Missing);
        heard
            .is(move |now| (now.encryption, now.recovery) == (Encryption::Ready, recovery))
            .await;
        assert_ne!(app.holds().await, held);
        heard.blames_nobody();
    }
}

/// A verification that outlives its login changes nothing for the next one.
#[tokio::test]
async fn nothing_happens_once_the_login_is_over() {
    let world = World::new();
    let app = App::of_careful_alice(&world).await;
    let reauth = app.starts_over(NEW).await;
    let code = code_for(&world, &reauth).await;
    app.account.log_out(false).await.unwrap();
    let refused = reauth.verify_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, error_codes::NO_SESSION);
    world.log_in(&app.account, BOB).await.unwrap();
    app.has_set_up(SetUp::Ready).await;
    let held = app.holds().await;
    let refused = reauth.verify_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, matrix_codes::CROSS_SIGNING_RESET_NOT_STARTED);
    assert_eq!(app.holds().await, held);
}
