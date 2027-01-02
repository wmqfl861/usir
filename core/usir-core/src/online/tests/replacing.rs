// SPDX-License-Identifier: AGPL-3.0-only

//! The user of a key identity replaces its key, and the phone goes on with that
//! by itself.

use tokio::sync::Notify;
use usir_dm::engine::ChatAlert;
use usir_security::provider::{Concern, Replacement, ReplacementStage, SetUp};
use usir_security::stored_key::{StoredKey, codes as key_codes};
use usir_types::clock::timeout;
use usir_types::error_codes::{USIR_AUTH_KEY_NOT_REGISTERED, USIR_AUTH_KEY_SUPERSEDED};
use usir_types::identity::{DeclarationStatus, MnemonicLanguage, ROTATION_NOTICE, codes};
use usir_types::{Archive, ConversationId, ErrorKind, IdentityProvider, Result};

use super::modules::{SECOND, a_message_comes, in_time, start_chat, takes};
use super::security::Heard;
use super::standing::suspended;
use super::*;
use crate::SystemClock;
use crate::test_phone::{BOB, KEY, KEY_NAME, SEED_NAME, Then, from_words, has_note, keys_phone, take_note};

const MINUTE: Duration = Duration::from_secs(60);

/// Where the seed of the new key is until it is in place, and from then on.
const NEXT_SEED: &str = "identity.seed.2";

/// The profile field with the declaration of a key identity.
const DECLARATION: &str = "org.usir.identity";

fn code<T>(result: Result<T>) -> String {
    result.err().expect("an error").code
}

impl App {
    /// The app on a phone of a key identity, once it has set itself up.
    async fn of_a_key(world: &World) -> Self {
        let (phone, account, _) = keys_phone(world).await;
        phone.close(account).await;
        let app = Self::open(world, phone).await;
        app.has_set_up(SetUp::Ready).await;
        app
    }

    /// The user makes a new key and shows that they have the words.
    async fn prepares(&self) -> StoredKey {
        self.writes_down(&mut None).await.unwrap()
    }

    /// The same, unless a new key waits already. The user has `written` the
    /// words down before they show that.
    pub(super) async fn writes_down(&self, written: &mut Option<String>) -> Result<StoredKey> {
        let key = match self.online.new_key().await? {
            Some(key) => key,
            None => self.online.prepare_key_replacement(MnemonicLanguage::English).await?,
        };
        let (backup, of) = (self.online.new_key_backup(), key.public_key());
        let words = backup.words(&of).await?;
        *written = Some(words.join(" "));
        let places = backup.quiz(&of).await?;
        let typed: Vec<_> = places.iter().map(|place| words[place - 1].clone()).collect();
        assert!(backup.answer_quiz(&of, &typed).await?);
        Ok(key)
    }

    /// The user goes on here with `key`, and has what `other` has.
    async fn takes_over(&self, other: &App, key: StoredKey) {
        let (user, held) = (other.user_id(), other.holds().await);
        self.logins().log_in_with_key(key).await.unwrap();
        assert_eq!(self.user_id(), user);
        self.account.complete_takeover().await.unwrap();
        self.has_set_up(SetUp::Ready).await;
        assert_eq!(self.holds().await, held);
    }

    /// The server says to this phone that its login is over.
    async fn hears_that_it_is_over(&self) {
        let login = self.login();
        let refusal = login.server.takeover().await.unwrap_err();
        self.account.refused(&login.device_id, &refusal).await;
    }

    /// The user puts it in place, and waits for that.
    pub(super) async fn replaces(&self) -> Result<()> {
        self.online.replace_key().await?.run(&|_| {}).await
    }

    /// Waits until the server has what tells the other side of `chat` that the
    /// user has replaced the key, for the first time.
    async fn has_given_notice(&self, world: &World, chat: &ConversationId) {
        let archive = &self.modules().await.archive;
        let has = || async { archive.conversation(chat).await.unwrap().unwrap().data["rotations_told"] == 1 };
        in_time(world, has).await;
    }

    /// The user begins to put it in place, which fails. Their login is over
    /// before the phone can go on by itself.
    async fn is_logged_out_meanwhile(&self, world: &World) {
        let replacing = self.online.replace_key().await.unwrap();
        self.host.set_lifecycle(LifecycleState::Background);
        replacing.run(&|_| {}).await.unwrap_err();
        self.phone.drop_hook();
        world.server.set_reachable(true);
        world.server.matrix().expire_logins(&self.user_id());
        self.hears_that_it_is_over().await;
        assert_eq!(stands(&self.account).1, Some(Reason::LogInAgain));
    }
}

