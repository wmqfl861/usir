// SPDX-License-Identifier: AGPL-3.0-only

//! Backup files of the account on the phone, from the login to the file.

use std::path::{Path, PathBuf};

use tempfile::TempDir;
use usir_security::backup::export::Exported;
use usir_security::backup::origin::Origin;
use usir_security::password::Password;
use usir_security::provider::SetUp;
use usir_types::archive::{ConversationKind, ConversationRecord, MessageRecord, Mutation, Window};
use usir_types::error::codes;
use usir_types::secret_store::codes::LOCKED;
use usir_types::{Archive, ConversationId, MessageId, Timestamp};

use super::*;
use crate::backup_files::BackupFile;
use crate::test_phone::{BOB, KEY, KEY_NAME, SEED_NAME, keys_phone};

const PASSWORD: &str = "correct horse battery";

fn chat() -> ConversationId {
    ConversationId::new("dm/!room:fake.usir.test")
}

impl App {
    /// Has a chat with a message.
    async fn has_a_message(&self) {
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
    async fn writes_a_backup(&self, dir: &TempDir, name: &str) -> (PathBuf, Exported) {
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
        self.online.for_backup().await.err().expect("there is one").code
    }
}

async fn write(backup: ForBackup, path: &Path) -> usir_types::Result<Exported> {
    let password = Password::new(PASSWORD);
    let rng = Arc::new(SeededRng::new(1));
    backup.write(path.to_owned(), password, rng, |_| Ok(())).await
}

async fn open(path: PathBuf) -> BackupFile {
    BackupFile::open(path, PASSWORD).await.unwrap()
}

/// Whether the message is in the file.
async fn has_the_message(dir: &TempDir, file: &BackupFile) -> bool {
    let read = file.read(dir.path(), &SeededRng::new(2), |_| Ok(())).await.unwrap();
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

    let (path, exported) = app.writes_a_backup(&dir, "a.usir").await;
    assert_eq!((exported.conversations, exported.messages), (1, 1));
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
    let (path, exported) = app.writes_a_backup(&dir, "c.usir").await;
    assert_eq!((exported.messages, exported.room_keys), (1, 0));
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

/// The key of a key identity stays when its login is over, unless the user
/// ends that. Only an unlocked phone has it.
#[tokio::test]
async fn the_key_of_the_account_is_in_its_backup() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let (phone, account, _) = keys_phone(&world).await;
    phone.close(account).await;
    let app = App::open(&world, phone).await;
    app.has_set_up(SetUp::Ready).await;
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
    let (path, _) = app.writes_a_backup(&dir, "lost.usir").await;
    let file = open(path).await;
    assert!(file.front().identity.is_none());
    assert!(has_the_message(&dir, &file).await);
}

/// Neither while everything moves to another phone, nor once the account or
/// the app is gone.
#[tokio::test]
async fn a_backup_needs_the_account_at_hand() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let app = App::set_up(&world, ALICE).await;
    let rest = app.online.rest();
    rest.stop().await.unwrap();
    assert_eq!(app.why_no_backup().await, codes::CLOSED);
    rest.go_on().await;

    let path = dir.path().join("a.usir");
    let backup = app.online.for_backup().await.unwrap();
    app.account.log_out(false).await.unwrap();
    assert_eq!(write(backup, &path).await.unwrap_err().code, codes::CLOSED);
    world.log_in(&app.account, ALICE).await.unwrap();
    let backup = app.online.for_backup().await.unwrap();
    drop(app);
    assert_eq!(write(backup, &path).await.unwrap_err().code, codes::CLOSED);
    assert!(!path.exists());
}
