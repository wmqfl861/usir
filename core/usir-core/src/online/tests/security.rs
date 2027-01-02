// SPDX-License-Identifier: AGPL-3.0-only

//! How safe the account is, as the app hears of it.

use usir_security::provider::{Concern, Recovery, Replacement, SetUp};
use usir_types::archive::Mutation;
use usir_types::clock::timeout;
use usir_types::crypto::RecoverySecret;
use usir_types::identity::codes;
use usir_types::{Archive, ErrorKind, SecretBytes, SecretStore};

use super::modules::{PASSWORD, SECOND, takes};
use super::*;
use crate::SystemClock;
use crate::test_phone::{BOB, KEY_NAME, keys_phone};

const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = HOUR.saturating_mul(24);

/// What the app has heard of how safe the account is, all of it.
pub(super) struct Heard(Arc<Mutex<Vec<Security>>>);

impl Heard {
    pub(super) fn by(app: &App) -> Self {
        let all = Arc::new(Mutex::new(Vec::new()));
        let (heard, mut stream) = (Arc::clone(&all), app.online.security());
        tokio::spawn(async move {
            while let Some(now) = stream.next().await {
                heard.lock().unwrap().push(now);
            }
        });
        Self(all)
    }

    pub(super) fn last(&self) -> Security {
        self.0.lock().unwrap().last().cloned().unwrap()
    }

    /// Waits until the last is `so`.
    #[track_caller]
    pub(super) fn is(&self, so: impl Fn(&Security) -> bool) -> impl Future<Output = ()> {
        eventually(move || self.0.lock().unwrap().last().is_some_and(&so))
    }

    /// It was never told that somebody else has changed the encryption.
    #[track_caller]
    pub(super) fn blames_nobody(&self) {
        for now in &*self.0.lock().unwrap() {
            assert!(
                now.encryption != Encryption::NotHeld && now.concerns.is_empty(),
                "{now:?}"
            );
        }
    }

    /// All that the user had to hear about, if only for a moment.
    pub(super) fn concerns(&self) -> Vec<Concern> {
        let all = self.0.lock().unwrap();
        all.iter().flat_map(|heard| heard.concerns.clone()).collect()
    }

    /// What it heard of the encryption, one after the other.
    pub(super) fn stages(&self) -> Vec<Encryption> {
        let all = self.0.lock().unwrap();
        let mut stages: Vec<_> = all.iter().map(|heard| heard.encryption).collect();
        stages.dedup();
        stages
    }
}

/// What there is to say without a login.
fn nothing(is_key_identity: bool) -> Security {
    Security {
        is_key_identity,
        encryption: Encryption::Unknown,
        recovery: None,
        reminds_of_recovery: false,
        key_replacement: Replacement::None,
        concerns: Vec::new(),
        link: None,
        shows_qr_code: false,
    }
}

impl App {
    /// Waits until the phone knows since when nothing brings the keys back.
    async fn counts_the_days(&self) {
        let identity = self.modules().await.identity;
        let has_begun = async || {
            let known = identity.known_recovery().await.unwrap();
            known.is_some_and(|known| known.remind_from.is_some())
        };
        let waits = async {
            while !has_begun().await {
                SystemClock.sleep(Duration::from_millis(5)).await;
            }
        };
        let counts = timeout(&SystemClock, Duration::from_secs(10), waits).await;
        counts.expect("no days are counted");
    }
}

/// The app stays open for that long.
async fn goes_by(world: &World, time: Duration) {
    eventually(|| world.clock.pending_sleeps() == 1).await;
    world.clock.advance(time);
    all_rest().await;
}

