// SPDX-License-Identifier: AGPL-3.0-only

//! The cases about files.

use futures::FutureExt;
use usir_types::archive::{FileOwner, FileRecord, FileRole, FileSpace, FileWriter, RecalledBy};
use usir_types::{FileId, Result};

use super::*;

/// Two chunks of the SQLCipher archive and some more.
const LONG: usize = 150_000;

/// Bytes among which no two long parts are the same.
fn content(len: usize) -> Vec<u8> {
    (0..len).map(|n| (n % 251 + n / 1000) as u8).collect()
}

/// A complete file that belongs to nothing.
async fn written(archive: &dyn Archive, content: &[u8]) -> FileId {
    let mut writer = archive.create_file(Some(content.len() as u64)).await.unwrap();
    writer.write(content).await.unwrap();
    writer.finish().await.unwrap();
    writer.id().clone()
}

/// A file with one byte that belongs to `owner`.
async fn file_of(archive: &dyn Archive, owner: FileOwner) -> FileId {
    let id = written(archive, b"1").await;
    archive.commit(vec![put(&id, owner)]).await.unwrap();
    id
}

async fn read(archive: &dyn Archive, id: &FileId) -> Result<Vec<u8>> {
    let reader = archive.open_file(id).await?;
    let content = reader.read_at(0, usize::MAX).await?;
    assert_eq!(content.len() as u64, reader.size());
    Ok(content)
}

fn put(id: &FileId, owner: FileOwner) -> Mutation {
    Mutation::PutFile { id: id.clone(), owner }
}

fn delete(id: &FileId) -> Mutation {
    Mutation::DeleteFile { id: id.clone() }
}

fn note(id: &FileId, module: &str, value: Option<Value>) -> Mutation {
    Mutation::SetFileNote {
        id: id.clone(),
        module: module.to_owned(),
        value,
    }
}

fn clear(conversation: &str, role: FileRole) -> Mutation {
    Mutation::ClearFiles {
        conversation: ConversationId::new(conversation),
        role,
    }
}

fn of(conversation: &str, message: &str, role: FileRole) -> FileOwner {
    FileOwner::Message {
        conversation: ConversationId::new(conversation),
        id: MessageId::new(message),
        role,
    }
}

fn copy(name: &str) -> FileOwner {
    FileOwner::Copy { name: name.to_owned() }
}

fn updated(conversation: &str, message: &str) -> ArchiveChange {
    ArchiveChange::MessageUpdated {
        conversation: ConversationId::new(conversation),
        id: MessageId::new(message),
    }
}

/// The names of the files of this message, in their order.
async fn names(archive: &dyn Archive, conversation: &str, message: &str) -> Vec<FileId> {
    let (conversation, message) = (ConversationId::new(conversation), MessageId::new(message));
    let files = archive.files_of(&conversation, &[message]).await.unwrap();
    let mut names: Vec<_> = files.into_iter().map(|file| file.id).collect();
    names.sort();
    names
}

fn sorted(ids: &[&FileId]) -> Vec<FileId> {
    let mut ids: Vec<_> = ids.iter().copied().cloned().collect();
    ids.sort();
    ids
}

/// An archive with these conversations, each with the messages `m1`, `m2` and
/// `m3`.
async fn with_messages(harness: &dyn ArchiveHarness, conversations: &[&str]) -> Arc<dyn Archive> {
    let archive = harness.open().await;
    let mutations = conversations.iter().flat_map(|c| {
        let messages = [("m1", 1), ("m2", 2), ("m3", 3)];
        let messages = messages.map(|(id, at)| Mutation::InsertMessage(message(c, id, at, id)));
        [Mutation::PutConversation(conversation(c, 1))]
            .into_iter()
            .chain(messages)
    });
    archive.commit(mutations.collect()).await.unwrap();
    archive
}

