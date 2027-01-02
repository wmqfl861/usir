// SPDX-License-Identifier: AGPL-3.0-only

//! Backup files that go into the account of a phone.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures::future::BoxFuture;
use futures::stream;
use tempfile::TempDir;
use usir_dm::engine::ChatState;
use usir_security::backup::codes;
use usir_security::backup::export::Export;
use usir_security::backup::file::HEADER_BYTES;
use usir_security::backup::import::Imported;
use usir_security::backup::origin::Origin;
use usir_security::password::Password;
use usir_security::provider::SetUp;
use usir_testkit::archive::MemoryArchive;
use usir_testkit::clock::PhoneClock;
use usir_types::archive::{ConversationKind, ConversationRecord, FileRole, MessageRecord, Mutation, Window};
use usir_types::error::codes as client_codes;
use usir_types::{AppLifecycle, Archive, ConversationId, ErrorKind, MessageId, Result, Timestamp, UsirError};

use super::backups::{PASSWORD, open, with_a_key};
use super::modules::{SECOND, TENTH, in_time, is_on_the_server, start_chat, takes, time_goes_by};
use super::*;
use crate::backup_files::tests::put_file;
use crate::backup_files::{self, BackupFile, Progress, Stage};
use crate::test_phone::BOB;
use crate::{OsRng, SystemClock};

/// An import that goes on only while the test waits for it.
struct Importing {
    job: BoxFuture<'static, Result<Imported>>,
    heard: watch::Receiver<Vec<Progress>>,
}

impl App {
    /// The app on a new phone of the account with that address, which another
    /// phone still has.
    pub(super) async fn on_a_new_phone(world: &World, email: &str) -> Self {
        Self::on_a_new_phone_with(Arc::new(world.clock.clone()), world, email).await
    }

    /// The same on a phone that has `clock`.
    async fn on_a_new_phone_with(clock: Arc<dyn Clock>, world: &World, email: &str) -> Self {
        let app = Self::with_clock(Phone::new(world), clock).await;
        world.log_in(&app.account, email).await.unwrap();
        app.shows(Connection::Connected).await;
        assert_eq!(stands(&app.account).0, Phase::TakeoverPending);
        app
    }

    /// Whose the file is, as the user hears before they agree to import it.
    async fn agrees_to(&self, file: &BackupFile) -> Option<(DeviceId, Origin)> {
        Some(self.online.backup_origin(file.front()).await.unwrap())
    }

    /// Takes `file` in, which the user agrees to.
    async fn imports(&self, file: &Arc<BackupFile>, accept_damaged: bool) -> Importing {
        let agreed = self.agrees_to(file).await;
        let job = self.online.for_import(file.clone(), agreed, accept_damaged).unwrap();
        let (hears, heard) = watch::channel(Vec::new());
        let step = move |progress| {
            hears.send_modify(|heard| heard.push(progress));
            Ok(())
        };
        let job = job.run(step).boxed();
        Importing { job, heard }
    }

    pub(super) fn its_archive(&self) -> Arc<usir_store::SqlArchive> {
        self.account.state().archive.unwrap()
    }
}

impl Importing {
    /// Goes on with it until it is that far.
    async fn gets_to(&mut self, stage: Stage) {
        self.is_heard(stage, 1).await;
    }

    /// Goes on with it until somebody has heard so often that it is at `stage`.
    async fn is_heard(&mut self, stage: Stage, times: usize) {
        let is_so = |heard: &Vec<Progress>| heard.iter().filter(|now| now.stage == stage).count() >= times;
        tokio::select! {
            biased;
            heard = self.heard.wait_for(is_so) => drop(heard.unwrap()),
            ended = &mut self.job => panic!("{ended:?}"),
        }
    }

    /// Goes on with it for a while, in which nothing comes of it.
    async fn waits(&mut self) {
        let before = self.heard.borrow().len();
        tokio::select! {
            biased;
            ended = &mut self.job => panic!("{ended:?}"),
            () = SystemClock.sleep(Duration::from_millis(200)) => {}
        }
        assert_eq!(self.heard.borrow().len(), before);
    }