/// The user of a new account hears after three days that nothing would bring
/// the keys back, until they do something about it.
#[tokio::test]
async fn a_new_account_needs_a_recovery_key() {
    let world = World::new();
    let app = App::open(&world, Phone::new(&world)).await;
    let heard = Heard::by(&app);
    heard.is(|now| *now == nothing(false)).await;
    let nobody = app.online.set_recovery(PASSWORD).await.unwrap_err();
    assert_eq!(nobody.code, usir_types::error::codes::NO_SESSION);

    world.log_in(&app.account, ALICE).await.unwrap();
    heard
        .is(|now| now.encryption == Encryption::Ready && now.recovery.is_some())
        .await;
    assert!(!heard.stages().contains(&Encryption::NotHeld), "{:?}", heard.stages());
    let new = heard.last();
    let link = app.modules().await.identity.own_link().await.unwrap();
    assert!(link.is_some());
    let expected = Security {
        encryption: Encryption::Ready,
        recovery: Some(Recovery::Missing),
        link,
        shows_qr_code: true,
        ..nothing(false)
    };
    assert_eq!(new, expected);

    let reminded = Security {
        reminds_of_recovery: true,
        ..expected.clone()
    };
    app.counts_the_days().await;
    goes_by(&world, DAY * 3 - HOUR).await;
    assert_eq!(heard.last(), expected);
    goes_by(&world, HOUR * 2).await;
    heard.is(|now| *now == reminded).await;
    app.online.put_off_recovery().await.unwrap();
    heard.is(|now| *now == expected).await;
    goes_by(&world, DAY * 30 - HOUR).await;
    assert_eq!(heard.last(), expected);
    goes_by(&world, HOUR * 2).await;
    heard.is(|now| *now == reminded).await;

    app.online.set_recovery(PASSWORD).await.unwrap();
    let safe = Security {
        recovery: Some(Recovery::Password),
        ..expected
    };
    heard.is(|now| *now == safe).await;
    goes_by(&world, DAY * 40).await;
    assert_eq!(heard.last(), safe);
    let key = app.login().device.crypto.generate_recovery_key().unwrap();
    app.online.set_recovery(key.expose()).await.unwrap();
    heard.is(|now| now.recovery == Some(Recovery::Key)).await;

    // Nothing of that is said of the next one here.
    app.account.log_out(false).await.unwrap();
    heard.is(|now| *now == nothing(false)).await;
    heard.0.lock().unwrap().clear();
    world.log_in(&app.account, BOB).await.unwrap();
    heard.is(|now| now.recovery == Some(Recovery::Missing)).await;
    let all = heard.0.lock().unwrap().clone();
    assert!(all.iter().all(|now| now.recovery != Some(Recovery::Key)), "{all:?}");
}

/// The app opens without the server, and shows what it knew.
#[tokio::test]
async fn what_the_phone_knows_is_there_from_the_start() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    app.online.set_recovery(PASSWORD).await.unwrap();
    let heard = Heard::by(&app);
    heard.is(|now| now.recovery == Some(Recovery::Password)).await;
    let known = heard.last();

    let phone = app.close().await;
    world.server.set_reachable(false);
    let app = App::open(&world, phone).await;
    assert_eq!(app.online.security().next().await, Some(known));
}