async fn is_gone(archive: &dyn Archive, id: &FileId) -> bool {
    let put = archive.commit(vec![put(id, copy("of what is gone"))]).await;
    // Only then is it certain that what was handed over before is done.
    let opened = archive.open_file(id).await;
    match (put.map_err(|e| e.kind), opened.map(drop).map_err(|e| e.kind)) {
        (Err(ErrorKind::NotFound), Err(ErrorKind::NotFound)) => true,
        (Ok(_), Ok(())) => false,
        (put, opened) => panic!("{put:?} {opened:?}"),
    }
}

/// What goes into a file comes out of it from anywhere, whatever the pieces
/// were in which it came.
pub async fn files_are_read_from_anywhere(harness: &dyn ArchiveHarness) {
    let archive = harness.open().await;
    for len in [0, 1, 65_535, 65_536, 65_537, 600_000] {
        let content = content(len);
        let mut writer = archive.create_file(None).await.unwrap();
        assert_eq!(writer.size(), 0);
        let mut rest = &content[..];
        for piece in [1, 0, 99, 65_536, 300_000].into_iter().cycle() {
            if rest.is_empty() {
                break;
            }
            let (now, later) = rest.split_at(piece.min(rest.len()));
            writer.write(now).await.unwrap();
            rest = later;
            assert_eq!(writer.size(), (len - rest.len()) as u64);
        }
        writer.finish().await.unwrap();
        let reader = archive.open_file(writer.id()).await.unwrap();
        assert_eq!(reader.size(), len as u64);
        for offset in [0, 1, 65_535, 65_536, len, len + 1] {
            for wanted in [0, 1, 65_537, usize::MAX] {
                let there = content.get(offset..).unwrap_or_default();
                let there = &there[..wanted.min(there.len())];
                let read = reader.read_at(offset as u64, wanted).await.unwrap();
                assert!(read == there, "{wanted} bytes from {offset} on of {len}");
            }
        }
        assert!(reader.read_at(u64::MAX, usize::MAX).await.unwrap().is_empty());
    }
}

/// Until a commit says what a file belongs to only whoever has its name finds
/// it. One that is not complete then is gone when nobody writes it any more.
pub async fn files_belong_to_nothing_at_first(harness: &dyn ArchiveHarness) {
    let archive = with_messages(harness, &["c"]).await;
    let mut changes = archive.changes();
    let id = written(&*archive, b"one").await;
    assert_eq!(read(&*archive, &id).await.unwrap(), b"one");
    assert!(names(&*archive, "c", "m1").await.is_empty());
    assert!(archive.message_files(None, 10).await.unwrap().is_empty());
    assert!(archive.file_space().await.unwrap().is_empty());
    assert_eq!(archive.copied_bytes().await.unwrap(), 0);
    let refused = archive.commit(vec![note(&id, "media", Some(json!(1)))]).await;
    assert_eq!(refused.unwrap_err().kind, ErrorKind::InvalidInput);
    let complete = archive.resume_file(&id).await.err().unwrap();
    assert_eq!(complete.kind, ErrorKind::NotFound);

    // A note with a file that was deleted before it does nothing.
    let noted = archive.commit(vec![delete(&id), note(&id, "media", Some(json!(1)))]);
    assert!(noted.await.unwrap().is_empty());
    assert!(is_gone(&*archive, &id).await);
    assert!(archive.commit(vec![delete(&id)]).await.unwrap().is_empty());

    let mut writer = archive.create_file(None).await.unwrap();
    writer.write(b"two").await.unwrap();
    let id = writer.id().clone();
    let nobody = archive.resume_file(&id).await.err().unwrap();
    assert!([ErrorKind::NotFound, ErrorKind::Unavailable].contains(&nobody.kind));
    drop(writer);
    assert!(is_gone(&*archive, &id).await);

    // Nobody heard of any of them.
    assert!(changes.next().now_or_never().is_none());
}