    /// Goes on with it whatever the test does.
    fn goes_on(self) -> impl Future<Output = Result<Imported>> {
        tokio::spawn(self.job).map(|ended| ended.expect("it panicked"))
    }

    async fn ends(self) -> Result<Imported> {
        self.job.await
    }
}

/// Messages of a channel that take several megabytes.
pub(super) fn many_messages() -> (ConversationId, Vec<Mutation>) {
    let channel = ConversationId::new("channel/!room:fake.usir.test");
    let mut all = vec![Mutation::PutConversation(ConversationRecord {
        id: channel.clone(),
        kind: ConversationKind::Channel,
        room_id: None,
        last_activity: Timestamp::from_millis(5),
        data: json!({}),
    })];
    all.extend((0..5_000).map(|n| {
        Mutation::PutMessage(MessageRecord {
            conversation: channel.clone(),
            id: MessageId::new(format!("{n:05}")),
            sender: UserId::new("@bob:fake.usir.test"),
            timestamp: Timestamp::from_millis(n),
            event_id: None,
            content: json!({ "msgtype": "m.text", "body": "x".repeat(1_000) }),
        })
    }));
    (channel, all)
}

pub(super) async fn count(archive: &dyn Archive, channel: &ConversationId) -> usize {
    let latest = Window::Latest { limit: 10_000 };
    archive.messages(channel, latest).await.unwrap().len()
}

/// Gives messages of `channel` pictures, which take a megabyte each.
pub(super) async fn put_pictures(archive: &dyn Archive, channel: &ConversationId, many: u8) {
    for n in 0..many {
        let picture = vec![n; 1 << 20];
        put_file(archive, channel, &format!("{n:05}"), FileRole::Picture, &picture).await;
    }
}

/// The numbers of the messages that have the picture that
/// [`put_pictures`] gave them.
pub(super) async fn pictures(archive: &dyn Archive, channel: &ConversationId) -> Vec<u8> {
    let mut there = Vec::new();
    for n in 0..100 {
        let message = MessageId::new(format!("{n:05}"));
        for record in archive.files_of(channel, &[message]).await.unwrap() {
            let file = archive.open_file(&record.id).await.unwrap();
            let content = file.read_at(0, 2 << 20).await.unwrap();
            assert_eq!(content, vec![n; 1 << 20]);
            there.push(n);
        }
    }
    there
}

/// A file of `app` with that many room keys, which take a kilobyte each,
/// messages of `channel` and pictures of a megabyte, and with nothing else. In
/// the builds for tests the ciphers do a few megabytes a second.
async fn a_file_with(app: &App, dir: &TempDir, [keys, messages, pictures]: [usize; 3]) -> Arc<BackupFile> {
    let front = app.online.for_backup().await.unwrap().front;
    let archive = Arc::new(MemoryArchive::new());
    let (channel, mut all) = many_messages();
    all.truncate(messages + 1);
    archive.commit(all).await.unwrap();
    put_pictures(&*archive, &channel, pictures as u8).await;
    let room_keys = stream::iter((0..keys).map(|n| Ok(json!({ "n": n, "key": "x".repeat(1_000) }))));
    let rest = |writer| Export::new(writer, Some(room_keys.boxed()), archive);
    let path = dir.path().join(format!("{keys} {messages} {pictures}.usir"));
    let password = Password::new(PASSWORD);
    let written = backup_files::write(path.clone(), front, password, Arc::new(OsRng), rest, |_| Ok(()));
    let written = written.await.unwrap();
    let in_it = [written.room_keys, written.messages, written.files];
    assert_eq!(in_it, [keys, messages, pictures].map(|n| n as u64));
    Arc::new(open(path).await)
}

