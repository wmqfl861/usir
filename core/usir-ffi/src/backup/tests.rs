// SPDX-License-Identifier: AGPL-3.0-only

//! Backup files, from what the app calls to what is in them.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use usir_core::SystemClock;
use usir_core::online::Connection;
use usir_security::backup::codes as backup_codes;
use usir_security::links::Site;
use usir_testkit::archive::MemoryArchive;
use usir_testkit::platform::SeededRng;
use usir_types::archive::{ConversationRecord, FileOwner, FileRole, MessageRecord, Mutation, Window};
use usir_types::error::codes;
use usir_types::identity::codes as identity_codes;
use usir_types::matrix::codes as matrix_codes;
use usir_types::{Clock as _, ErrorKind, MessageId, Rng, RoomId, UserId};

use super::*;
use crate::api::app::NetworkKind;
use crate::api::backup::{BackupFile, BackupInfo};
use crate::api::chats::ChatState;
use crate::api::communities::{CommunitiesApi, NewCommunity};
use crate::api::community::JoinMode;
use crate::api::conversation::{NewContent, NewMessage, WindowStart};
use crate::api::security::SecurityApi;
use crate::communities;
use crate::session::tests::chats::{by_id, request};
use crate::session::tests::{Phone, World, cache};

pub(crate) const PASSWORD: &str = "a boat on the lake";

impl Phone {
    async fn exports(&self, name: &str) -> (String, TransferReport) {
        self.exports_with(name, true).await
    }

    async fn exports_with(&self, name: &str, with_files: bool) -> (String, TransferReport) {
        let (backup, path) = (self.backup(), self.file(name));
        let task = backup.export_backup(path.clone(), PASSWORD.to_owned(), with_files);
        let report = task.await.unwrap().wait().await.unwrap();
        (path, report)
    }

    /// Puts a picture to the latest message of its chat, which this gives.
    async fn has_a_picture(&self, content: &[u8]) -> MessageId {
        let present = self.core.online.present().await.unwrap();
        let archive = present.archive().unwrap();
        let chat = direct_chat(&**archive).await.id;
        let latest = archive.messages(&chat, Window::Latest { limit: 1 });
        let id = latest.await.unwrap()[0].id.clone();
        put_file(&**archive, &chat, &id, FileRole::Picture, content).await;
        id
    }

    /// Writes a backup to the file `name` of this phone, whose path this
    /// gives.
    pub(crate) async fn writes_a_backup(&self, name: &str) -> String {
        self.exports(name).await.0
    }

    pub(crate) async fn opens(&self, path: &str) -> BackupFile {
        let backup = self.backup();
        backup.open_backup(path.to_owned(), PASSWORD.to_owned()).await.unwrap()
    }

    /// What somebody who has the file at `path` sees of whose it is.
    async fn origin_of(&self, path: &str) -> BackupOrigin {
        self.opens(path).await.info().origin
    }