/// A file only gets a message that is there and was not taken back. When a
/// commit fails, the file is as it was before.
pub async fn files_need_a_message(harness: &dyn ArchiveHarness) {
    let archive = with_messages(harness, &["c"]).await;
    let mut taken_back = message("c", "m2", 2, "m2");
    taken_back.recall(RecalledBy::Sender);
    archive.commit(vec![Mutation::PutMessage(taken_back)]).await.unwrap();
    let id = written(&*archive, b"one").await;
    for (conversation, message) in [("no such", "m1"), ("c", "no such"), ("c", "m2")] {
        let nobody = put(&id, of(conversation, message, FileRole::Picture));
        let refused = archive.commit(vec![nobody]).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::NotFound, "{conversation} {message}");
    }
    let owner = of("c", "m1", FileRole::Picture);
    let missing = archive
        .commit(vec![put(&FileId::new("no such"), owner.clone())])
        .await
        .unwrap_err();
    assert_eq!(missing.kind, ErrorKind::NotFound);

    // All of a commit or nothing of it.
    let failing = put(&id, of("c", "no such", FileRole::Picture));
    for done in [put(&id, owner.clone()), delete(&id)] {
        assert!(archive.commit(vec![done, failing.clone()]).await.is_err());
        assert!(names(&*archive, "c", "m1").await.is_empty());
    }
    let deleted = archive.commit(vec![delete(&id), put(&id, owner.clone())]).await;
    assert_eq!(deleted.unwrap_err().kind, ErrorKind::NotFound);
    archive.commit(vec![put(&id, owner)]).await.unwrap();
    assert_eq!(names(&*archive, "c", "m1").await, sorted(&[&id]));
    assert!(archive.commit(vec![delete(&id), failing]).await.is_err());
    assert_eq!(read(&*archive, &id).await.unwrap(), b"one");
}

/// A message has one file and a small one, and a name has one copy. The file
/// that comes last stays.
pub async fn files_take_the_place_of_others(harness: &dyn ArchiveHarness) {
    let archive = with_messages(harness, &["c", "d"]).await;
    let picture = file_of(&*archive, of("c", "m1", FileRole::Picture)).await;
    let small = file_of(&*archive, of("c", "m1", FileRole::Small)).await;
    let others = [
        file_of(&*archive, of("c", "m2", FileRole::Picture)).await,
        file_of(&*archive, of("d", "m1", FileRole::Picture)).await,
        file_of(&*archive, copy("one")).await,
        file_of(&*archive, copy("two")).await,
    ];
    assert_eq!(names(&*archive, "c", "m1").await, sorted(&[&picture, &small]));

    let document = file_of(&*archive, of("c", "m1", FileRole::Document)).await;
    assert_eq!(names(&*archive, "c", "m1").await, sorted(&[&document, &small]));
    assert!(is_gone(&*archive, &picture).await);
    let smaller = file_of(&*archive, of("c", "m1", FileRole::Small)).await;
    assert_eq!(names(&*archive, "c", "m1").await, sorted(&[&document, &smaller]));
    let newer = file_of(&*archive, copy("one")).await;
    assert_eq!(archive.copied_file("one").await.unwrap().unwrap().id, newer);
    assert!(is_gone(&*archive, &others[2]).await);
    for other in [&others[0], &others[1], &others[3]] {
        assert_eq!(read(&*archive, other).await.unwrap(), b"1");
    }
    assert_eq!(archive.copied_file("three").await.unwrap(), None);

    // A file that belongs to something can come to belong to something else.
    let moved = vec![put(&document, of("c", "m2", FileRole::Voice))];
    let changes = archive.commit(moved.clone()).await.unwrap();
    assert_eq!(changes, [updated("c", "m1"), updated("c", "m2")]);
    assert_eq!(names(&*archive, "c", "m1").await, [smaller]);
    assert_eq!(names(&*archive, "c", "m2").await, [document]);
    assert!(is_gone(&*archive, &others[0]).await);
    assert!(archive.commit(moved).await.unwrap().is_empty());
}