/// How far a replacement is after the phone was stopped.
async fn replacement(app: &App) -> Replacement {
    app.modules().await.identity.replacement().await.unwrap()
}

/// Everything goes with the new key, and the user is to hear of it.
fn is_done(now: &Security) -> bool {
    now.key_replacement == Replacement::None && now.concerns == [Concern::KeyReplaced]
}

/// The key that the user types the words of.
fn in_words(key: &StoredKey) -> StoredKey {
    StoredKey::from_mnemonic(&key.words().unwrap().join(" "), key.server_name()).unwrap()
}

/// The one in a file with it that the user makes now.
fn in_file(world: &World, key: &StoredKey) -> StoredKey {
    StoredKey::from_backup(&key.key_file(world.clock.now())).unwrap()
}

/// The words of `new` log in on another phone, those of the old key do not, and
/// that phone gets the encryption identity of `app` with them.
async fn is_replaced(world: &World, app: &App, new: &StoredKey) {
    let next = App::open(world, Phone::new(world)).await;
    let refused = next.logins().log_in_with_key(from_words(KEY)).await;
    assert_eq!(code(refused), USIR_AUTH_KEY_SUPERSEDED);
    next.takes_over(app, in_words(new)).await;
}

/// Has `phone` wait once the server has taken the new key, until it is told to
/// go on.
fn waits_with_the_new_key(phone: &Phone) -> Arc<Notify> {
    let goes_on = Arc::new(Notify::new());
    let mut until = Some(goes_on.clone());
    phone.set_hook(move |step| match step == format!("delete {SEED_NAME}") {
        true => until.take().map_or(Then::GoOn, Then::Wait),
        false => Then::GoOn,
    });
    goes_on
}

/// The new key waits until the user has a backup of it, or drops it. Then it
/// takes the place of the old one, and the app hears of every step.
#[tokio::test]
async fn a_new_key_takes_the_place_of_the_old_one() {
    let world = World::new();
    let app = App::of_a_key(&world).await;
    let heard = Heard::by(&app);
    heard.is(|now| now.shows_qr_code).await;
    let (before, held) = (heard.last(), app.holds().await);
    assert!(app.online.new_key().await.unwrap().is_none());
    assert_eq!(app.replaces().await.unwrap_err().kind, ErrorKind::NotFound);
    app.online.discard_new_key().await.unwrap();

    let make = async || app.online.prepare_key_replacement(MnemonicLanguage::English).await;
    let dropped = make().await.unwrap().public_key();
    let waits = Replacement::Prepared { backed_up: false };
    heard.is(|now| now.key_replacement == waits).await;
    assert_eq!(code(make().await), codes::KEY_IDENTITY_EXISTS);
    assert_eq!(code(app.replaces().await), key_codes::BACKUP_UNCHECKED);
    let backup = app.online.new_key_backup();
    assert!(!backup.is_checked(&dropped).await.unwrap());
    app.online.discard_new_key().await.unwrap();
    heard.is(|now| *now == before).await;
    assert_eq!(backup.words(&dropped).await.unwrap_err().kind, ErrorKind::NotFound);

    let new = app.prepares().await;
    assert_ne!(new.public_key(), dropped);
    assert!(app.online.new_key().await.unwrap().unwrap().is_same_as(&new));
    let is_ready = Replacement::Prepared { backed_up: true };
    heard.is(|now| now.key_replacement == is_ready).await;
    let goes_on = waits_with_the_new_key(&app.phone);
    let told = Mutex::new(Vec::new());
    let tell = |stage| told.lock().unwrap().push(stage);
    let replacing = app.online.replace_key().await.unwrap();
    let (replaced, ()) = tokio::join!(replacing.run(&tell), async {
        let is_told = |now: &Security| now.key_replacement == Replacement::UnderWay;
        heard.is(is_told).await;
        let now = heard.last();
        assert_eq!((now.encryption, now.link), (Encryption::SettingUp, None));
        goes_on.notify_one();
    });
    replaced.unwrap();
    let mut told = told.into_inner().unwrap();
    told.dedup();
    let stages = [
        ReplacementStage::Submit,
        ReplacementStage::Identity,
        ReplacementStage::Messages,
    ];
    assert_eq!(told, stages);

    heard.is(is_done).await;
    heard.is(|now| now.shows_qr_code && now.link != before.link).await;
    assert_eq!(heard.last().encryption, Encryption::Ready);
    assert_ne!(app.holds().await, held);
    let gone = backup.is_checked(&new.public_key()).await.unwrap_err();
    assert_eq!(gone.kind, ErrorKind::NotFound);
    app.online.was_read(Concern::KeyReplaced).await.unwrap();
    heard.is(|now| now.concerns.is_empty()).await;
    is_replaced(&world, &app, &new).await;
}

