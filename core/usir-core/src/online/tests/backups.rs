// SPDX-License-Identifier: AGPL-3.0-only

//! Backup files of the account on the phone, from the login to the file.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use usir_security::backup::export::Exported;
use usir_security::backup::origin::{Origin, has_keys};
use usir_security::password::Password;
use usir_security::provider::SetUp;
use usir_types::archive::{ConversationKind, ConversationRecord, FileRole, MessageRecord, Mutation, Window};
use usir_types::error::codes;
use usir_types::secret_store::codes::LOCKED;
use usir_types::{Archive, ConversationId, MessageId, Timestamp};

use super::*;
use crate::SystemClock;
use crate::backup_files::BackupFile;
use crate::backup_files::tests::put_file;
use crate::test_phone::{BOB, KEY, KEY_NAME, SEED_NAME, code_for, from_words, keys_phone, list};

pub(super) const PASSWORD: &str = "correct horse battery";

fn chat() -> ConversationId {
    ConversationId::new("dm/!room:fake.usir.test")
}

impl App {
    /// Has a chat with a message.
    pub(super) async fn has_a_message(&self) {
        let sender = UserId::new("@bob:fake.usir.test");
        let conversation = ConversationRecord {
            id: chat(),
            kind: ConversationKind::Direct,
            room_id: None,
            last_activity: Timestamp::from_millis(5),
            data: json!({}),
        };
        let message = MessageRecord {
            conversation: chat(),
            id: MessageId::new("m"),
            sender,
            timestamp: Timestamp::from_millis(5),
            event_id: None,
            content: json!({ "msgtype": "m.text", "body": "Hi" }),
        };
        let all = vec![Mutation::PutConversation(conversation), Mutation::PutMessage(message)];
        self.account.state().archive.unwrap().commit(all).await.unwrap();
    }

    /// Writes a backup of what there is now into `dir`.
    pub(super) async fn writes_a_backup(&self, dir: &TempDir, name: &str) -> (PathBuf, Exported) {
        let backup = self.online.for_backup().await.unwrap();
        let path = dir.path().join(name);
        let exported = write(backup, &path).await.unwrap();
        (path, exported)
    }

    async fn origin_of(&self, file: &BackupFile) -> Origin {
        let (device, origin) = self.online.backup_origin(file.front()).await.unwrap();
        assert_eq!(device, self.login().device_id);
        origin
    }

    async fn why_no_backup(&self) -> String {
        let why = self.online.for_backup().await.err().expect("there is one").code;
        assert_eq!(self.online.backup_has_keys().await.unwrap_err().code, why);
        why
    }

    /// Whether a backup has the keys now. The app hears it before it writes
    /// one.
    async fn backs_up_its_keys(&self) -> bool {
        let says = self.online.backup_has_keys().await.unwrap();
        let backup = self.online.for_backup().await.unwrap();
        assert_eq!(has_keys(&backup.front), says);
        says
    }

    pub(super) async fn logs_in_with_the_key(&self, world: &World) {
        let (server, granted) = (world.address(), world.grant_key());
        let entering = self.account.enter_with_key(&server, &granted, from_words(KEY));
        entering.await.unwrap();
    }

    /// The login ends for `reason`, and the messages stay.
    pub(super) async fn login_ends(&self, world: &World, reason: Reason) {
        let Login { device, .. } = self.login();
        match reason {
            Reason::LoggedOut => self.account.log_out(true).await.unwrap(),
            Reason::AccountDeleted => {
                let logins = self.phone.logins(&self.account);
                if let Some(reauth) = logins.delete_account(true).await.unwrap() {
                    let code = code_for(world, &reauth).await;
                    reauth.verify_code(&code, None).await.unwrap();
                }
            }
            Reason::LogInAgain => {
                let user = device.matrix.session().unwrap().user_id;
                world.server.matrix().expire_logins(&user);
            }
            // The one that it is for, or another device logs this one out.
            _ => device.matrix.log_out().await.unwrap(),
        }
        self.is_over(reason).await;
    }

    #[track_caller]
    fn is_over(&self, reason: Reason) -> impl Future<Output = ()> {
        eventually(move || stands(&self.account) == (Phase::ReadOnly, Some(reason)))
    }
}

/// The app on the phone of a key identity.
pub(super) async fn with_a_key(world: &World) -> App {
    let (phone, account, _) = keys_phone(world).await;
    phone.close(account).await;
    let app = App::open(world, phone).await;
    app.has_set_up(SetUp::Ready).await;
    app
}