/// Files go with their message, however that goes, and nothing brings them
/// back. Whoever reads one reads on.
pub async fn files_go_with_their_message(harness: &dyn ArchiveHarness) {
    let archive = with_messages(harness, &["c", "d"]).await;
    let stays = file_of(&*archive, of("d", "m1", FileRole::Picture)).await;
    let (c, m1) = (ConversationId::new("c"), MessageId::new("m1"));
    let mut taken_back = message("c", "m1", 1, "m1");
    taken_back.recall(RecalledBy::Admin);
    let ends = [
        Mutation::PutMessage(taken_back),
        Mutation::DeleteMessage {
            conversation: c.clone(),
            id: m1.clone(),
        },
        Mutation::DeleteConversation(c.clone()),
    ];
    for end in ends {
        let there = vec![
            Mutation::PutConversation(conversation("c", 1)),
            Mutation::PutMessage(message("c", "m1", 1, "m1")),
        ];
        archive.commit(there).await.unwrap();
        let small = file_of(&*archive, of("c", "m1", FileRole::Small)).await;
        let mut writer = archive.create_file(None).await.unwrap();
        let picture = writer.id().clone();
        archive
            .commit(vec![put(&picture, of("c", "m1", FileRole::Picture))])
            .await
            .unwrap();
        writer.write(b"on its way").await.unwrap();
        // Another text leaves them alone.
        let edited = Mutation::PutMessage(message("c", "m1", 1, "edited"));
        archive.commit(vec![edited]).await.unwrap();
        assert_eq!(names(&*archive, "c", "m1").await, sorted(&[&picture, &small]));

        let reader = archive.open_file(&small).await.unwrap();
        // One change says it all.
        assert_eq!(archive.commit(vec![end.clone()]).await.unwrap().len(), 1, "{end:?}");
        assert!(
            archive
                .files_of(&c, std::slice::from_ref(&m1))
                .await
                .unwrap()
                .is_empty()
        );
        for id in [&small, &picture] {
            assert!(is_gone(&*archive, id).await, "{end:?}");
        }
        assert_eq!(reader.read_at(0, 9).await.unwrap(), b"1");
        assert_eq!(writer.write(b"more").await.unwrap_err().kind, ErrorKind::NotFound);
        assert_eq!(writer.finish().await.unwrap_err().kind, ErrorKind::NotFound);
        drop(writer);
        assert!(is_gone(&*archive, &picture).await, "{end:?}");
        let again = archive.resume_file(&picture).await.err().unwrap();
        assert_eq!(again.kind, ErrorKind::NotFound);
    }
    assert_eq!(names(&*archive, "d", "m1").await, [stays]);
}

/// Whoever had an old key can make up a message in a backup, and a file with
/// it. When the message itself comes, the file goes with what was made up.
pub async fn made_up_files_do_not_get_to_the_message_itself(harness: &dyn ArchiveHarness) {
    let archive = with_messages(harness, &["c"]).await;
    let from_a_backup = |body| {
        let mut message = message("c", "m1", 1, body);
        assert!(message.mark_from_old_backup());
        Mutation::PutMessage(message)
    };
    let itself = Mutation::PutMessage(message("c", "m1", 1, "itself"));
    let (picture, small) = (of("c", "m1", FileRole::Picture), of("c", "m1", FileRole::Small));

    // Only the files may be made up, and the text is that of the message.
    for text in ["another text", "itself"] {
        archive.commit(vec![from_a_backup("made up")]).await.unwrap();
        let made_up = [
            file_of(&*archive, picture.clone()).await,
            file_of(&*archive, small.clone()).await,
        ];
        // Still nobody vouches for it.
        archive.commit(vec![from_a_backup(text)]).await.unwrap();
        assert_eq!(names(&*archive, "c", "m1").await, sorted(&[&made_up[0], &made_up[1]]));

        // One change says it all.
        let changes = archive.commit(vec![itself.clone()]).await.unwrap();
        assert_eq!(changes, [updated("c", "m1")]);
        assert!(names(&*archive, "c", "m1").await.is_empty());
        for id in &made_up {
            assert!(is_gone(&*archive, id).await);
        }
    }
    // Its own can come with it.
    archive.commit(vec![from_a_backup("made up")]).await.unwrap();
    let (old, new) = (
        file_of(&*archive, picture.clone()).await,
        written(&*archive, b"2").await,
    );
    archive.commit(vec![itself, put(&new, picture)]).await.unwrap();
    assert_eq!(names(&*archive, "c", "m1").await, [new]);
    assert!(is_gone(&*archive, &old).await);
}