/// A file with many messages of Alice, whose phone is still at work.
async fn a_large_file(world: &World, dir: &TempDir) -> (App, ConversationId, Arc<BackupFile>) {
    let app = App::set_up(world, ALICE).await;
    let (channel, messages) = many_messages();
    app.its_archive().commit(messages).await.unwrap();
    let (path, _) = app.writes_a_backup(dir, "a.usir").await;
    (app, channel, Arc::new(open(path).await))
}

/// The new phone goes on where the old one stopped: with the same chats, and
/// without asking about anybody whom the user knew there.
#[tokio::test]
async fn a_backup_goes_on_on_a_new_phone() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let old = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&old, &bob).await;
    old.send(&chat, "one").await;
    in_time(&world, || async { bob.says(&chat).await == ["one"] }).await;
    bob.send(&chat, "two").await;
    in_time(&world, || async { old.says(&chat).await == ["one", "two"] }).await;
    let said = old.its_archive().messages(&chat, Window::Latest { limit: 2 }).await;
    let of_two = said.unwrap().pop().unwrap().id;
    put_file(&*old.its_archive(), &chat, of_two.as_str(), FileRole::Voice, b"a voice").await;
    let (path, exported) = old.writes_a_backup(&dir, "a.usir").await;
    assert_eq!(exported.files, 1);
    let size = fs::metadata(&path).unwrap().len();

    let new = App::on_a_new_phone(&world, ALICE).await;
    let file = Arc::new(open(path).await);
    let agreed = new.agrees_to(&file).await.unwrap();
    assert_eq!(agreed, (new.login().device_id, Origin::Own));
    let before = new.modules().await.identity;
    let import = new.imports(&file, false).await;
    let heard = import.heard.clone();
    let imported = takes(&world, TENTH, import.ends()).await.0.unwrap();
    assert_eq!(imported.conversations, exported.conversations);
    assert_eq!((imported.messages, imported.files), (exported.messages, 1));
    assert_eq!((imported.damaged, imported.unsent), (false, 0));
    let heard = heard.borrow().clone();
    let stages: Vec<_> = heard.iter().map(|progress| progress.stage).collect();
    let rank = |stage: &Stage| {
        [Stage::Check, Stage::Keys, Stage::Messages, Stage::Files]
            .iter()
            .position(|one| one == stage)
    };
    assert!(stages.is_sorted_by_key(rank), "{stages:?}");
    assert_eq!((stages[0], heard[0].done), (Stage::Check, HEADER_BYTES as u64));
    assert!(heard.iter().all(|progress| progress.total == Some(size)));
    assert_eq!(heard.last().unwrap().done, size);

    // Others work for the account now, and have it all. They wait for the
    // account.
    new.shows(Connection::Connected).await;
    assert!(!Arc::ptr_eq(&before, &new.modules().await.identity));
    assert_eq!(new.says(&chat).await, ["one", "two"]);
    let voice = new.its_archive().files_of(&chat, &[of_two]).await.unwrap();
    let voice = new.its_archive().open_file(&voice[0].id).await.unwrap();
    assert_eq!(voice.read_at(0, 100).await.unwrap(), b"a voice");
    assert_eq!(stands(&new.account).0, Phase::TakeoverPending);
    new.account.complete_takeover().await.unwrap();
    // The old phone hears of it when it asks the server the next time.
    in_time(&world, || async {
        *old.online.connection().borrow() == Connection::Idle
    })
    .await;
    new.has_set_up(SetUp::Ready).await;
    new.chats().await.is(&chat, ChatState::Active).await;
    bob.send(&chat, "three").await;
    in_time(&world, || async { new.says(&chat).await == ["one", "two", "three"] }).await;
    new.send(&chat, "four").await;
    in_time(&world, || async { bob.says(&chat).await.last().unwrap() == "four" }).await;

    // Once more it changes nothing.
    let agreed = new.agrees_to(&file).await.unwrap();
    assert_eq!(agreed.1, Origin::Own);
    let import = new.imports(&file, false).await;
    let again = takes(&world, TENTH, import.ends()).await.0.unwrap();
    assert_eq!(again.messages, imported.messages);
    new.shows(Connection::Connected).await;
    assert_eq!(new.says(&chat).await, ["one", "two", "three", "four"]);
}