pub(super) async fn write(backup: ForBackup, path: &Path) -> usir_types::Result<Exported> {
    let password = Password::new(PASSWORD);
    let rng = Arc::new(SeededRng::new(1));
    backup.write(path.to_owned(), password, rng, |_| Ok(())).await
}

pub(super) async fn open(path: PathBuf) -> BackupFile {
    BackupFile::open(path, PASSWORD).await.unwrap()
}

/// Whether the message is in the file.
async fn has_the_message(dir: &TempDir, file: &BackupFile) -> bool {
    let read = file
        .read(dir.path(), Arc::new(SeededRng::new(2)), |_| Ok(()))
        .await
        .unwrap();
    let messages = read.archive().messages(&chat(), Window::Latest { limit: 9 }).await;
    messages.unwrap().len() == 1
}

/// The keys of a regular account are there as long as it is logged in, and its
/// messages for as long as the user keeps them.
#[tokio::test]
async fn a_backup_has_what_the_phone_has() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(&world, Phone::new(&world)).await;
    assert_eq!(app.why_no_backup().await, codes::NO_SESSION);
    world.log_in(&app.account, ALICE).await.unwrap();
    app.has_set_up(SetUp::Ready).await;
    app.has_a_message().await;
    let crypto = app.login().device.crypto;
    let keys = crypto.export_private_keys().await.unwrap().cross_signing.unwrap();

    let archive = app.account.state().archive.unwrap();
    put_file(&*archive, &chat(), "m", FileRole::Picture, b"a picture").await;
    let without = app.online.for_backup().await.unwrap().without_files();
    let exported = write(without, &dir.path().join("without.usir")).await.unwrap();
    assert_eq!((exported.messages, exported.files), (1, 0));

    let (path, exported) = app.writes_a_backup(&dir, "a.usir").await;
    assert_eq!((exported.conversations, exported.messages), (1, 1));
    assert_eq!((exported.files, exported.left_out), (1, 0));
    let whole = open(path).await;
    let user = app.login().device.matrix.session().unwrap().user_id;
    assert_eq!(whole.front().user_id, user);
    let master = whole.front().secrets.master.as_ref().unwrap();
    assert_eq!(master.as_bytes(), keys.master.expose());
    assert!(has_the_message(&dir, &whole).await);
    assert_eq!(app.origin_of(&whole).await, Origin::Own);
    let others = App::set_up(&world, BOB).await;
    assert_eq!(others.origin_of(&whole).await, Origin::Unknown);

    // Nothing is at work now, but it was asked for before.
    let backup = app.online.for_backup().await.unwrap();
    app.account.log_out(true).await.unwrap();
    let path = dir.path().join("b.usir");
    write(backup, &path).await.unwrap();
    assert_eq!(others.origin_of(&open(path).await).await, Origin::Unknown);
    let nobody = app.online.backup_origin(whole.front()).await.unwrap_err();
    assert_eq!(nobody.code, codes::NO_SESSION);
    drop(archive);
    let (path, exported) = app.writes_a_backup(&dir, "c.usir").await;
    assert_eq!((exported.messages, exported.room_keys, exported.files), (1, 0, 1));
    let to_read = open(path).await;
    assert_eq!(to_read.front().secrets, Default::default());
    assert!(has_the_message(&dir, &to_read).await);

    // The next login of the account does not have those keys either.
    world.log_in(&app.account, ALICE).await.unwrap();
    app.shows(Connection::Connected).await;
    assert_eq!(app.origin_of(&whole).await, Origin::Own);
    assert_eq!(app.origin_of(&to_read).await, Origin::Unknown);
    app.account.log_out(false).await.unwrap();
    assert_eq!(app.why_no_backup().await, codes::NO_SESSION);
}

/// The file with this name in `dir` or below it.
fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    list(dir).into_iter().find_map(|path| match path.is_dir() {
        true => find(&path, name),
        false => path.ends_with(name).then_some(path),
    })
}

/// A picture that is gone from the disk is no reason to have no backup. The
/// user hears that something is missing.
#[tokio::test]
async fn a_lost_picture_is_left_out() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let app = App::set_up(&world, ALICE).await;
    app.has_a_message().await;
    let archive = app.account.state().archive.unwrap();
    put_file(&*archive, &chat(), "m", FileRole::Picture, b"a picture").await;
    let picture = archive.message_files(None, 2).await.unwrap().remove(0);
    fs::remove_file(find(app.phone.dir.path(), picture.id.as_str()).unwrap()).unwrap();
    let (path, exported) = app.writes_a_backup(&dir, "a.usir").await;
    assert_eq!((exported.messages, exported.files, exported.left_out), (1, 0, 1));
    assert!(has_the_message(&dir, &open(path).await).await);
}