/// Nobody could tell who wrote a message. What the phone fetched for it goes
/// when it turns out to say something else, and else stays.
pub async fn files_of_a_message_in_doubt_stay_when_it_is_the_same(harness: &dyn ArchiveHarness) {
    let archive = with_messages(harness, &["c"]).await;
    let says = |body, doubt| {
        let mut message = message("c", "m1", 1, body);
        assert!(message.set_marks(&Marks {
            doubt,
            ..Marks::default()
        }));
        Mutation::PutMessage(message)
    };
    let in_doubt = |body| says(body, Some(Doubt::HandedOver));
    let picture = of("c", "m1", FileRole::Picture);

    archive.commit(vec![in_doubt("one")]).await.unwrap();
    let file = file_of(&*archive, picture.clone()).await;
    // Nobody vouches for either.
    archive.commit(vec![in_doubt("another")]).await.unwrap();
    assert_eq!(names(&*archive, "c", "m1").await, std::slice::from_ref(&file));
    archive.commit(vec![says("another", None)]).await.unwrap();
    assert_eq!(names(&*archive, "c", "m1").await, std::slice::from_ref(&file));
    // It came with one that somebody vouches for: a later doubt changes
    // nothing about that.
    archive.commit(vec![in_doubt("another")]).await.unwrap();
    assert_eq!(names(&*archive, "c", "m1").await, std::slice::from_ref(&file));
    let changes = archive.commit(vec![says("itself", None)]).await.unwrap();
    assert_eq!(changes, [updated("c", "m1")]);
    assert!(is_gone(&*archive, &file).await);

    // A backup of the account brings it in the same way.
    let itself = |body| {
        let mut message = message("c", "m1", 1, body);
        message.event_id = None;
        ArchiveRow::Message(message)
    };
    for (body, stays) in [("one", true), ("itself", false)] {
        archive.commit(vec![in_doubt("one")]).await.unwrap();
        let file = file_of(&*archive, picture.clone()).await;
        archive.import(vec![itself(body)]).await.unwrap();
        assert_eq!(is_gone(&*archive, &file).await, !stays, "{body}");
    }
}

/// Adds the rest of `content` to a file, and says that it is complete.
async fn add_rest(mut writer: Box<dyn FileWriter>, content: &[u8]) {
    let there = usize::try_from(writer.size()).unwrap();
    writer.write(&content[there..]).await.unwrap();
    writer.finish().await.unwrap();
}

/// What was there of a file that broke off can be read, and somebody can go on
/// from there, one at a time.
pub async fn files_go_on_from_where_they_broke_off(harness: &dyn ArchiveHarness) {
    let archive = with_messages(harness, &["c"]).await;
    let mut changes = archive.changes();
    let content = content(LONG);
    let mut writer = archive.create_file(Some(LONG as u64)).await.unwrap();
    let id = writer.id().clone();
    archive
        .commit(vec![put(&id, of("c", "m1", FileRole::Picture))])
        .await
        .unwrap();
    writer.write(&content[..LONG - 1]).await.unwrap();
    let busy = archive.resume_file(&id).await.err().unwrap();
    assert_eq!((busy.kind, busy.code.as_str()), (ErrorKind::Unavailable, codes::BUSY));
    let while_written = archive.open_file(&id).await.unwrap();
    drop(writer);

    let writer = archive.resume_file(&id).await.unwrap();
    assert!((1..LONG as u64).contains(&writer.size()), "{}", writer.size());
    let file = archive
        .files_of(&ConversationId::new("c"), &[MessageId::new("m1")])
        .await;
    let [file] = &file.unwrap()[..] else { panic!("one file") };
    assert_eq!((&file.id, file.size), (&id, None));
    let broken = archive.open_file(&id).await.unwrap();
    assert_eq!(broken.size(), writer.size());
    add_rest(writer, &content).await;
    // Both stay as they were when they were opened.
    for reader in [while_written, broken] {
        let there = usize::try_from(reader.size()).unwrap();
        assert!(reader.read_at(0, usize::MAX).await.unwrap() == content[..there]);
        assert!(there < LONG);
    }
    assert!(read(&*archive, &id).await.unwrap() == content);
    let complete = archive.resume_file(&id).await.err().unwrap();
    assert_eq!(complete.kind, ErrorKind::NotFound);
    for _ in ["came", "was completed"] {
        assert_eq!(changes.next().await.unwrap(), [updated("c", "m1")]);
    }
    assert!(changes.next().now_or_never().is_none());

    // One that nothing was written to yet.
    let writer = archive.create_file(None).await.unwrap();
    let id = writer.id().clone();
    archive.commit(vec![put(&id, copy("one"))]).await.unwrap();
    drop(writer);
    assert!(read(&*archive, &id).await.unwrap().is_empty());
    add_rest(archive.resume_file(&id).await.unwrap(), &content).await;
    let copied = archive.copied_file("one").await.unwrap().unwrap();
    assert_eq!((copied.id, copied.size), (id, Some(LONG as u64)));
    assert!(changes.next().now_or_never().is_none(), "nobody hears of a copy");
}