/// Nobody can say whether the old phone sends it after all. So the new one
/// does not do it on its own.
#[tokio::test]
async fn what_the_old_phone_had_not_sent_waits_for_the_user() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let old = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&old, &bob).await;
    world.server.set_reachable(false);
    old.send(&chat, "one").await;
    let (path, _) = old.writes_a_backup(&dir, "a.usir").await;
    old.close().await;
    world.server.set_reachable(true);

    let new = App::on_a_new_phone(&world, ALICE).await;
    let import = new.imports(&Arc::new(open(path).await), false).await;
    let imported = takes(&world, TENTH, import.ends()).await.0.unwrap();
    assert_eq!(imported.unsent, 1);
    new.account.complete_takeover().await.unwrap();
    new.has_set_up(SetUp::Ready).await;
    new.chats().await.is(&chat, ChatState::Active).await;
    for _ in 0..20 {
        time_goes_by(&world, SECOND).await;
    }
    assert_eq!(new.says(&chat).await, ["one"]);
    assert_eq!(bob.says(&chat).await, [""; 0]);
}

/// The server keeps it for some days, by its own clock.
#[tokio::test]
async fn what_the_server_took_lately_does_not_wait_for_the_user() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let old = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&old, &bob).await;
    bob.host.set_network(NetworkState::Offline);
    bob.shows(Connection::NoNetwork).await;
    old.send(&chat, "one").await;
    in_time(&world, || is_on_the_server(&old, &chat)).await;
    let (path, _) = old.writes_a_backup(&dir, "a.usir").await;

    let clock = PhoneClock::new(Arc::new(world.clock.clone()));
    clock.set_ahead(5 * 24 * 60);
    let new = App::on_a_new_phone_with(Arc::new(clock), &world, ALICE).await;
    let import = new.imports(&Arc::new(open(path).await), false).await;
    let imported = takes(&world, TENTH, import.ends()).await.0.unwrap();
    assert_eq!((imported.conversations, imported.unsent), (1, 0));
}

/// The seed of a key identity logs in, and the rest of the file comes after
/// that.
#[tokio::test]
async fn a_key_identity_takes_its_backup() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let old = with_a_key(&world).await;
    let (channel, messages) = many_messages();
    old.its_archive().commit(messages[..10].to_vec()).await.unwrap();
    let (path, _) = old.writes_a_backup(&dir, "a.usir").await;
    let new = App::open(&world, Phone::new(&world)).await;
    new.logs_in_with_the_key(&world).await;
    let file = Arc::new(open(path).await);
    assert_eq!(new.agrees_to(&file).await.unwrap().1, Origin::Own);
    let imported = new.imports(&file, false).await.ends().await.unwrap();
    assert_eq!((imported.conversations, imported.messages), (1, 9));
    assert_eq!(count(&*new.its_archive(), &channel).await, 9);
    new.account.complete_takeover().await.unwrap();
    new.has_set_up(SetUp::Ready).await;
    let own = new.login().device.crypto.own_cross_signing().await.unwrap();
    assert!(own.has_private_keys && own.device_signed, "{own:?}");
}