/// The user of a new phone has to bring the keys there, which they hear
/// before it has the account, and without hearing something else in between.
#[tokio::test]
async fn a_new_phone_lacks_the_keys() {
    let world = World::new();
    let old = App::set_up(&world, ALICE).await;
    let crypto = old.login().device.crypto;
    let key = crypto.generate_recovery_key().unwrap();
    old.online.set_recovery(key.expose()).await.unwrap();

    let new = App::open(&world, Phone::new(&world)).await;
    let heard = Heard::by(&new);
    world.log_in(&new.account, ALICE).await.unwrap();
    let lacks = Security {
        encryption: Encryption::NotHeld,
        recovery: Some(Recovery::Key),
        ..nothing(false)
    };
    heard.is(|now| *now == lacks).await;
    assert_eq!(stands(&new.account).0, Phase::TakeoverPending);
    let refused = new.online.set_recovery(PASSWORD).await.unwrap_err();
    assert_eq!(refused.code, codes::CROSS_SIGNING_NOT_HELD);

    new.account.complete_takeover().await.unwrap();
    new.has_set_up(SetUp::NotHeld).await;
    // What works for the account is made anew, and everything rests.
    let mut begun = new.next_modules();
    begun.next().await.unwrap();
    world.server.set_info(|info| info.retention.dm_days = Some(7));
    takes(&world, SECOND, begun.next()).await.0.unwrap();
    let rests = in_time(&world, new.online.resting.rest()).await.unwrap();
    all_rest().await;
    drop(rests);
    new.has_set_up(SetUp::NotHeld).await;
    assert_eq!(heard.last(), lacks);
    assert_eq!(heard.stages(), [Encryption::Unknown, Encryption::NotHeld]);

    let recovery = RecoverySecret::Key(key);
    new.login().device.crypto.recover(&recovery).await.unwrap();
    drop(new.modules().await.keys_may_change());
    heard.is(|now| now.encryption == Encryption::Ready).await;
    assert!(heard.last().link.is_some() && heard.last().shows_qr_code);
}

/// While another phone has the account, that one reminds the user.
#[tokio::test]
async fn a_phone_reminds_once_it_has_the_account() {
    let world = World::new();
    let _old = App::set_up(&world, ALICE).await;
    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    let reminds = || {
        let device = new.login().device_id;
        let found = Security {
            reminds_of_recovery: true,
            ..nothing(false)
        };
        let now = Security::of(&new.account.state(), Some((device, found)));
        now.unwrap().reminds_of_recovery
    };
    assert_eq!(stands(&new.account).0, Phase::TakeoverPending);
    assert!(!reminds());
    new.account.complete_takeover().await.unwrap();
    assert!(reminds());
}

/// The phone before never got to make the account's identity, and this one
/// makes it once it has the account.
#[tokio::test]
async fn an_account_without_an_identity_gets_one_later() {
    let world = World::new();
    let old = Phone::new(&world);
    let account = old.open().await;
    world.log_in(&account, ALICE).await.unwrap();

    let new = App::open(&world, Phone::new(&world)).await;
    let heard = Heard::by(&new);
    world.log_in(&new.account, ALICE).await.unwrap();
    heard.is(|now| now.encryption == Encryption::SettingUp).await;
    all_rest().await;
    assert_eq!(stands(&new.account).0, Phase::TakeoverPending);
    new.account.complete_takeover().await.unwrap();
    heard.is(|now| now.encryption == Encryption::Ready).await;
    let stages = [Encryption::Unknown, Encryption::SettingUp, Encryption::Ready];
    assert_eq!(heard.stages(), stages);
    // The server had said before that nothing would bring the keys back.
    new.counts_the_days().await;
}

/// The server does not take the new identity at once.
#[tokio::test]
async fn the_phone_goes_on_setting_up() {
    let world = World::new();
    let granted = world.grant(ALICE).await;
    let matrix = world.server.matrix();
    matrix.lose_next_identity_answer(&granted.user_id).unwrap();
    let app = App::open(&world, Phone::new(&world)).await;
    let heard = Heard::by(&app);
    let by_mail = crate::test_phone::by_mail(ALICE);
    app.account.enter(&world.address(), &granted, &by_mail).await.unwrap();
    app.shows(Connection::Connected).await;
    in_time(&world, app.has_set_up(SetUp::Ready)).await;
    heard.is(|now| now.encryption == Encryption::Ready).await;
    assert!(!heard.stages().contains(&Encryption::NotHeld), "{:?}", heard.stages());
}