    /// Creates a community that is called "读书会", and gives it with the
    /// room of its first channel once that is there.
    pub(crate) async fn creates_a_community(&self) -> (CommunityRef, RoomId) {
        let new = NewCommunity {
            name: "读书会".to_owned(),
            description: None,
            join_mode: JoinMode::Approval,
            retention_days: None,
        };
        let created = CommunitiesApi::new(self.core.clone()).create_community(new).await;
        let community = communities::named(&created.unwrap()).unwrap();
        for _ in 0..2000 {
            let view = communities::known(&self.core, &community).await.unwrap();
            let mut channels = view.channels.into_iter();
            if let Some(room) = channels.find_map(|channel| channel.room_id.filter(|_| channel.key == "general")) {
                return (community, RoomId::new(room));
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        panic!("the channel does not show");
    }
}

/// Puts a file to a message.
pub(crate) async fn put_file(
    archive: &dyn Archive,
    conversation: &ConversationId,
    message: &MessageId,
    role: FileRole,
    content: &[u8],
) {
    let mut file = archive.create_file(None).await.unwrap();
    file.write(content).await.unwrap();
    file.finish().await.unwrap();
    let owner = FileOwner::Message {
        conversation: conversation.clone(),
        id: message.clone(),
        role,
    };
    let id = file.id().clone();
    archive.commit(vec![Mutation::PutFile { id, owner }]).await.unwrap();
}

/// The phones of Alice and Bob, who have a chat with "Hello" in it.
pub(crate) async fn talk(world: &World) -> [Phone; 2] {
    let [alice, bob] = [world.phone().await, world.phone().await];
    let a = alice.chats_as(world, "alice@mail.test").await;
    let b = bob.chats_as(world, "bob@mail.test").await;
    for (user, name) in [(a, "Alice"), (b.clone(), "Bob")] {
        world.matrix.set_global_name(&UserId::new(user), Some(name)).unwrap();
    }
    let chat = alice.chats().start_chat(request(by_id(&b), "Hello")).await.unwrap();
    bob.list().shows(|list| !list.is_empty()).await;
    bob.chats().accept_request(chat, false).await.unwrap();
    for phone in [&alice, &bob] {
        let mut list = phone.list();
        list.shows(|list| list[0].state == ChatState::Active).await;
    }
    [alice, bob]
}

#[test]
fn the_app_hears_how_far_it_is_and_what_came_of_it() {
    let (task, reporter) = TaskHandle::start();
    let step = steps(&reporter);
    let progress = |stage| Progress {
        stage,
        done: 5,
        total: Some(7),
    };
    let names = [
        (Stage::Check, "check"),
        (Stage::Keys, "keys"),
        (Stage::Messages, "messages"),
        (Stage::Files, "files"),
    ];
    for (stage, name) in names {
        step(progress(stage)).unwrap();
        let told = TaskProgress {
            done: 5,
            total: Some(7),
            stage: name.to_owned(),
        };
        assert_eq!(TaskProgress::from(progress(stage)), told);
    }
    futures::executor::block_on(task.cancel()).unwrap();
    assert_eq!(step(progress(Stage::Keys)).unwrap_err().kind, ErrorKind::Cancelled);

    let exported = Exported {
        conversations: 1,
        messages: 2,
        room_keys: 3,
        files: 4,
        left_out: u64::MAX,
        ..Exported::default()
    };
    let report = TransferReport {
        conversations: 1,
        messages: 2,
        message_keys: 3,
        files: 4,
        left_out: u32::MAX,
        needs_update: false,
        unsent: 0,
        no_message_keys: false,
    };
    assert_eq!(TransferReport::from(exported), report);

    let imported = Imported {
        conversations: 1,
        messages: 2,
        room_keys: 3,
        files: 5,
        left_out: 6,
        needs_update: true,
        unsent: 7,
        damaged: true,
    };
    let report = TransferReport {
        files: 5,
        left_out: 6,
        needs_update: true,
        unsent: 7,
        ..report
    };
    assert_eq!(TransferReport::from(imported), report);
}

fn code<T>(result: Result<T, UsirError>) -> String {
    result.err().expect("an error").code
}

pub(crate) fn conversation(id: &ConversationId, kind: ConversationKind, data: Value) -> Mutation {
    Mutation::PutConversation(ConversationRecord {
        id: id.clone(),
        kind,
        room_id: None,
        last_activity: Timestamp::from_millis(0),
        data,
    })
}

pub(crate) fn message(conversation: &ConversationId, at: i64) -> Mutation {
    Mutation::PutMessage(MessageRecord {
        conversation: conversation.clone(),
        id: MessageId::new(format!("m{at}")),
        sender: UserId::new("@bob:fake.usir.test"),
        timestamp: Timestamp::from_millis(at),
        event_id: None,
        content: json!({ "msgtype": "m.text", "body": "Hi" }),
    })
}

/// The place `at` which messages are missing.
fn gap(conversation: &ConversationId, at: i64) -> Mutation {
    let Mutation::PutMessage(mut gap) = message(conversation, at) else {
        unreachable!("a message");
    };
    gap.content = json!({ "org.usir.local": { "gap": "g" } });
    Mutation::PutMessage(gap)
}

/// The direct chat of [`talk`] in `archive`.
pub(crate) async fn direct_chat(archive: &dyn Archive) -> ConversationRecord {
    let conversations = archive.conversations().await.unwrap();
    let mut chats = conversations
        .into_iter()
        .filter(|record| record.kind == ConversationKind::Direct);
    let chat = chats.next().expect("a chat");
    assert_eq!(chats.next(), None);
    chat
}

#[tokio::test]
async fn a_backup_is_read_on_a_phone_without_an_account() {
    let world = World::new();
    let [alice, _bob] = talk(&world).await;
    let (path, exported) = alice.exports("a.usir").await;
    // The line that says that it has started is one as well.
    assert_eq!((exported.conversations, exported.messages), (1, 2));

    let reader = world.phone().await;
    let file = reader.opens(&path).await;
    let info = BackupInfo {
        user_id: alice.core.user_id().unwrap(),
        created_at_ms: world.clock.now().as_millis(),
        key_file: false,
        origin: BackupOrigin::Unknown,
        can_log_in: false,
    };
    assert_eq!(file.info(), info);
    let task = file.open_read_only().await.unwrap();
    let archive = task.wait().await.unwrap();
    assert_eq!(task.wait().await.err().unwrap().kind, ErrorKind::NotFound);
    drop(file);
    let nothing = MissingParts {
        damaged: false,
        left_out: 0,
        needs_update: false,
    };
    assert_eq!((archive.info(), archive.missing()), (info.clone(), nothing));
    let [chat] = &archive.conversations().await.unwrap()[..] else {
        panic!("one chat");
    };
    assert_eq!((chat.kind, chat.name.as_deref()), (ArchivedKind::Chat, Some("Bob")));
    assert!(chat.last_activity_at_ms.is_some() && chat.community_name.is_none());

    // It is there to be read, and for nothing else.
    let page = archive.open_conversation(chat.conversation_id.clone()).await.unwrap();
    page.open_window(WindowStart::Latest).await.unwrap();
    assert!(page.draft().await.unwrap().is_none());
    let hi = NewMessage {
        content: NewContent::Text {
            text: "Hi".to_owned(),
            mentions: Vec::new(),
        },
        reply_to: None,
    };
    let refused = [
        page.send(hi).await.map(drop),
        page.save_draft(None).await,
        page.mark_read("m".to_owned()).await,
        page.set_muted(true).await,
    ];
    for result in refused {
        assert_eq!(result.unwrap_err().kind, ErrorKind::Unsupported);
    }
    let missing = archive.open_conversation("dm/!nowhere".to_owned()).await;
    assert_eq!(missing.err().unwrap().kind, ErrorKind::NotFound);

    // Another file of it, which holds the messages and no keys.
    let other = "a boat on another lake";
    let again = async |password: &str| {
        let path = reader.file("b.usir");
        archive
            .export_again(path.clone(), password.to_owned(), true)
            .await
            .map(|task| (path, task))
    };
    assert_eq!(code(again("lake").await), backup_codes::PASSWORD_WEAK);
    let (path, task) = again(other).await.unwrap();
    let messages_only = TransferReport {
        message_keys: 0,
        ..exported
    };
    assert_eq!(task.wait().await.unwrap(), messages_only);
    let wrong = reader.backup().open_backup(path.clone(), PASSWORD.to_owned()).await;
    assert_eq!(code(wrong), backup_codes::WRONG_PASSWORD);
    let file = reader.backup().open_backup(path, other.to_owned()).await.unwrap();
    assert_eq!(file.info(), info);
    let same = file.open_read_only().await.unwrap().wait().await.unwrap();
    assert_eq!(
        same.conversations().await.unwrap(),
        archive.conversations().await.unwrap()
    );
}

/// The pictures, voice messages and files take the most space by far, and the
/// phone may not have it a second time.
#[tokio::test]
async fn the_files_go_along_unless_the_user_leaves_them_out() {
    let world = World::new();
    let [alice, _bob] = talk(&world).await;
    let picture = [7; 300_000];
    let of = alice.has_a_picture(&picture).await;

    let (all, report) = alice.exports_with("a.usir", true).await;
    let (some, without) = alice.exports_with("b.usir", false).await;
    assert_eq!((report.files, without.files), (1, 0));
    assert_eq!(TransferReport { files: 1, ..without }, report);
    let size = |path: &str| std::fs::metadata(path).unwrap().len();
    assert!(size(&all) > size(&some) + picture.len() as u64);

    // So it is with another file of one that is only read.
    let reader = world.phone().await;
    let read = async |path: &str| {
        let task = reader.opens(path).await.open_read_only().await.unwrap();
        task.wait().await.unwrap()
    };
    let archive = read(&all).await;
    for (name, files) in [("c.usir", 1), ("d.usir", 0)] {
        let path = reader.file(name);
        let task = archive.export_again(path.clone(), PASSWORD.to_owned(), files > 0);
        let written = task.await.unwrap().wait().await.unwrap();
        let expected = TransferReport {
            files,
            message_keys: 0,
            ..report.clone()
        };
        assert_eq!(written, expected);
        let chat = archive.conversations().await.unwrap().remove(0).conversation_id;
        let page = read(&path).await.open_conversation(chat).await.unwrap();
        let saved = reader.file(&format!("picture of {name}"));
        let is_there = page.export_attachment(of.to_string(), saved.clone()).await;
        assert_eq!(is_there.is_ok(), files > 0);
        assert_eq!(std::fs::read(saved).is_ok_and(|saved| saved == picture), files > 0);
    }

    // Nobody misses them on importing it: they are not in it.
    for (path, files) in [(all, 1), (some, 0)] {
        let file = alice.opens(&path).await;
        let imported = file.import_into_account(false).await.unwrap().wait().await.unwrap();
        assert_eq!(
            (imported.files, imported.left_out, imported.needs_update),
            (files, 0, false)
        );
    }
}

#[tokio::test]
async fn the_login_says_whose_a_file_is() {
    let world = World::new();
    let [alice, bob] = [world.phone().await, world.phone().await];
    let nobody = alice
        .backup()
        .export_backup(alice.file("a.usir"), PASSWORD.to_owned(), true)
        .await;
    assert_eq!(code(nobody), codes::NO_SESSION);
    alice.chats_as(&world, "alice@mail.test").await;
    bob.chats_as(&world, "bob@mail.test").await;
    let weak = alice
        .backup()
        .export_backup(alice.file("a.usir"), "lake".to_owned(), true)
        .await;
    assert_eq!(code(weak), backup_codes::PASSWORD_WEAK);
    let path = alice.writes_a_backup("a.usir").await;
    let file = alice.opens(&path).await;
    let info = file.info();
    assert_eq!((info.origin, info.can_log_in), (BackupOrigin::Own, false));
    assert_eq!(bob.origin_of(&path).await, BackupOrigin::Unknown);

    // It is somebody else's as soon as the login is gone, and the next one has
    // to tell anew.
    alice.auth.log_out(true).await.unwrap();
    assert_eq!(file.info().origin, BackupOrigin::Unknown);
    assert_eq!(code(file.check_origin().await), codes::NO_SESSION);
    let kept = alice.writes_a_backup("b.usir").await;
    alice.log_in(&world, "alice@mail.test").await;
    assert_eq!(file.info().origin, BackupOrigin::NotChecked);
    file.check_origin().await.unwrap();
    assert_eq!(file.info().origin, BackupOrigin::Own);
    assert_eq!(alice.origin_of(&path).await, BackupOrigin::Own);
    // The keys had gone with the login.
    assert_eq!(alice.origin_of(&kept).await, BackupOrigin::Unknown);
}

/// What the user has exported can be read when the server is gone, and this
/// phone never had the keys of the account.
#[tokio::test]
async fn a_file_opens_without_its_server() {
    let world = World::new();
    let [old, new] = [world.phone().await, world.phone().await];
    old.chats_as(&world, "alice@mail.test").await;
    let path = old.writes_a_backup("a.usir").await;
    new.log_in(&world, "alice@mail.test").await;
    new.auth.complete_takeover().await.unwrap();
    world.server.set_reachable(false);
    let file = new.opens(&path).await;
    assert_eq!(file.info().origin, BackupOrigin::NotChecked);
    let task = file.open_read_only().await.unwrap();
    assert!(!task.wait().await.unwrap().missing().damaged);
    assert_eq!(file.check_origin().await.unwrap_err().kind, ErrorKind::Network);
    assert_eq!(file.info().origin, BackupOrigin::NotChecked);
    world.server.set_reachable(true);
    file.check_origin().await.unwrap();
    assert_eq!(file.info().origin, BackupOrigin::Own);
}

/// The new phone goes on with what the old one had, once the user has agreed.
#[tokio::test]
async fn a_backup_goes_into_the_account() {
    let world = World::new();
    let [old, _bob] = talk(&world).await;
    let (path, exported) = old.exports("a.usir").await;
    let new = world.phone().await;
    let file = new.opens(&path).await;
    assert_eq!(code(file.import_into_account(false).await), backup_codes::NOT_OWN);
    new.log_in(&world, "alice@mail.test").await;
    assert_eq!(code(file.import_into_account(false).await), backup_codes::NOT_OWN);
    file.check_origin().await.unwrap();

    let stopped = file.import_into_account(false).await.unwrap();
    stopped.cancel().await.unwrap();
    assert_eq!(stopped.wait().await.unwrap_err().kind, ErrorKind::Cancelled);
    // Also while it waits, because the system has suspended the app.
    new.core.set_foreground(false);
    let rests = new.core.online.rest_in_background();
    world.meanwhile(Duration::from_millis(100), rests).await;
    let waits = file.import_into_account(true).await.unwrap();
    SystemClock.sleep(Duration::from_millis(200)).await;
    waits.cancel().await.unwrap();
    assert_eq!(waits.wait().await.unwrap_err().kind, ErrorKind::Cancelled);
    new.core.set_foreground(true);
    let task = file.import_into_account(false).await.unwrap();
    // By now it may be connected to Bob's phone. Then it says that it goes, and
    // waits a moment until that has heard it.
    let done = world.meanwhile(Duration::from_millis(100), task.wait()).await;
    assert_eq!(done.unwrap(), exported);
    let list = new.list().shows(|list| !list.is_empty()).await;
    let names: Vec<_> = list.iter().map(|chat| chat.peer_name.as_deref()).collect();
    assert_eq!((names, list[0].state), (vec![Some("Bob")], ChatState::Active));
    assert_eq!(new.opens(&path).await.info().origin, BackupOrigin::Own);
}

/// The app asks the user first whether to take the good part.
#[tokio::test]
async fn what_is_good_of_a_damaged_file_goes_into_the_account() {
    let world = World::new();
    let phone = world.phone().await;
    phone.chats_as(&world, "alice@mail.test").await;
    // What works for the account stays only as long as nobody keeps it.
    let archive = phone.core.online.present().await.unwrap().archive().unwrap().clone();
    let channel = ConversationId::of_channel(&RoomId::new("!club"));
    let mut long = vec![conversation(&channel, ConversationKind::Channel, json!({}))];
    long.extend((0..1_000).map(|at| {
        let Mutation::PutMessage(mut message) = message(&channel, at) else {
            unreachable!("a message");
        };
        message.content = json!({ "msgtype": "m.text", "body": "x".repeat(1_000) });
        Mutation::PutMessage(message)
    }));
    archive.commit(long).await.unwrap();
    let (path, exported) = phone.exports("a.usir").await;
    assert_eq!(exported.messages, 1_000);
    let whole = std::fs::read(&path).unwrap();
    std::fs::write(&path, &whole[..whole.len() - 1]).unwrap();

    let file = phone.opens(&path).await;
    let task = file.import_into_account(false).await.unwrap();
    assert_eq!(code(task.wait().await), backup_codes::DAMAGED);
    let task = file.import_into_account(true).await.unwrap();
    let part = task.wait().await.unwrap();
    assert!((1..1_000).contains(&part.messages), "{part:?}");
}

#[tokio::test]
async fn a_backup_with_a_key_logs_in() {
    let world = World::new();
    let old = world.phone().await;
    old.sign_up().await;
    let path = old.writes_a_backup("a.usir").await;
    assert_eq!(old.origin_of(&path).await, BackupOrigin::Own);
    let new = world.phone().await;
    let file = new.opens(&path).await;
    let info = file.info();
    assert_eq!(
        (info.origin, info.can_log_in, info.key_file),
        (BackupOrigin::Unknown, true, false)
    );
    file.log_in().await.unwrap();
    let info = file.info();
    assert_eq!((info.origin, info.can_log_in), (BackupOrigin::Own, false));
    assert_eq!(new.origin_of(&path).await, BackupOrigin::Own);
}

/// What the user finds everybody again with, from another account.
#[tokio::test]
async fn the_contacts_are_written_between_the_words_of_the_app() {
    let world = World::new();
    let [alice, bob] = talk(&world).await;
    let (community, _) = alice.creates_a_community().await;
    let words = || ContactsWords {
        title: "Written today\nOpen a link".to_owned(),
        contacts: "Contacts".to_owned(),
        communities: "Communities".to_owned(),
    };
    let path = alice.file("contacts.txt");
    let written = alice.backup().export_contacts(path.clone(), words()).await;
    let report = ContactsReport {
        contacts: 1,
        communities: 1,
    };
    assert_eq!(written, Ok(report));

    let books = Site::OFFICIAL.community_link(&community.server_name, community.space_id.as_str());
    let text = format!(
        "usir-contacts-v1\n\nWritten today\nOpen a link\n\nContacts\n\nBob\n{}\n\nCommunities\n\n读书会\n{}\n",
        bob.link().await,
        books.unwrap()
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), text);

    let nobody = world.phone().await;
    let refused = nobody
        .backup()
        .export_contacts(nobody.file("contacts.txt"), words())
        .await;
    assert_eq!(refused.unwrap_err().code, codes::NO_SESSION);
}

/// The user types on a new phone what they had set on the old one.
#[tokio::test]
async fn the_server_gives_back_the_keys() {
    let world = World::new();
    let [old, bob] = talk(&world).await;
    // The two may have a channel between them by now, and what goes through
    // that has no key in the backup.
    bob.core.set_network(NetworkKind::None);
    let mut connection = bob.core.online.connection();
    connection.wait_for(|now| *now == Connection::NoNetwork).await.unwrap();
    let security = SecurityApi::new(old.core.clone());
    security.set_recovery(PASSWORD.to_owned()).await.unwrap();
    let user = UserId::new(old.core.user_id().unwrap());
    let backup = || world.matrix.key_backup(&user, None).unwrap();
    let chat = old.list().shows(|list| !list.is_empty()).await[0].chat_id.clone();
    old.send(&chat, "How are you?").await;
    let has_key = async {
        for _ in 0..2000 {
            if backup().count > 0 {
                return;
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        panic!("the key does not get into the backup");
    };
    world.meanwhile(Duration::from_millis(100), has_key).await;

    let new = world.phone().await;
    let restore = async |secret: Option<&str>| {
        let secret = secret.map(str::to_owned);
        new.backup().restore_from_server(secret).await
    };
    assert_eq!(code(restore(None).await), codes::NO_SESSION);
    new.log_in(&world, "alice@mail.test").await;
    assert_eq!(code(restore(None).await), identity_codes::CROSS_SIGNING_NOT_HELD);
    let wrong = restore(Some("a boat on another lake")).await;
    assert_eq!(code(wrong), matrix_codes::RECOVERY_SECRET_WRONG);

    let stopped = restore(Some(PASSWORD)).await.unwrap();
    stopped.cancel().await.unwrap();
    assert_eq!(stopped.wait().await.unwrap_err().kind, ErrorKind::Cancelled);
    let report = async || restore(None).await.unwrap().wait().await.unwrap();
    let back = TransferReport {
        conversations: 0,
        messages: 0,
        message_keys: 1,
        files: 0,
        left_out: 0,
        needs_update: false,
        unsent: 0,
        no_message_keys: false,
    };
    assert_eq!(report().await, back);

    world.matrix.delete_key_backup(&user, &backup().version).unwrap();
    let none = TransferReport {
        message_keys: 0,
        no_message_keys: true,
        ..back
    };
    assert_eq!(report().await, none);
}

#[tokio::test]
async fn a_task_that_is_stopped_leaves_nothing() {
    let world = World::new();
    let phone = world.phone().await;
    phone.chats_as(&world, "alice@mail.test").await;
    let path = phone.file("a.usir");
    let task = phone
        .backup()
        .export_backup(path.clone(), PASSWORD.to_owned(), true)
        .await
        .unwrap();
    task.cancel().await.unwrap();
    assert_eq!(task.wait().await.unwrap_err().kind, ErrorKind::Cancelled);
    assert!(!Path::new(&path).exists());

    // The name is free again.
    let path = phone.writes_a_backup("a.usir").await;
    let task = phone.opens(&path).await.open_read_only().await.unwrap();
    task.cancel().await.unwrap();
    assert_eq!(task.wait().await.err().unwrap().kind, ErrorKind::Cancelled);
    let kept = Path::new(&phone.core.host.cache_dir).join("reading");
    for _ in 0..2000 {
        if std::fs::read_dir(&kept).unwrap().next().is_none() {
            return;
        }
        SystemClock.sleep(Duration::from_millis(5)).await;
    }
    panic!("something is left in {}", kept.display());
}

#[tokio::test]
async fn what_an_open_file_left_behind_goes_with_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let left = cache(dir.path()).join("reading").join("0123456789abcdef");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(left.join("archive.db"), "messages").unwrap();
    World::new().phone_in(dir).await;
    assert!(!left.exists());
}

/// Those in the file with something to read, with what it knows of them; the
/// latest comes first. The account is in more channels, where nobody wrote
/// anything, or from where this phone has nothing yet.
#[tokio::test]
async fn an_archive_has_the_names_that_it_knows() {
    let world = World::new();
    let [alice, _bob] = talk(&world).await;
    let (_, room) = alice.creates_a_community().await;
    let user = UserId::new(alice.core.user_id().unwrap());
    let present = alice.core.online.present().await.unwrap();
    let archive = present.archive().unwrap();
    let general = ConversationId::of_channel(&room);
    let closed = ConversationId::of_channel(&RoomId::new("!closed"));
    let newer = ConversationId::of_direct_chat(&RoomId::new("!newer"));
    let [empty, unseen] = ["!empty", "!unseen"].map(|room| ConversationId::of_channel(&RoomId::new(room)));
    let latest = world.clock.now().as_millis() + 60_000;
    let more = vec![
        conversation(&general, ConversationKind::Channel, json!({})),
        message(&general, 7),
        message(&general, latest),
        gap(&general, latest + 1),
        conversation(&closed, ConversationKind::Channel, json!({})),
        message(&closed, 5),
        conversation(&newer, ConversationKind::Direct, json!({ "v": 99 })),
        message(&newer, 6),
        conversation(&empty, ConversationKind::Channel, json!({})),
        conversation(&unseen, ConversationKind::Channel, json!({})),
        gap(&unseen, 8),
    ];
    archive.commit(more).await.unwrap();
    let list = conversations(&**archive, &user, world.clock.now()).await.unwrap();
    let rows: Vec<_> = list
        .iter()
        .map(|row| {
            let names = (row.name.as_deref(), row.community_name.as_deref());
            (&row.conversation_id[..], row.kind, names, row.last_activity_at_ms)
        })
        .collect();
    let [first, chat, rest @ ..] = &rows[..] else {
        panic!("{rows:?}");
    };
    let of_general = (Some("综合聊天"), Some("读书会"));
    let (as_chat, as_channel) = (ArchivedKind::Chat, ArchivedKind::Channel);
    assert_eq!(*first, (general.as_str(), as_channel, of_general, Some(latest)));
    assert_eq!((chat.1, chat.2), (as_chat, (Some("Bob"), None)));
    let without_names = [
        (newer.as_str(), as_chat, (None, None), Some(6)),
        (closed.as_str(), as_channel, (None, None), Some(5)),
    ];
    assert_eq!(rest, without_names);
}

/// Puts something else into one place of `value`, or takes it away.
pub(crate) fn change(value: &mut Value, rng: &dyn Rng) {
    let pick = |many: usize| rng.next_u64() as usize % many;
    match value {
        Value::Object(fields) if !fields.is_empty() && pick(8) > 0 => {
            let key = fields.keys().nth(pick(fields.len())).unwrap().clone();
            match pick(12) {
                0 => drop(fields.remove(&key)),
                1 => {
                    let field = fields.remove(&key).unwrap();
                    fields.insert(format!("{key}\u{202e}"), field);
                }
                _ => change(&mut fields[&key], rng),
            }
        }
        Value::Array(items) if !items.is_empty() && pick(8) > 0 => {
            let at = pick(items.len());
            match pick(6) {
                0 => drop(items.remove(at)),
                1 => items.push(items[at].clone()),
                _ => change(&mut items[at], rng),
            }
        }
        _ => {
            let others = [
                json!(null),
                json!(true),
                json!(0),
                json!(-1),
                json!(i64::MIN),
                json!(i64::MAX),
                json!(u64::MAX),
                json!(-1.5e300),
                json!(""),
                json!("x".repeat(3000)),
                json!("@:"),
                json!("!"),
                json!([]),
                json!({}),
            ];
            *value = others[pick(others.len())].clone();
        }
    }
}

/// Anybody can have written the file, and anything can be in it.
#[tokio::test]
async fn no_record_keeps_the_conversations_from_the_user() {
    let world = World::new();
    let [alice, _bob] = talk(&world).await;
    let (community, room) = alice.creates_a_community().await;
    let user = UserId::new(alice.core.user_id().unwrap());
    let present = alice.core.online.present().await.unwrap();
    let archive = present.archive().unwrap();
    let key = format!("space/{}", community.space_id);
    let space = archive.record("community", &key).await.unwrap().unwrap();
    let space: Value = serde_json::from_slice(&space).unwrap();
    let chat = direct_chat(&**archive).await;
    let (rng, now) = (SeededRng::new(5), world.clock.now());
    let general = ConversationId::of_channel(&room);
    let mut names = 0;
    for round in 0..2000 {
        let (mut space, mut data) = (space.clone(), chat.data.clone());
        for _ in 0..round % 4 {
            change(&mut space, &rng);
            change(&mut data, &rng);
        }
        let archive = MemoryArchive::new();
        let all = vec![
            Mutation::SetRecord {
                module: "community".to_owned(),
                key: key.clone(),
                value: Some(serde_json::to_vec(&space).unwrap()),
            },
            conversation(&general, ConversationKind::Channel, json!({})),
            message(&general, 7),
            conversation(&chat.id, ConversationKind::Direct, data.clone()),
        ];
        archive.commit(all).await.unwrap();
        let list = conversations(&archive, &user, now).await.unwrap();
        let ids: Vec<_> = list.iter().map(|row| &row.conversation_id[..]).collect();
        assert_eq!(ids, [general.as_str(), chat.id.as_str()], "{space} {data}");
        names += list.iter().filter(|row| row.name.is_some()).count();
    }
    // Most of the changes leave what the names need as it is.
    assert!(names > 1000, "{names}");
}