/// The files of a role are cleared together, in one conversation, but for
/// those that a module needs.
pub async fn files_are_cleared_by_their_role(harness: &dyn ArchiveHarness) {
    let archive = with_messages(harness, &["c", "d"]).await;
    let mut there = Vec::new();
    for (conversation, message, role) in [
        ("c", "m3", FileRole::Picture),
        ("c", "m1", FileRole::Picture),
        ("c", "m2", FileRole::Picture),
        ("c", "m1", FileRole::Small),
        ("d", "m1", FileRole::Picture),
        ("d", "m2", FileRole::Document),
        ("d", "m3", FileRole::Voice),
    ] {
        there.push(file_of(&*archive, of(conversation, message, role)).await);
    }
    let copied = file_of(&*archive, copy("one")).await;
    let needed = vec![
        note(&there[2], "media", Some(json!({ "waits": true }))),
        note(&there[2], "community", Some(Value::Null)),
    ];
    // Nobody but the module cares about its notes.
    assert!(archive.commit(needed).await.unwrap().is_empty());

    let cleared = archive.commit(vec![clear("c", FileRole::Picture)]).await.unwrap();
    assert_eq!(cleared, [updated("c", "m1"), updated("c", "m3")]);
    assert_eq!(names(&*archive, "c", "m1").await, [there[3].clone()]);
    assert_eq!(names(&*archive, "c", "m2").await, [there[2].clone()]);
    assert!(names(&*archive, "c", "m3").await.is_empty());
    for role in [FileRole::Document, FileRole::Voice] {
        assert!(archive.commit(vec![clear("c", role)]).await.unwrap().is_empty());
    }
    assert!(
        archive
            .commit(vec![clear("no such", FileRole::Picture)])
            .await
            .unwrap()
            .is_empty()
    );
    let cleared = archive.commit(vec![clear("d", FileRole::Document)]).await.unwrap();
    assert_eq!(cleared, [updated("d", "m2")]);
    for id in [&there[4], &there[6], &copied] {
        assert_eq!(read(&*archive, id).await.unwrap(), b"1");
    }

    // It needs all of its notes gone.
    for (module, left) in [("media", 1), ("community", 0)] {
        let without = vec![note(&there[2], module, None), clear("c", FileRole::Picture)];
        assert_eq!(archive.commit(without).await.unwrap().len(), 1 - left);
        assert_eq!(names(&*archive, "c", "m2").await.len(), left);
    }
}