/// Whatever is in the file, only the user's own goes into the account, and
/// only as they agreed to it.
#[tokio::test]
async fn only_what_the_user_agreed_to_is_taken() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let alice = App::set_up(&world, ALICE).await;
    alice.has_a_message().await;
    let (path, _) = alice.writes_a_backup(&dir, "a.usir").await;
    let file = Arc::new(open(path).await);
    let agreed = alice.agrees_to(&file).await;
    let not_own = |app: &App, agreed| {
        let refused = app
            .online
            .for_import(file.clone(), agreed, false)
            .err()
            .expect("it is taken");
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::Forbidden, codes::NOT_OWN)
        );
    };
    not_own(&alice, None);
    let device = alice.login().device_id;
    not_own(&alice, Some((device.clone(), Origin::Unknown)));
    not_own(&alice, Some((DeviceId::new("ANOTHER"), Origin::Own)));
    let bob = App::set_up(&world, BOB).await;
    not_own(&bob, bob.agrees_to(&file).await);
    let nobody = App::open(&world, Phone::new(&world)).await;
    not_own(&nobody, agreed);

    // It has become another one since.
    let agreed = Some((device, Origin::BeforeRotation));
    let import = alice.online.for_import(file.clone(), agreed, false).unwrap();
    assert_eq!(import.run(|_| Ok(())).await.unwrap_err().code, codes::NOT_OWN);
    alice.shows(Connection::Connected).await;
}

/// Nothing is taken of a damaged file unless the user wants what is still
/// good.
#[tokio::test]
async fn a_damaged_file_is_taken_when_the_user_wants_that() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let (_old, channel, _) = a_large_file(&world, &dir).await;
    let path = dir.path().join("a.usir");
    let whole = fs::read(&path).unwrap();
    fs::write(&path, &whole[..whole.len() / 2]).unwrap();
    let file = Arc::new(open(path).await);
    let new = App::on_a_new_phone(&world, ALICE).await;
    let before = new.modules().await.identity;
    let refused = new.imports(&file, false).await;
    let heard = refused.heard.clone();
    assert_eq!(refused.ends().await.unwrap_err().code, codes::DAMAGED);
    assert!(heard.borrow().iter().all(|progress| progress.stage == Stage::Check));
    // Nothing had to rest for that.
    assert!(Arc::ptr_eq(&before, &new.modules().await.identity));
    assert_eq!(new.its_archive().conversations().await.unwrap(), []);

    let imported = new.imports(&file, true).await.ends().await.unwrap();
    assert!(imported.damaged);
    let there = count(&*new.its_archive(), &channel).await;
    assert_eq!(there as u64, imported.messages);
    assert!(there > 1_000 && there < 4_000, "{there}");
    let own = new.login().device.crypto.own_cross_signing().await.unwrap();
    assert!(own.has_private_keys);
}

/// Whoever hears how far it is can stop it, wherever it is.
#[tokio::test]
async fn an_import_stops_when_it_is_told_to() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let old = App::set_up(&world, ALICE).await;
    let channel = many_messages().0;
    // The first megabyte of messages ends in the second one of the file, and
    // the last message is in the third.
    let file = a_file_with(&old, &dir, [0, 2_000, 2]).await;
    let new = App::on_a_new_phone(&world, ALICE).await;
    for (stage, time) in [
        (Stage::Check, 1),
        (Stage::Keys, 1),
        (Stage::Messages, 1),
        (Stage::Files, 2),
    ] {
        let agreed = new.agrees_to(&file).await;
        let is_checked = matches!(stage, Stage::Check | Stage::Keys);
        let import = new.online.for_import(file.clone(), agreed, !is_checked).unwrap();
        let heard = AtomicUsize::new(0);
        let step = |now: Progress| {
            if now.stage == stage && heard.fetch_add(1, Ordering::Relaxed) + 1 == time {
                return Err(UsirError::internal("enough"));
            }
            Ok(())
        };
        assert_eq!(import.run(step).await.unwrap_err(), UsirError::internal("enough"));
        assert_eq!(heard.into_inner(), time, "{stage:?}");
        new.shows(Connection::Connected).await;
        assert!(new.is_at_work().await);
        // What was taken in stays.
        let there = match stage {
            Stage::Check | Stage::Keys => new.its_archive().conversations().await.unwrap().len(),
            Stage::Messages | Stage::Files => count(&*new.its_archive(), &channel).await,
        };
        match stage {
            Stage::Check | Stage::Keys => assert_eq!(there, 0, "{stage:?}"),
            Stage::Messages => assert!((1..2_000).contains(&there), "{there}"),
            Stage::Files => assert_eq!(there, 2_000),
        }
        let pictures = new.its_archive().message_files(None, 10).await.unwrap().len();
        assert_eq!(pictures, usize::from(stage == Stage::Files), "{stage:?}");
    }
    let imported = new.imports(&file, true).await.ends().await.unwrap();
    assert_eq!((imported.messages, imported.files), (2_000, 2));
    assert_eq!(pictures(&*new.its_archive(), &channel).await, [0, 1]);
}