/// The key was replaced on the phone that the user has now. With that key they
/// come back to the one before, which has the old one and the messages.
#[tokio::test]
async fn the_phone_before_goes_on_with_the_new_key() {
    for has_file in [false, true] {
        let world = World::new();
        let before = App::of_a_key(&world).await;
        take_note(&before.account).await;
        let app = App::open(&world, Phone::new(&world)).await;
        app.takes_over(&before, from_words(KEY)).await;
        in_time(&world, async || stands(&before.account).0 == Phase::ReadOnly).await;
        let heard = Heard::by(&app);
        let new = app.prepares().await;
        app.replaces().await.unwrap();
        heard.is(is_done).await;

        let refused = before.logins().log_in_with_key(from_words(KEY)).await;
        assert_eq!(code(refused), USIR_AUTH_KEY_SUPERSEDED);
        let key = match has_file {
            true => in_file(&world, &new),
            false => in_words(&new),
        };
        before.takes_over(&app, key).await;
        assert!(has_note(&before.account).await);
        let key = StoredKey::read(&*before.phone.edge).await.unwrap().unwrap();
        assert!(key.is_same_as(&new));
    }
}

/// The user has made a new key and not put it in place, and goes on with
/// another phone: there its words are good for nothing. Back on this phone they
/// see them once more, and show once more that they have them.
#[tokio::test]
async fn a_new_key_that_had_come_to_nothing_is_checked_again() {
    let world = World::new();
    let before = App::of_a_key(&world).await;
    let new = before.prepares().await;
    let app = App::open(&world, Phone::new(&world)).await;
    app.takes_over(&before, from_words(KEY)).await;
    in_time(&world, async || stands(&before.account).0 == Phase::ReadOnly).await;

    before.takes_over(&app, from_words(KEY)).await;
    let waits = Replacement::Prepared { backed_up: false };
    assert_eq!(replacement(&before).await, waits);
    assert_eq!(code(before.replaces().await), key_codes::BACKUP_UNCHECKED);
    let mut words = None;
    before.writes_down(&mut words).await.unwrap();
    assert_eq!(words.unwrap(), new.words().unwrap().join(" "));
    let heard = Heard::by(&before);
    before.replaces().await.unwrap();
    heard.is(is_done).await;
    is_replaced(&world, &before, &new).await;
}

/// The answer gets lost with which the server takes the new key, or one of the
/// next. The phone goes on without the user.
#[tokio::test]
async fn it_goes_on_by_itself_after_a_lost_answer() {
    let mut failed = 0;
    for answered in 0..3 {
        let world = World::new();
        let app = App::of_a_key(&world).await;
        let heard = Heard::by(&app);
        let new = app.prepares().await;
        world.server.lose_answer_after(answered);
        // Something else of the app may have asked meanwhile.
        if let Err(error) = app.replaces().await {
            assert_eq!(error.kind, ErrorKind::Network, "{answered}: {error:?}");
            failed += 1;
        }
        takes(&world, SECOND, heard.is(is_done)).await;
        is_replaced(&world, &app, &new).await;
    }
    assert!(failed > 0);
}

