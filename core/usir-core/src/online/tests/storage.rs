// SPDX-License-Identifier: AGPL-3.0-only

//! What takes up space on the phone, and how the user makes room.

use std::fs;

use usir_store::SqlArchive;
use usir_types::archive::{ConversationKind, ConversationRecord, FileOwner, FileRole, MessageRecord, Mutation};
use usir_types::error::codes;
use usir_types::{Archive, ConversationId, MessageId, Result, Timestamp, UsirError};

use super::*;

fn id(name: &str) -> ConversationId {
    ConversationId::new(name)
}

/// A conversation, with what its pictures and its files take.
fn of(name: &str, pictures: u64, files: u64) -> ConversationUse {
    ConversationUse {
        conversation: id(name),
        pictures,
        files,
    }
}

impl App {
    /// Conversations and files of all kinds, each of which has a message.
    async fn has_files(&self) {
        let archive = self.archive().await;
        for (n, (conversation, role, bytes)) in [
            ("b", FileRole::Picture, 100),
            ("a", FileRole::Picture, 10),
            ("c", FileRole::Voice, 5000),
            ("a", FileRole::Document, 150),
            ("a", FileRole::Document, 50),
            ("c", FileRole::Small, 500),
            ("d", FileRole::Document, 101),
        ]
        .into_iter()
        .enumerate()
        {
            let owner = message(&archive, conversation, n, role).await;
            put_file(&archive, owner, bytes, true).await;
        }
        let name = "picture/1".to_owned();
        put_file(&archive, FileOwner::Copy { name }, 7, true).await;
    }

    /// The conversations that have pictures and files, and what the copies
    /// take.
    async fn uses(&self) -> (Vec<ConversationUse>, u64) {
        let StorageUse {
            conversations, copies, ..
        } = self.online.storage_use().await.unwrap();
        (conversations, copies)
    }
}

/// The `n`th message there is, which is to have a file of this `role`.
async fn message(archive: &SqlArchive, conversation: &str, n: usize, role: FileRole) -> FileOwner {
    let (conversation, id) = (id(conversation), MessageId::new(n.to_string()));
    let mutations = vec![
        Mutation::PutConversation(ConversationRecord {
            id: conversation.clone(),
            kind: ConversationKind::Channel,
            room_id: None,
            last_activity: Timestamp::from_millis(0),
            data: json!({}),
        }),
        Mutation::InsertMessage(MessageRecord {
            conversation: conversation.clone(),
            id: id.clone(),
            sender: UserId::new("@bob:fake.usir.test"),
            timestamp: Timestamp::from_millis(0),
            event_id: None,
            content: json!({}),
        }),
    ];
    archive.commit(mutations).await.unwrap();
    FileOwner::Message { conversation, id, role }
}

/// Writes a file, or only the first `bytes` of one.
async fn put_file(archive: &SqlArchive, owner: FileOwner, bytes: usize, is_whole: bool) {
    let mut file = archive.create_file(None).await.unwrap();
    file.write(&vec![1; bytes]).await.unwrap();
    let id = file.id().clone();
    if is_whole {
        file.finish().await.unwrap();
    }
    archive.commit(vec![Mutation::PutFile { id, owner }]).await.unwrap();
}

const PICTURES_AND_FILES: [FileRole; 2] = [FileRole::Picture, FileRole::Document];

fn no_step(_: u64, _: u64) -> Result<()> {
    Ok(())
}