/// Two that write at once would each miss what the other one brings, and
/// whoever waits must not find anything at work in between.
#[tokio::test]
async fn one_import_waits_for_the_other() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let (_old, channel, file) = a_large_file(&world, &dir).await;
    let new = App::on_a_new_phone(&world, ALICE).await;
    let mut one = new.imports(&file, true).await;
    let mut other = new.imports(&file, true).await;
    one.gets_to(Stage::Messages).await;
    assert!(!new.is_at_work().await);
    let refused = new.online.with(|_| async { Ok(()) }).await.unwrap_err();
    assert_eq!(refused.code, client_codes::CLOSED);
    other.gets_to(Stage::Keys).await;
    other.waits().await;

    // The user stops the first one. What it brought stays.
    let begun = count(&*new.its_archive(), &channel).await;
    assert!(begun > 0 && begun < 5_000, "{begun}");
    let mut works = new.next_modules();
    drop(one);
    // The other one has not even noticed yet.
    assert!(!new.is_at_work().await);
    let imported = other.ends().await.unwrap();
    assert_eq!(imported.messages, 5_000);
    assert!(works.next().now_or_never().is_none());
    assert_eq!(count(&*new.its_archive(), &channel).await, 5_000);
    works.next().await.unwrap();
    new.shows(Connection::Connected).await;

    // The user stops that as well, and everything goes on.
    let mut one = new.imports(&file, true).await;
    one.gets_to(Stage::Messages).await;
    drop(one);
    new.shows(Connection::Connected).await;
    assert!(new.is_at_work().await);
}

/// What an import was for is gone then.
#[tokio::test]
async fn an_import_ends_with_the_login_and_with_the_app() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let (_old, _, file) = a_large_file(&world, &dir).await;
    let new = App::on_a_new_phone(&world, ALICE).await;
    let mut import = new.imports(&file, true).await;
    import.gets_to(Stage::Messages).await;
    let import = import.goes_on();
    new.account.log_out(false).await.unwrap();
    assert_eq!(import.await.unwrap_err().code, client_codes::CLOSED);
    world.log_in(&new.account, ALICE).await.unwrap();
    new.shows(Connection::Connected).await;

    let mut import = new.imports(&file, true).await;
    import.gets_to(Stage::Messages).await;
    let import = import.goes_on();
    let phone = new.close().await;
    assert_eq!(import.await.unwrap_err().code, client_codes::CLOSED);
    App::open(&world, phone).await.close().await;
}