/// A module finds the files that it has something to do with in the order in
/// which they came.
pub async fn files_have_notes(harness: &dyn ArchiveHarness) {
    let archive = with_messages(harness, &["c"]).await;
    let mut ids = Vec::new();
    for _ in 0..5 {
        ids.push(written(&*archive, b"1").await);
    }
    let came = [3, 0, 4, 1, 2].map(|n| ids[n].clone());
    let owners = [
        of("c", "m1", FileRole::Picture),
        copy("one"),
        of("c", "m1", FileRole::Small),
        of("c", "m2", FileRole::Voice),
        copy("two"),
    ];
    for (id, owner) in came.iter().zip(&owners) {
        let mutations = vec![
            put(id, owner.clone()),
            note(id, "media", Some(json!({ "tries": 1 }))),
            note(id, "dm", Some(json!("once"))),
        ];
        archive.commit(mutations).await.unwrap();
    }
    let expected = |notes: Value| -> Vec<FileRecord> {
        let notes = notes.as_object().unwrap();
        let files = came.iter().zip(&owners).map(|(id, owner)| FileRecord {
            id: id.clone(),
            owner: owner.clone(),
            size: Some(1),
            notes: notes.clone().into_iter().collect(),
        });
        files.collect()
    };
    let noted = archive.noted_files("media").await.unwrap();
    assert_eq!(noted, expected(json!({ "media": { "tries": 1 }, "dm": "once" })));
    assert!(archive.noted_files("community").await.unwrap().is_empty());

    let change = |id| [note(id, "media", Some(json!({ "tries": 2 }))), note(id, "dm", None)];
    let mutations = came.iter().rev().flat_map(change);
    archive.commit(mutations.collect()).await.unwrap();
    let noted = archive.noted_files("media").await.unwrap();
    assert_eq!(noted, expected(json!({ "media": { "tries": 2 } })));
    assert!(archive.noted_files("dm").await.unwrap().is_empty());

    // They go with the file, and nobody minds one that is gone.
    let gone = vec![delete(&came[0]), note(&came[0], "media", Some(json!(3)))];
    archive.commit(gone).await.unwrap();
    let noted = archive.noted_files("media").await.unwrap();
    assert_eq!(noted, expected(json!({ "media": { "tries": 2 } }))[1..]);
}

/// Copies go the oldest first, and only as many as have to.
pub async fn copies_go_the_oldest_first(harness: &dyn ArchiveHarness) {
    let archive = with_messages(harness, &["c"]).await;
    let mut ids = Vec::new();
    for _ in 0..4 {
        ids.push(written(&*archive, &[7; 10]).await);
    }
    let came = [2, 0, 3, 1].map(|n| ids[n].clone());
    for (n, id) in came.iter().enumerate() {
        archive.commit(vec![put(id, copy(&n.to_string()))]).await.unwrap();
    }
    let of_a_message = file_of(&*archive, of("c", "m1", FileRole::Picture)).await;
    let half = archive.create_file(None).await.unwrap();
    archive.commit(vec![put(half.id(), copy("half"))]).await.unwrap();
    for (bytes, left) in [(u64::MAX, 4), (40, 4), (39, 3), (30, 3), (11, 1), (0, 0)] {
        let trimmed = archive.commit(vec![Mutation::TrimCopies { bytes }]).await.unwrap();
        assert!(trimmed.is_empty(), "nobody hears of a copy");
        assert_eq!(archive.copied_bytes().await.unwrap(), left * 10, "{bytes}");
        for (n, id) in came.iter().enumerate() {
            let there = archive.copied_file(&n.to_string()).await.unwrap().map(|file| file.id);
            assert_eq!(there.as_ref(), (n as u64 >= 4 - left).then_some(id), "{bytes} {n}");
        }
    }
    assert!(
        archive.copied_file("half").await.unwrap().is_some(),
        "it takes no space yet"
    );
    assert_eq!(names(&*archive, "c", "m1").await, [of_a_message]);
}