/// The key of a key identity stays when its login is over, unless the user
/// ends that. Only an unlocked phone has it.
#[tokio::test]
async fn the_key_of_the_account_is_in_its_backup() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let app = with_a_key(&world).await;
    app.has_a_message().await;
    let secrets = &app.phone.edge.secrets;

    for is_logged_in in [true, false] {
        if !is_logged_in {
            // Another device logs it out.
            app.login().device.matrix.log_out().await.unwrap();
            eventually(|| app.account.state().login.is_none()).await;
        }
        secrets.set_locked(true);
        assert_eq!(app.why_no_backup().await, LOCKED);
        secrets.set_locked(false);
        let (path, _) = app.writes_a_backup(&dir, &format!("{is_logged_in}.usir")).await;
        let file = open(path).await;
        let identity = file.front().identity.as_ref().unwrap();
        assert_eq!(identity.seed.expose(), &KEY);
        assert_eq!(file.front().secrets.master.is_some(), is_logged_in);
        assert!(has_the_message(&dir, &file).await);
    }

    // Without the key there are still the messages, to be read.
    for name in [KEY_NAME, SEED_NAME] {
        secrets.lose(name);
    }
    assert!(!app.backs_up_its_keys().await);
    let (path, _) = app.writes_a_backup(&dir, "lost.usir").await;
    let file = open(path).await;
    assert!(file.front().identity.is_none());
    assert!(has_the_message(&dir, &file).await);
}

/// The keys of a regular account go with its login, however that ends. The
/// one of a key identity stays here unless it is the user who leaves: this may
/// be the only phone that has it.
#[tokio::test]
async fn a_backup_has_the_keys_that_are_on_the_phone() {
    for (reason, key_stays) in [
        (Reason::LoggedOut, false),
        (Reason::AccountDeleted, false),
        (Reason::DeviceGone, true),
        (Reason::LogInAgain, true),
    ] {
        for is_key in [false, true] {
            let world = World::new();
            let app = match is_key {
                true => with_a_key(&world).await,
                false => App::set_up(&world, ALICE).await,
            };
            assert!(app.backs_up_its_keys().await);
            app.login_ends(&world, reason).await;
            let expected = is_key && key_stays;
            assert_eq!(app.backs_up_its_keys().await, expected, "{reason:?}, {is_key}");
        }
    }
}

/// The account is on another phone by now. The user logs in here again, and
/// then it stays there after all: with the key gone from here if it was they
/// who gave up.
#[tokio::test]
async fn whoever_gives_a_takeover_up_has_no_key_for_a_backup() {
    for user_gives_up in [true, false] {
        let world = World::new();
        let app = with_a_key(&world).await;
        app.login_ends(&world, Reason::DeviceGone).await;
        let other = App::open(&world, Phone::new(&world)).await;
        other.logs_in_with_the_key(&world).await;
        app.logs_in_with_the_key(&world).await;
        assert_eq!(stands(&app.account).0, Phase::TakeoverPending);
        if user_gives_up {
            app.account.log_out(true).await.unwrap();
            app.is_over(Reason::TakeoverEnded).await;
        } else {
            app.login_ends(&world, Reason::TakeoverEnded).await;
        }
        assert_eq!(app.backs_up_its_keys().await, !user_gives_up);
    }
}

/// Neither while everything moves to another phone, nor once the account or
/// the app is gone.
#[tokio::test]
async fn a_backup_needs_the_account_at_hand() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let app = App::set_up(&world, ALICE).await;
    let rests = app.online.resting.rest().await.unwrap();
    assert_eq!(app.why_no_backup().await, codes::CLOSED);
    drop(rests);

    let path = dir.path().join("a.usir");
    let backup = app.online.for_backup().await.unwrap();
    app.account.log_out(false).await.unwrap();
    assert_eq!(write(backup, &path).await.unwrap_err().code, codes::CLOSED);
    world.log_in(&app.account, ALICE).await.unwrap();
    let backup = app.online.for_backup().await.unwrap();
    let account = app.account.states();
    drop(app);
    // What was under way can hold the account for another moment.
    for _ in 0..2000 {
        if account.has_changed().is_err() {
            break;
        }
        SystemClock.sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(write(backup, &path).await.unwrap_err().code, codes::CLOSED);
    assert!(!path.exists());
}