/// The power is cut at any moment at which the phone writes something about the
/// key down. It is the same with the app that is opened after that.
#[tokio::test]
async fn it_goes_on_by_itself_once_the_app_is_opened_again() {
    let (mut prepared, mut under_way) = (0, 0);
    for written in 0.. {
        let world = World::new();
        let app = App::of_a_key(&world).await;
        let new = app.prepares().await;
        let replacing = app.online.replace_key().await.unwrap();
        let replaced = async move { replacing.run(&|_| {}).await };
        let Some((step, phone)) = app.phone.cut_off(written, replaced).await else {
            break;
        };
        app.host.set_lifecycle(LifecycleState::Background);

        let app = App::open(&world, phone).await;
        let heard = Heard::by(&app);
        let found = replacement(&app).await;
        match found {
            Replacement::Prepared { backed_up } => {
                assert!(backed_up, "{step}");
                prepared += 1;
                app.has_set_up(SetUp::Ready).await;
                assert_eq!(replacement(&app).await, found, "{step}");
                app.replaces().await.unwrap();
            }
            Replacement::UnderWay => under_way += 1,
            Replacement::None => {}
        }
        takes(&world, SECOND, heard.is(is_done)).await;
        is_replaced(&world, &app, &new).await;
    }
    assert!(prepared > 0 && under_way > 3, "{prepared}, {under_way}");
}

/// The phone may write the key down as often as that, and then fails to once.
/// The first time is before the server is told, the second time after it has
/// taken the key.
fn fails_after(phone: &Phone, written: usize) {
    let mut left = written;
    phone.set_hook(move |step| {
        if step != format!("put {KEY_NAME}") {
            return Then::GoOn;
        }
        match left {
            0 => {
                left = usize::MAX;
                Then::Fail
            }
            _ => {
                left -= 1;
                Then::GoOn
            }
        }
    });
}

/// From the moment on that it may have told the server of a new key, `phone`
/// does not reach that any more.
fn cannot_tell(world: &World, phone: &Phone) {
    let server = world.server.clone();
    phone.set_hook(move |step| {
        if step == format!("have put {KEY_NAME}") {
            server.set_reachable(false);
        }
        Then::GoOn
    });
}

/// The server cannot be reached for hours. Until everything is made anew the
/// phone sends nothing, so it does not wait long once the server is back.
#[tokio::test]
async fn it_does_not_wait_long_for_the_server() {
    let world = World::new();
    let app = App::of_a_key(&world).await;
    let heard = Heard::by(&app);
    let new = app.prepares().await;
    cannot_tell(&world, &app.phone);
    assert_eq!(app.replaces().await.unwrap_err().kind, ErrorKind::Network);
    app.phone.drop_hook();
    heard.is(|now| now.key_replacement == Replacement::UnderWay).await;
    let hours = world.clock.now().saturating_add(MINUTE * 180);
    in_time(&world, async || {
        world.clock.advance(MINUTE);
        world.clock.now() >= hours
    })
    .await;
    assert_eq!(heard.last().key_replacement, Replacement::UnderWay);

    world.server.set_reachable(true);
    let ((), waited) = takes(&world, SECOND, heard.is(is_done)).await;
    assert!(waited < MINUTE * 3, "{waited:?}");
    is_replaced(&world, &app, &new).await;
}

/// Whoever has the old key logs in with it on another phone before the server
/// has heard of the new one. That does not hold this phone up: the new key
/// ends their takeover.
#[tokio::test]
async fn it_goes_on_while_somebody_takes_the_account_over() {
    let world = World::new();
    let app = App::of_a_key(&world).await;
    let heard = Heard::by(&app);
    let new = app.prepares().await;
    cannot_tell(&world, &app.phone);
    assert_eq!(app.replaces().await.unwrap_err().kind, ErrorKind::Network);
    app.phone.drop_hook();
    // It does not go on before it has heard of the other phone.
    let at_keys = app.modules().await.user_is_at_keys();
    world.server.set_reachable(true);
    let other = App::open(&world, Phone::new(&world)).await;
    other.logins().log_in_with_key(from_words(KEY)).await.unwrap();
    assert_eq!(stands(&other.account).0, Phase::TakeoverPending);
    in_time(&world, async || app.account.state().new_phone.is_some()).await;
    assert_eq!(replacement(&app).await, Replacement::UnderWay);
    drop(at_keys);

    let ((), waited) = takes(&world, SECOND, heard.is(is_done)).await;
    assert!(waited < MINUTE, "{waited:?}");
    in_time(&world, async || {
        stands(&other.account) == (Phase::SignedOut, Some(Reason::TakeoverEnded))
    })
    .await;
    assert_eq!(stands(&app.account), (Phase::SignedIn, None));
    is_replaced(&world, &app, &new).await;
}