/// Somebody has given the account another identity.
#[tokio::test]
async fn another_identity_takes_this_one_away() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let heard = Heard::by(&app);
    heard.is(|now| now.shows_qr_code).await;
    let user = app.modules().await.user_id;
    world.server.matrix().replace_identity(&user).unwrap();
    goes_by(&world, Duration::from_secs(30)).await;
    heard.is(|now| now.encryption == Encryption::NotHeld).await;
    let now = heard.last();
    assert!(now.link.is_none() && !now.shows_qr_code && !now.reminds_of_recovery);
    assert_eq!(now.concerns, [Concern::IdentityReplaced]);
}

#[tokio::test]
async fn a_key_identity_has_its_backup() {
    let world = World::new();
    let (phone, account, _) = keys_phone(&world).await;
    phone.close(account).await;
    let app = App::open(&world, phone).await;
    let heard = Heard::by(&app);
    // Its declaration is looked at before anybody verifies it by the code.
    heard.is(|now| now.shows_qr_code).await;
    app.has_set_up(SetUp::Ready).await;
    all_rest().await;
    let link = app.modules().await.identity.own_link().await.unwrap();
    assert!(link.is_some());
    let expected = Security {
        encryption: Encryption::Ready,
        link,
        shows_qr_code: true,
        ..nothing(true)
    };
    assert_eq!(heard.last(), expected);
    let refused = app.online.set_recovery(PASSWORD).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Unsupported);

    app.account.log_out(true).await.unwrap();
    heard.is(|now| *now == nothing(true)).await;
}

/// What the checks of the identity have found, and that the phone cannot read
/// its key any more.
#[tokio::test]
async fn the_user_hears_what_is_wrong_with_the_identity() {
    let world = World::new();
    let (phone, account, _) = keys_phone(&world).await;
    phone.close(account).await;
    let app = App::open(&world, phone).await;
    app.has_set_up(SetUp::Ready).await;
    let heard = Heard::by(&app);
    let used = Mutation::SetRecord {
        module: "identity".to_owned(),
        key: "standing".to_owned(),
        value: Some(br#"{"old_key":{"told":false,"covered":true}}"#.to_vec()),
    };
    app.modules().await.archive.commit(vec![used]).await.unwrap();
    goes_by(&world, Duration::from_secs(30)).await;
    heard.is(|now| now.concerns == [Concern::OldKeyUsed]).await;
    app.online.was_read(Concern::OldKeyUsed).await.unwrap();
    heard.is(|now| now.concerns.is_empty()).await;

    let mut phone = app.close().await;
    // It begins with its version.
    for (stored, concern) in [
        (vec![1; 9], Concern::KeyUnreadable),
        (vec![u8::MAX; 40], Concern::UpdateNeeded),
    ] {
        phone
            .edge
            .secrets
            .put(KEY_NAME, SecretBytes::new(stored))
            .await
            .unwrap();
        let app = App::open(&world, phone).await;
        let heard = Heard::by(&app);
        heard.is(|now| now.concerns == [concern]).await;
        let now = heard.last();
        assert_eq!(now.encryption, Encryption::Ready);
        assert!(now.is_key_identity && now.link.is_none() && !now.shows_qr_code);
        phone = app.close().await;
    }
}

/// A change that stops half way can leave the account with nothing that
/// brings all of its keys back.
#[tokio::test]
async fn after_a_change_that_failed_the_server_is_asked() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let heard = Heard::by(&app);
    app.online.set_recovery(PASSWORD).await.unwrap();
    heard.is(|now| now.recovery == Some(Recovery::Password)).await;

    let (matrix, user) = (world.server.matrix(), app.modules().await.user_id);
    matrix
        .lose_account_data_writes(&user, "m.secret_storage.default_key", 1)
        .unwrap();
    let key = app.login().device.crypto.generate_recovery_key().unwrap();
    app.online.set_recovery(key.expose()).await.unwrap_err();
    heard.is(|now| now.recovery == Some(Recovery::Missing)).await;
    app.online.set_recovery(key.expose()).await.unwrap();
    heard.is(|now| now.recovery == Some(Recovery::Key)).await;
}