/// iOS ends an app that it suspends in the middle of a write. The user comes
/// back, and it goes on. The stores of the SDK, where the room keys go, do not
/// make anybody wait, as the archive does.
#[tokio::test]
async fn an_import_pauses_while_the_system_suspends_the_app() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let old = App::set_up(&world, ALICE).await;
    let channel = many_messages().0;
    let new = App::on_a_new_phone(&world, ALICE).await;
    let has = async || {
        let archive = new.its_archive();
        let there = archive.conversation(&channel).await.unwrap().is_some();
        let messages = if there { count(&*archive, &channel).await } else { 0 };
        [messages, archive.message_files(None, 10).await.unwrap().len()]
    };
    for (stage, times, [keys, messages, pictures], after) in [
        (Stage::Keys, 2, [1_500, 0, 0], [0, 0]),
        (Stage::Messages, 1, [0, 2_000, 0], [2_000, 0]),
        (Stage::Files, 2, [0, 10, 2], [2_000, 2]),
    ] {
        let file = a_file_with(&old, &dir, [keys, messages, pictures]).await;
        let mut import = new.imports(&file, true).await;
        import.is_heard(stage, times).await;
        let heard = import.heard.clone();
        let how_far = || heard.borrow().last().copied();
        new.host.set_lifecycle(LifecycleState::Background);
        let suspended = takes(&world, TENTH, new.online.rest_in_background());
        // Only then it goes on, or it would be over by now.
        let mut goes_on = None;
        let when_it_is_so = async {
            eventually(|| AppLifecycle::current(&new.host) == LifecycleState::Suspending).await;
            all_rest().await;
            goes_on = Some(Box::pin(import.goes_on()));
        };
        tokio::join!(suspended, when_it_is_so);
        let mut import = goes_on.unwrap();
        let there = (how_far(), has().await);
        SystemClock.sleep(Duration::from_millis(500)).await;
        if let Some(ended) = import.as_mut().now_or_never() {
            panic!("{stage:?}: {ended:?}");
        }
        assert_eq!((how_far(), has().await), there);
        assert_eq!(there.0.unwrap().stage, stage);
        assert!(stage == Stage::Keys || there.1 != after);

        new.host.set_lifecycle(LifecycleState::Foreground);
        let imported = import.await.unwrap();
        assert_eq!((imported.messages, imported.files), (messages as u64, pictures as u64));
        new.shows(Connection::Connected).await;
        assert_eq!(has().await, after);
    }
}

/// What comes last is one write as well, and all of it when the file is small.
#[tokio::test]
async fn the_system_waits_for_the_end_of_an_import() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let app = App::set_up(&world, ALICE).await;
    let (_, messages) = many_messages();
    app.its_archive().commit(messages[..10].to_vec()).await.unwrap();
    let (path, _) = app.writes_a_backup(&dir, "a.usir").await;
    let file = Arc::new(open(path).await);
    let agreed = app.agrees_to(&file).await;
    let import = app.online.for_import(file, agreed, true).unwrap();
    // Once when the file has been read, and once when nothing more came.
    let at_the_end = AtomicUsize::new(0);
    let step = |now: Progress| {
        if Some(now.done) == now.total && at_the_end.fetch_add(1, Ordering::Relaxed) == 1 {
            app.host.set_lifecycle(LifecycleState::Background);
            app.host.suspend();
        }
        Ok(())
    };
    tokio::select! {
        biased;
        imported = import.run(step) => assert_eq!(imported.unwrap().messages, 9),
        () = SystemClock.sleep(Duration::from_secs(20)) => panic!("it is suspended in the middle of a write"),
    }
    assert_eq!(at_the_end.into_inner(), 2);
    let at_rest = app.online.resting.at_rest.clone();
    eventually(|| *at_rest.borrow() == Some(signals::Stand::Suspended)).await;
    app.host.set_lifecycle(LifecycleState::Foreground);
    app.shows(Connection::Connected).await;
}

/// The app is not suspended before a write is over.
#[tokio::test]
async fn the_system_waits_for_a_write() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let rests = app.online.resting.rest().await.unwrap();
    let writes = rests.may_write().await;
    app.host.set_lifecycle(LifecycleState::Background);
    let mut suspended = Box::pin(app.online.rest_in_background());
    let waits = takes(&world, SECOND, async {
        tokio::select! {
            () = &mut suspended => panic!("it is suspended in the middle of a write"),
            () = world.clock.sleep(Duration::from_secs(60)) => {}
        }
    });
    waits.await;
    drop(writes);
    takes(&world, SECOND, suspended).await;
    assert!(rests.may_write().now_or_never().is_none());
    app.host.set_lifecycle(LifecycleState::Foreground);
    drop(rests.may_write().await);
    drop(rests);
    app.shows(Connection::Connected).await;
}