/// The user comes to the page while the phone is at it by itself, and slow.
/// They do not wait for that: it goes on under their eyes.
#[tokio::test]
async fn the_user_goes_first() {
    let world = World::new();
    let app = App::of_a_key(&world).await;
    let new = app.prepares().await;
    let (is_there, goes_on) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let (mut written, there, until) = (0, is_there.clone(), goes_on.clone());
    app.phone.set_hook(move |step| {
        if step != format!("put {KEY_NAME}") {
            return Then::GoOn;
        }
        written += 1;
        match written {
            2 => Then::Fail,
            3 => {
                there.notify_one();
                Then::Wait(until.clone())
            }
            _ => Then::GoOn,
        }
    });
    assert_eq!(app.replaces().await.unwrap_err().kind, ErrorKind::Internal);
    is_there.notified().await;

    let replaced = timeout(&SystemClock, SECOND * 10, app.replaces()).await;
    replaced.expect("the user waits").unwrap();
    is_replaced(&world, &app, &new).await;
}

/// The login ends while nobody knows whether the server has taken the new key.
/// Whichever of the two it goes by, the user gets back in with what they have,
/// and the phone comes to the end of it.
#[tokio::test]
async fn whoever_logs_in_again_meanwhile_gets_there_as_well() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum With {
        Nothing,
        NewWords,
        NewFile,
        OldWords,
    }
    for (is_taken, is_lost, with) in [
        (false, false, With::Nothing),
        (false, false, With::OldWords),
        (true, false, With::Nothing),
        (true, false, With::NewWords),
        (true, false, With::NewFile),
        (true, true, With::NewWords),
        (true, true, With::NewFile),
    ] {
        let what = format!("taken: {is_taken}, the new key is lost here: {is_lost}, {with:?}");
        let world = World::new();
        let app = App::of_a_key(&world).await;
        let new = app.prepares().await;
        match is_taken {
            true => fails_after(&app.phone, 1),
            false => cannot_tell(&world, &app.phone),
        }
        app.is_logged_out_meanwhile(&world).await;
        let user = app.user_id();
        if is_lost {
            app.phone.edge.secrets.lose(NEXT_SEED);
            let refused = app.logins().log_in_again_with_key().await;
            assert_eq!(code(refused), USIR_AUTH_KEY_SUPERSEDED, "{what}");
        }

        let logins = app.logins();
        let done = match with {
            With::Nothing => logins.log_in_again_with_key().await,
            With::NewWords => logins.log_in_with_key(in_words(&new)).await,
            With::NewFile => logins.log_in_with_key(in_file(&world, &new)).await,
            With::OldWords => logins.log_in_with_key(from_words(KEY)).await,
        };
        done.expect(&what);
        assert_eq!(stands(&app.account), (Phase::SignedIn, None), "{what}");
        assert_eq!(app.user_id(), user, "{what}");
        let heard = Heard::by(&app);
        app.host.set_lifecycle(LifecycleState::Foreground);
        takes(&world, SECOND, heard.is(is_done)).await;
        is_replaced(&world, &app, &new).await;
    }
}

/// The phone has lost the new key and nothing else. The user drops it, or, when
/// the server may have it, logs out and comes back with the words.
#[tokio::test]
async fn a_new_key_that_the_phone_has_lost_is_dropped_or_brought_back() {
    let world = World::new();
    let app = App::of_a_key(&world).await;
    let lost = codes::KEY_IDENTITY_UNREADABLE;
    app.prepares().await;
    app.phone.edge.secrets.lose(NEXT_SEED);
    assert_eq!(code(app.online.new_key().await), lost);
    assert_eq!(code(app.replaces().await), lost);
    app.online.discard_new_key().await.unwrap();

    let new = app.prepares().await;
    fails_after(&app.phone, 1);
    app.replaces().await.unwrap_err();
    app.phone.edge.secrets.lose(NEXT_SEED);
    app.phone.drop_hook();
    assert_eq!(code(app.replaces().await), lost);
    app.account.log_out(true).await.unwrap();
    app.logins().log_in_with_key(in_words(&new)).await.unwrap();
    takes(&world, SECOND, Heard::by(&app).is(is_done)).await;
    is_replaced(&world, &app, &new).await;
}