#[tokio::test]
async fn the_phone_says_what_takes_up_space() {
    let world = World::new();
    let app = App::open(&world, Phone::new(&world)).await;
    let nobody = app.online.storage_use().await.unwrap_err();
    assert_eq!(nobody.code, codes::NO_SESSION);
    world.log_in(&app.account, ALICE).await.unwrap();
    assert_eq!(app.uses().await, (vec![], 0));

    app.has_files().await;
    let (a, b, d) = (of("a", 10, 200), of("b", 100, 0), of("d", 0, 101));
    assert_eq!(app.uses().await, (vec![a, d, b], 7));

    // What the device has counts as well, wherever it is in there.
    let messages = async || app.online.storage_use().await.unwrap().messages;
    let before = messages().await;
    assert!(before > app.archive().await.bytes().await.unwrap() + 5500);
    let stores = fs::read_dir(app.phone.dir.path().join("matrix")).unwrap();
    let store = stores.map(|entry| entry.unwrap().path()).next().unwrap();
    fs::write(store.join("rooms"), vec![0; 3 << 20]).unwrap();
    assert!((3 << 20..4 << 20).contains(&messages().await), "{before}");

    // So does what has come of a file so far. It goes with the others.
    let archive = app.archive().await;
    let owner = message(&archive, "b", 7, FileRole::Document).await;
    put_file(&archive, owner, 1 << 20, false).await;
    let (all, _) = app.uses().await;
    assert_eq!((&all[0].conversation, all[0].pictures), (&id("b"), 100));
    assert!((900_000..1_100_000).contains(&all[0].files), "{all:?}");
    let room = app.online.making_room();
    room.clear_files(&[id("b")], &[FileRole::Document], no_step)
        .await
        .unwrap();
    assert_eq!(
        app.uses().await,
        (vec![of("a", 10, 200), of("d", 0, 101), of("b", 100, 0)], 7)
    );
}

#[tokio::test]
async fn the_user_clears_pictures_and_files() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    app.has_files().await;
    let room = app.online.making_room();
    let steps = Mutex::new(Vec::new());
    let step = |done, all| {
        steps.lock().unwrap().push((done, all));
        Ok(())
    };

    // One kind of two conversations, of which one has none, and one that is
    // not there.
    let some = [id("a"), id("b"), id("no such")];
    room.clear_files(&some, &[FileRole::Document], step).await.unwrap();
    assert_eq!(*steps.lock().unwrap(), [(0, 2)]);
    let (a, b, d) = (of("a", 10, 0), of("b", 100, 0), of("d", 0, 101));
    assert_eq!(app.uses().await, (vec![d.clone(), b.clone(), a], 7));

    // It stops where the user stops it.
    let stopped = |done, all| match done {
        0 => step(done, all),
        _ => Err(UsirError::invalid_input("enough")),
    };
    let all = ["a", "b", "c", "d"].map(id);
    let enough = room.clear_files(&all, &PICTURES_AND_FILES, stopped).await;
    assert_eq!(enough.unwrap_err().message, "enough");
    assert_eq!(app.uses().await, (vec![d, b], 7));

    steps.lock().unwrap().clear();
    room.clear_files(&all, &PICTURES_AND_FILES, step).await.unwrap();
    assert_eq!(*steps.lock().unwrap(), [(0, 2), (1, 2)]);
    assert_eq!(app.uses().await, (vec![], 7));
    let spaces = app.archive().await.file_space().await.unwrap();
    let roles: Vec<_> = spaces.into_iter().map(|space| space.role).collect();
    assert_eq!(roles, [FileRole::Small, FileRole::Voice], "they belong to the messages");

    room.clear_copies().await.unwrap();
    assert_eq!(app.uses().await, (vec![], 0));
}

/// An old phone that only shows the messages is full as well. But nothing
/// changes while everything rests, as while a backup comes in.
#[tokio::test]
async fn somebody_who_is_logged_out_makes_room_too() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    app.has_files().await;
    let full = app.uses().await;
    let room = app.online.making_room();
    let all = ["a", "b", "d"].map(id);
    let clear = async || room.clear_files(&all, &PICTURES_AND_FILES, no_step).await;

    let rests = app.online.resting.rest().await.unwrap();
    assert_eq!(clear().await.unwrap_err().code, codes::CLOSED);
    assert_eq!(room.clear_copies().await.unwrap_err().code, codes::CLOSED);
    assert_eq!(app.uses().await, full);
    drop(rests);

    app.account.log_out(true).await.unwrap();
    assert_eq!(app.uses().await, full);
    clear().await.unwrap();
    room.clear_copies().await.unwrap();
    assert_eq!(app.uses().await, (vec![], 0));

    app.account.log_out(false).await.unwrap();
    assert_eq!(clear().await.unwrap_err().code, codes::NO_SESSION);
    assert_eq!(room.clear_copies().await.unwrap_err().code, codes::NO_SESSION);
}