/// What the files of messages take, and which ones a backup takes along: those
/// that are complete.
pub async fn files_take_space(harness: &dyn ArchiveHarness) {
    let archive = with_messages(harness, &["c", "d", "e"]).await;
    let mut there = Vec::new();
    for (conversation, message, role, len) in [
        ("c", "m1", FileRole::Picture, 100),
        ("c", "m2", FileRole::Small, 1),
        ("c", "m3", FileRole::Picture, 10),
        ("d", "m1", FileRole::Picture, 0),
        ("d", "m2", FileRole::Voice, 1000),
    ] {
        let id = written(&*archive, &content(len)).await;
        archive
            .commit(vec![put(&id, of(conversation, message, role))])
            .await
            .unwrap();
        there.push(id);
    }
    let copied = written(&*archive, &content(5)).await;
    // Two that are not complete, next to one that is.
    let begun = 10 * 65_536;
    let mut halves = Vec::new();
    for message in ["m1", "m2"] {
        let mut half = archive.create_file(None).await.unwrap();
        half.write(&content(begun)).await.unwrap();
        archive
            .commit(vec![put(half.id(), of("e", message, FileRole::Document))])
            .await
            .unwrap();
        halves.push(half);
    }
    let whole = written(&*archive, &content(7)).await;
    let rest = vec![
        put(&whole, of("e", "m3", FileRole::Document)),
        put(&copied, copy("one")),
        note(&there[0], "media", Some(json!("on its way"))),
    ];
    archive.commit(rest).await.unwrap();
    there.push(whole);

    let space = |conversation: &str, role, files, bytes| FileSpace {
        conversation: ConversationId::new(conversation),
        role,
        files,
        bytes,
        begun_bytes: 0,
    };
    let mut spaces = archive.file_space().await.unwrap();
    spaces.sort_by_key(|space| (space.conversation.clone(), space.role));
    // It may take a little more than what is in it, and the last of it may
    // not be there yet.
    let half_there = std::mem::take(&mut spaces[4].begun_bytes);
    let begun = 2 * begun as u64;
    assert!((begun * 3 / 4..begun * 11 / 10).contains(&half_there), "{half_there}");
    let expected = [
        space("c", FileRole::Picture, 2, 110),
        space("c", FileRole::Small, 1, 1),
        space("d", FileRole::Picture, 1, 0),
        space("d", FileRole::Voice, 1, 1000),
        space("e", FileRole::Document, 1, 7),
    ];
    assert_eq!(spaces, expected);
    assert_eq!(archive.copied_bytes().await.unwrap(), 5);
    assert!(archive.bytes().await.unwrap() > 0);

    there.sort();
    for limit in [1, 2, 100] {
        let mut found: Vec<FileId> = Vec::new();
        loop {
            let more = archive.message_files(found.last(), limit).await.unwrap();
            assert!(more.len() <= limit);
            if more.is_empty() {
                break;
            }
            found.extend(more.into_iter().map(|file| file.id));
        }
        assert_eq!(found, there, "{limit}");
    }
    // The one that the last call ended with need not be there any more.
    archive.commit(vec![delete(&there[1])]).await.unwrap();
    let next = archive.message_files(Some(&there[1]), 1).await.unwrap();
    assert_eq!(next[0].id, there[2]);
}

/// Whoever shows a message hears that its files came, were completed or went,
/// and once is enough.
pub async fn files_change_their_message(harness: &dyn ArchiveHarness) {
    let archive = with_messages(harness, &["c"]).await;
    let (picture, small) = (written(&*archive, b"1").await, written(&*archive, b"2").await);
    let whole = vec![
        Mutation::InsertMessage(message("c", "m4", 4, "m4")),
        put(&picture, of("c", "m4", FileRole::Picture)),
        put(&small, of("c", "m4", FileRole::Small)),
    ];
    let added = ArchiveChange::MessageAdded {
        conversation: ConversationId::new("c"),
        id: MessageId::new("m4"),
    };
    assert_eq!(archive.commit(whole).await.unwrap(), [added]);

    let other = written(&*archive, b"3").await;
    let steps = [
        vec![delete(&small), delete(&picture)],
        vec![put(&other, of("c", "m4", FileRole::Voice))],
        vec![clear("c", FileRole::Voice)],
    ];
    for step in steps {
        assert_eq!(
            archive.commit(step.clone()).await.unwrap(),
            [updated("c", "m4")],
            "{step:?}"
        );
    }
    let copied = written(&*archive, b"4").await;
    for step in [put(&copied, copy("one")), delete(&copied)] {
        assert!(
            archive.commit(vec![step]).await.unwrap().is_empty(),
            "nobody hears of a copy"
        );
    }
}