/// Somebody else was first to replace the key. The phone does not log in with
/// what it has, and says what became of the key, not that nobody knows the new
/// one.
#[tokio::test]
async fn nothing_here_logs_in_once_somebody_was_faster() {
    let world = World::new();
    let app = App::of_a_key(&world).await;
    let new = app.prepares().await;
    cannot_tell(&world, &app.phone);
    app.is_logged_out_meanwhile(&world).await;
    let [old, theirs] = [KEY, [9; 16]].map(|seed| from_words(seed).public_key());
    world.server.add_key_account(&[old, theirs]);

    let logins = app.logins();
    assert_eq!(code(logins.log_in_again_with_key().await), USIR_AUTH_KEY_SUPERSEDED);
    let refused = logins.log_in_with_key(from_words(KEY)).await;
    assert_eq!(code(refused), USIR_AUTH_KEY_SUPERSEDED);
    for key in [in_words(&new), in_file(&world, &new)] {
        assert_eq!(code(logins.log_in_with_key(key).await), USIR_AUTH_KEY_NOT_REGISTERED);
    }
    assert_eq!(stands(&app.account).1, Some(Reason::LogInAgain));
}

/// An account that the operator has suspended can get rid of a key that
/// somebody else has. Others see it once the account is in good standing.
#[tokio::test]
async fn a_suspended_account_replaces_its_key() {
    let world = World::new();
    let app = App::of_a_key(&world).await;
    let (heard, user) = (Heard::by(&app), app.user_id());
    app.is_told(&world, Some(suspended(&world))).await;
    let new = app.prepares().await;
    app.replaces().await.unwrap();
    heard.is(is_done).await;

    app.is_told(&world, None).await;
    let bob = App::set_up(&world, BOB).await;
    let others = bob.modules().await.identity;
    let vouches = || async {
        let seen = others.check_contact(&user).await.unwrap().key_identity.unwrap();
        match seen.declaration {
            DeclarationStatus::Valid { presented, .. } => presented.key == new.public_key(),
            _ => false,
        }
    };
    in_time(&world, vouches).await;
}

/// Whoever the user has a chat with hears of the new key at once, and has to
/// say whether they know the user by it.
#[tokio::test]
async fn the_others_hear_of_the_new_key_at_once() {
    let world = World::new();
    let app = App::of_a_key(&world).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&app, &bob).await;
    let mut items = bob.login().device.matrix.subscribe();
    app.prepares().await;
    app.replaces().await.unwrap();
    a_message_comes(&mut items, ROTATION_NOTICE).await;
    bob.chats().await.warns(&chat, ChatAlert::IdentityChanged).await;
}

/// The server has the new key and shows others the old one, with everything
/// that belongs to it, as if nothing had happened. What the phone tells them
/// itself gives that away.
#[tokio::test]
async fn a_server_that_goes_on_showing_the_old_key_is_found_out() {
    let world = World::new();
    let app = App::of_a_key(&world).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&app, &bob).await;
    let bobs = bob.close().await;
    let (user, matrix, identity) = (app.user_id(), app.login().device.matrix, app.holds().await);
    let declaration = matrix.profile_field(&user, DECLARATION).await.unwrap();
    assert!(declaration.is_some());
    app.prepares().await;
    app.replaces().await.unwrap();
    app.has_given_notice(&world, &chat).await;
    app.close().await;
    matrix.set_profile_field(DECLARATION, declaration).await.unwrap();
    world.server.matrix().show_identity(&user, &identity).unwrap();

    let bob = App::open(&world, bobs).await;
    bob.chats().await.warns(&chat, ChatAlert::IdentityRefused).await;
}

/// Whom the user does not want to hear from is told when they do again, also by
/// the app that is opened after the replacement.
#[tokio::test]
async fn the_next_app_tells_whoever_does_not_know_yet() {
    let world = World::new();
    let app = App::of_a_key(&world).await;
    let bob = App::set_up(&world, BOB).await;
    start_chat(&app, &bob).await;
    let mut items = bob.login().device.matrix.subscribe();
    let user = &bob.user_id();
    let blocked = app
        .online
        .with(|modules| async move { modules.chats.block(user.clone(), None, true).await });
    blocked.await.unwrap();
    app.prepares().await;
    app.replaces().await.unwrap();

    let app = App::open(&world, app.close().await).await;
    app.has_set_up(SetUp::Ready).await;
    let unblocked = app
        .online
        .with(|modules| async move { modules.chats.unblock(user.clone()).await });
    unblocked.await.unwrap();
    a_message_comes(&mut items, ROTATION_NOTICE).await;
}
