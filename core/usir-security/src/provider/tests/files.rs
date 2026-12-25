// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures, voice messages and files of messages in a backup, on their
//! way from one phone's archive to another one's.

use std::collections::{BTreeMap, HashSet};

use usir_testkit::archive::MemoryArchive;
use usir_types::archive::{
    ArchiveRow, ConversationKind, Doubt, FileOwner, FileRole, FileWriter, ImportSource, Marks, ModuleImport,
    ModuleImported, codes as archive_codes,
};
use usir_types::{ConversationId, EventId, FileId, MessageId};

use super::moving::{
    ALL, Chats, Old, conversation, front_of, importing, message, next_phone, old_phone, restored, rows, take, written,
};
use super::*;
use crate::backup::body::{BackupReader, BackupWriter};
use crate::backup::codes as backup_codes;
use crate::backup::export::{Export, Exported};
use crate::backup::files::{FileItem, OwnFiles, PIECE_BYTES, Unproven};
use crate::backup::import::{Import, Imported};
use crate::backup::origin::Origin;

/// How many bytes an import leaves free on the phone's storage.
pub(super) const SPARE: u64 = 200 * 1024 * 1024;

/// Which file it is, and what is in it.
type Contents = BTreeMap<(ConversationId, MessageId, FileRole), Vec<u8>>;

pub(super) fn owner(conversation: &str, message: &str, role: FileRole) -> FileOwner {
    FileOwner::Message {
        conversation: ConversationId::new(conversation),
        id: MessageId::new(message),
        role,
    }
}

/// A file that is whole and belongs to nothing.
async fn file(archive: &dyn Archive, content: &[u8]) -> FileId {
    let mut writer = archive.create_file(Some(content.len() as u64)).await.unwrap();
    writer.write(content).await.unwrap();
    writer.finish().await.unwrap();
    writer.id().clone()
}

/// A whole file of a message.
pub(super) async fn put(
    archive: &dyn Archive,
    conversation: &str,
    message: &str,
    role: FileRole,
    content: &[u8],
) -> FileId {
    let id = file(archive, content).await;
    let owner = owner(conversation, message, role);
    let put = Mutation::PutFile { id: id.clone(), owner };
    archive.commit(vec![put]).await.unwrap();
    id
}

/// A file of a message that is on its way from a server: the beginning of
/// it is here.
async fn begin(archive: &dyn Archive, conversation: &str, message: &str, content: &[u8]) -> Box<dyn FileWriter> {
    let mut writer = archive.create_file(None).await.unwrap();
    let put = Mutation::PutFile {
        id: writer.id().clone(),
        owner: owner(conversation, message, FileRole::Picture),
    };
    archive.commit(vec![put]).await.unwrap();
    writer.write(content).await.unwrap();
    writer
}

/// Bytes among which no piece looks like another one.
pub(super) fn bytes(len: usize) -> Vec<u8> {
    (0..len).map(|at| (at % 251 + at / 65_536) as u8).collect()
}

/// How many files [`fill_with_files`] makes.
pub(super) const FILES: u64 = 46;

/// How many of them the user hears of: not of the small one that comes with
/// its picture.
pub(super) const COUNTED: u64 = FILES - 1;

/// Files of every kind and size for the messages of
/// [`fill`](super::moving::fill).
pub(super) async fn fill_with_files(archive: &dyn Archive) {
    for (conversation, message, role, len) in [
        ("c-chat", "000001", FileRole::Picture, 2 * PIECE_BYTES + 3),
        ("c-chat", "000001", FileRole::Small, 700),
        ("c-chat", "000002", FileRole::Document, 0),
        ("c-chat", "000003", FileRole::Voice, PIECE_BYTES),
        ("a-channel", "000001", FileRole::Picture, 5),
        ("a-channel", "000002", FileRole::Voice, 6),
    ] {
        put(archive, conversation, message, role, &bytes(len)).await;
    }
    // More than go to their messages at a time.
    for n in 100..140 {
        let message = format!("{n:06}");
        put(archive, "c-chat", &message, FileRole::Picture, message.as_bytes()).await;
    }
}

/// The whole files of messages in `archive`.
pub(super) async fn contents(archive: &dyn Archive) -> Contents {
    let mut contents = Contents::new();
    for record in archive.message_files(None, usize::MAX).await.unwrap() {
        let FileOwner::Message { conversation, id, role } = record.owner else {
            panic!("the file of a message");
        };
        let content = archive.open_file(&record.id).await.unwrap();
        let content = content.read_at(0, usize::MAX).await.unwrap();
        assert_eq!(record.size, Some(content.len() as u64));
        assert!(contents.insert((conversation, id, role), content).is_none());
    }
    contents
}

/// Those that belong to this message.
fn of_message(contents: &Contents, conversation: &str, message: &str) -> Vec<(FileRole, Vec<u8>)> {
    let this = (ConversationId::new(conversation), MessageId::new(message));
    let files = contents
        .iter()
        .filter(|((conversation, message, _), _)| (conversation, message) == (&this.0, &this.1));
    files.map(|((_, _, role), content)| (*role, content.clone())).collect()
}

/// The archive of a phone, to break it.
pub(super) fn memory(archive: &SlowArchive) -> &MemoryArchive {
    &archive.archive
}

/// The old phone of a key identity with files, and what a new one takes in
/// of all of it.
async fn with_files<'a>(setup: &Setup<'a, RealIdentityHarness>, seed: u64) -> (Old<'a>, Imported) {
    let (alice, _) = old_phone(setup, seed).await;
    fill_with_files(&*alice.identity.archive).await;
    (alice, Imported { files: COUNTED, ..ALL })
}

async fn backup(phone: &Old<'_>) -> (Vec<u8>, Exported) {
    let front = phone.identity.backup_front(&phone.user_id()).await.unwrap();
    written(&phone.identity, BackupWriter::to_body(&front)).await
}

/// Every one comes to its message as it was, and only once.
#[test]
fn files_come_to_their_messages() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, all) = with_files(&setup, 1200).await;
        let (body, exported) = backup(&alice).await;
        assert_eq!((exported.files, exported.messages), (COUNTED, 700));
        assert_eq!((exported.skipped, exported.left_out, exported.cut_short), (0, 0, 0));
        let old = contents(&*alice.identity.archive).await;
        assert_eq!(old.len() as u64, FILES);

        let new = restored(&setup, &body, 1210).await;
        assert_eq!(take(&new, &body, Origin::Own).await.unwrap(), all);
        assert!(contents(&*new.archive).await == old);
        // Once more: what is there stays as it is.
        let before = new.archive.message_files(None, usize::MAX).await.unwrap();
        assert_eq!(take(&new, &body, Origin::Own).await.unwrap(), all);
        assert_eq!(new.archive.message_files(None, usize::MAX).await.unwrap(), before);
        assert_eq!(memory(&harness.archive(&new)).files_of_nobody(), 0);
    });
}

/// What a server can give again does not go along, nor what is not whole. What
/// waits to be sent does.
#[test]
fn only_whole_files_of_messages_go_along() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = old_phone(&setup, 1220).await;
        let archive = &*alice.identity.archive;
        let on_its_way = begin(archive, "c-chat", "000001", &bytes(100_000)).await;
        let picture = file(archive, b"a face").await;
        let copy = FileOwner::Copy {
            name: "avatar/bob".to_owned(),
        };
        let copy = Mutation::PutFile {
            id: picture,
            owner: copy,
        };
        archive.commit(vec![copy]).await.unwrap();
        file(archive, b"of nothing").await;
        let waits = put(archive, "c-chat", "000002", FileRole::Voice, b"hello").await;
        let note = Mutation::SetFileNote {
            id: waits,
            module: "media".to_owned(),
            value: Some(json!({ "sent": 3 })),
        };
        archive.commit(vec![note]).await.unwrap();

        let (body, exported) = backup(&alice).await;
        assert_eq!((exported.files, exported.left_out), (1, 0));
        drop(on_its_way);
        let new = restored(&setup, &body, 1230).await;
        let one = Imported { files: 1, ..ALL };
        assert_eq!(take(&new, &body, Origin::Own).await.unwrap(), one);
        let there = contents(&*new.archive).await;
        assert_eq!(there.len(), 1);
        assert_eq!(
            of_message(&there, "c-chat", "000002"),
            [(FileRole::Voice, b"hello".to_vec())]
        );
        // Nothing says how far the old phone was.
        let conversation = ConversationId::new("c-chat");
        let files = new
            .archive
            .files_of(&conversation, &[MessageId::new("000002")])
            .await
            .unwrap();
        assert!(files[0].notes.is_empty());
    });
}

/// A file that the old phone cannot read costs only itself, wherever it
/// notices, and the user hears of it once.
#[test]
fn a_file_that_cannot_be_read_costs_only_itself() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = old_phone(&setup, 1240).await;
        let archive = harness.archive(&alice.identity);
        let long = bytes(3 * PIECE_BYTES);
        let from_the_start = put(&*archive, "c-chat", "000001", FileRole::Picture, b"one").await;
        let halfway = put(&*archive, "c-chat", "000002", FileRole::Picture, &long).await;
        put(&*archive, "c-chat", "000003", FileRole::Picture, b"three").await;
        memory(&archive).damage_file(&from_the_start);
        memory(&archive).damage_file_from(&halfway, PIECE_BYTES as u64);
        let (body, exported) = backup(&alice).await;
        assert_eq!((exported.files, exported.left_out, exported.cut_short), (1, 2, 1));

        // The reader does not know of the one that is not in it at all.
        let new = restored(&setup, &body, 1250).await;
        let expected = Imported {
            files: 1,
            left_out: 1,
            ..ALL
        };
        assert_eq!(take(&new, &body, Origin::Own).await.unwrap(), expected);
        let there = contents(&*new.archive).await;
        assert_eq!(there.len(), 1);
        assert_eq!(
            of_message(&there, "c-chat", "000003"),
            [(FileRole::Picture, b"three".to_vec())]
        );
        assert_eq!(memory(&harness.archive(&new)).files_of_nobody(), 0);
    });
}

/// The user goes on deleting while a backup is written, and while one is
/// taken in. Nobody counts what is not there any more.
#[test]
fn what_is_deleted_meanwhile_is_no_loss() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let delete = |message: &str| Mutation::DeleteMessage {
            conversation: ConversationId::new("c-chat"),
            id: MessageId::new(message),
        };
        let (alice, _) = old_phone(&setup, 1260).await;
        let archive = alice.identity.archive.clone();
        put(&*archive, "c-chat", "000001", FileRole::Picture, b"one").await;
        put(&*archive, "c-chat", "000002", FileRole::Picture, b"two").await;
        let three = put(&*archive, "c-chat", "000003", FileRole::Picture, b"three").await;
        for n in 4..8 {
            put(&*archive, "c-chat", &format!("{n:06}"), FileRole::Picture, b"more").await;
        }
        let front = alice.identity.backup_front(&alice.user_id()).await.unwrap();
        let mut export = Export::new(BackupWriter::to_body(&front), None, archive.clone());
        let mut body = Vec::new();
        let mut has_deleted = false;
        while let Some(next) = export.next().await.unwrap() {
            body.extend_from_slice(&next);
            // The first one is in, and the export has looked up the others.
            if export.exported().files == 1 && !std::mem::replace(&mut has_deleted, true) {
                let both = vec![delete("000002"), Mutation::DeleteFile { id: three.clone() }];
                archive.commit(both).await.unwrap();
            }
        }
        let exported = export.exported();
        assert_eq!((exported.files, exported.left_out, exported.messages), (5, 0, 700));

        // All of them wait to go to their messages when one goes, and the
        // file of another one is replaced.
        let new = restored(&setup, &body, 1270).await;
        let mut import = importing(&new, &Chats::new(&new.archive), Origin::Own);
        assert!(import.push(&body).await.unwrap());
        assert!(contents(&*new.archive).await.is_empty());
        new.archive.commit(vec![delete("000005")]).await.unwrap();
        let imported = import.end().await.unwrap();
        assert_eq!((imported.files, imported.left_out), (4, 0));
        let there = contents(&*new.archive).await;
        assert_eq!(there.len(), 4);
        assert!(of_message(&there, "c-chat", "000005").is_empty());
        assert_eq!(memory(&harness.archive(&new)).files_of_nobody(), 0);
    });
}

/// Stopped at any point and started again, an import ends as one that went
/// through.
#[test]
fn an_import_of_files_can_stop_at_any_point() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, all) = with_files(&setup, 1280).await;
        let (body, _) = backup(&alice).await;
        let old = contents(&*alice.identity.archive).await;
        let new = restored(&setup, &body, 1290).await;
        let second = b"attachments/000000002.json";
        let second = body.windows(second.len()).position(|at| at == second).unwrap();
        let mut had = 0;
        for part in 1..=16 {
            let mut import = importing(&new, &Chats::new(&new.archive), Origin::Own);
            let len = body.len() * part / 16;
            assert!(import.push(&body[..len]).await.unwrap());
            drop(import);
            let there = contents(&*new.archive).await;
            assert!(there.len() >= had && there.iter().all(|(which, content)| old[which] == *content));
            had = there.len();
            // The first one is long, and goes to its message at once.
            assert!(had > 0 || len <= second);
        }
        // Of the short ones there are 32 at a time, so ten still waited for the
        // end of the backup.
        assert_eq!(had as u64, FILES - 10);
        assert_eq!(take(&new, &body, Origin::Own).await.unwrap(), all);
        assert!(contents(&*new.archive).await == old);
    });
}

/// The phone has no space for all of it: every message is there, some space
/// is left, and the next time brings the rest.
#[test]
fn a_full_storage_ends_an_import_after_the_messages() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, all) = with_files(&setup, 1300).await;
        let (body, _) = backup(&alice).await;
        let old = contents(&*alice.identity.archive).await;
        let messages = async |archive: &dyn Archive| {
            let rows = rows(archive).await.into_iter();
            rows.filter(|row| matches!(row, ArchiveRow::Message(_))).count()
        };
        let new = restored(&setup, &body, 1310).await;
        let archive = harness.archive(&new);
        let full = |code: &str| (ErrorKind::Conflict, code.to_owned());
        let piece = PIECE_BYTES as u64;
        for (space, files) in [(0, 0), (2 * piece, 0), (2 * piece + 710, 3), (piece + 11, 6)] {
            memory(&archive).set_space(Some(SPARE + space));
            let error = take(&new, &body, Origin::Own).await.unwrap_err();
            assert_eq!(code(error), full(backup_codes::FILES_DO_NOT_FIT));
            assert_eq!(messages(&*new.archive).await, messages(&*alice.identity.archive).await);
            let there = contents(&*new.archive).await;
            assert!(there.iter().all(|(which, content)| old[which] == *content));
            assert_eq!(there.len(), files, "{space}");
            assert_eq!(memory(&archive).files_of_nobody(), 0);
        }
        memory(&archive).set_space(None);
        assert_eq!(take(&new, &body, Origin::Own).await.unwrap(), all);
        assert!(contents(&*new.archive).await == old);

        // It says so when it cannot write down the messages either.
        let source = ImportSource::File;
        let (reader, chats) = (BackupReader::from_body(), Arc::new(NoSpace));
        let mut import = Import::into_account(reader, new.clone(), chats, source, Origin::Own, false);
        let error = import.push(&body).await.unwrap_err();
        assert_eq!(code(error), full(archive_codes::STORAGE_FULL));
    });
}

/// The module of the direct chats on a phone that has no space for anything.
struct NoSpace;

#[async_trait]
impl ModuleImport for NoSpace {
    async fn import(&self, _: Vec<ArchiveRow>, _: ImportSource) -> Result<ModuleImported> {
        let (kind, code) = (ErrorKind::Conflict, archive_codes::STORAGE_FULL);
        Err(UsirError::new(kind, code, "the disk is full"))
    }
}

/// Whoever had the old key may have made up the files of an old backup. They
/// go to messages of which the user sees that nobody vouches for them, and to
/// no other.
#[test]
fn files_from_before_a_rotation_go_only_to_messages_from_there() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = with_files(&setup, 1320).await;
        let (body, _) = backup(&alice).await;
        setup.rotate(&alice).await;
        let new = setup.on_a_new_phone(&alice, 1330).await;
        setup.recover_from(&alice, &new).await;
        let new = Arc::new(restarted(&new.identity));
        // This one came from the server, without its picture.
        let itself = vec![
            conversation("c-chat", ConversationKind::Direct, json!({})),
            message("c-chat", 1),
        ];
        new.archive.commit(itself).await.unwrap();
        for _ in 0..2 {
            let taken = take(&new, &body, Origin::BeforeRotation).await.unwrap();
            assert_eq!((taken.files, taken.left_out), (FILES - 2, 0));
            let there = contents(&*new.archive).await;
            let mut expected = contents(&*alice.identity.archive).await;
            expected.retain(|(_, message, _), _| message.as_str() != "000001");
            let of_the_channel = (
                ConversationId::new("a-channel"),
                MessageId::new("000001"),
                FileRole::Picture,
            );
            expected.insert(of_the_channel, bytes(5));
            assert!(there == expected);
            assert_eq!(memory(&harness.archive(&new)).files_of_nobody(), 0);
        }
    });
}

/// A message as a phone may know it, and why nobody vouches for it there.
pub(super) fn known(conversation: &str, n: i64, unproven: Option<Unproven>) -> Mutation {
    let Mutation::PutMessage(mut message) = message(conversation, n) else {
        unreachable!("a message");
    };
    let doubt = Marks {
        doubt: Some(Doubt::HandedOver),
        ..Marks::default()
    };
    assert!(match unproven {
        None => true,
        Some(Unproven::Doubt) => message.set_marks(&doubt),
        Some(Unproven::OldBackup) => message.mark_from_old_backup(),
    });
    Mutation::PutMessage(message)
}

/// The phone that wrote the backup was not certain about some messages, and
/// their files may be made up. Where the user would not see that, they stay
/// away.
#[test]
fn files_go_to_no_message_that_is_more_certain() {
    const HOW: [Option<Unproven>; 3] = [None, Some(Unproven::Doubt), Some(Unproven::OldBackup)];
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1315).await;
        let archive = &*alice.identity.archive;
        let channel = conversation("a-channel", ConversationKind::Channel, json!({}));
        archive.commit(vec![channel.clone()]).await.unwrap();
        for (n, how) in HOW.into_iter().enumerate() {
            archive.commit(vec![known("a-channel", n as i64, how)]).await.unwrap();
            put(archive, "a-channel", &format!("{n:06}"), FileRole::Picture, &[n as u8]).await;
        }
        let (body, _) = backup(&alice).await;
        for (here, expected) in [
            // It has them from the backup alone.
            (None, vec![0, 1, 2]),
            // Somebody vouches for the first one in the backup, so that one
            // counts here too.
            (Some(None), vec![0]),
            (Some(Some(Unproven::Doubt)), vec![0, 1]),
            (Some(Some(Unproven::OldBackup)), vec![0, 1, 2]),
        ] {
            let new = next_phone(&setup, &alice.user_id(), 1316).await;
            if let Some(here) = here {
                let mut there = vec![channel.clone()];
                there.extend((0..3).map(|n| known("a-channel", n, here)));
                new.archive.commit(there).await.unwrap();
            }
            new.restore_from_backup(&front_of(&body)).await.unwrap();
            let taken = take(&new, &body, Origin::Own).await.unwrap();
            let there = contents(&*new.archive).await.into_values();
            assert_eq!(there.map(|file| file[0]).collect::<Vec<_>>(), expected, "{here:?}");
            assert_eq!((taken.files, taken.left_out), (expected.len() as u64, 0), "{here:?}");
            assert_eq!(memory(&harness.archive(&new)).files_of_nobody(), 0);
        }
    });
}

/// In a channel the phone may have the message under another ID, as the same
/// event. In a direct chat the server says what is an event, and no file
/// goes by that.
#[test]
fn a_file_finds_its_message_by_the_event_in_a_channel_only() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1340).await;
        let alice = Arc::new(restarted(&alice.identity));
        let with_event = |conversation: &str, n: i64| {
            let Mutation::PutMessage(mut message) = message(conversation, n) else {
                unreachable!("a message");
            };
            message.event_id = Some(EventId::new("$event"));
            Mutation::PutMessage(message)
        };
        let there = vec![
            conversation("a-channel", ConversationKind::Channel, json!({})),
            conversation("c-chat", ConversationKind::Direct, json!({})),
            with_event("a-channel", 1),
            with_event("c-chat", 1),
        ];
        alice.archive.commit(there).await.unwrap();
        let front = alice
            .backup_front(&alice.own_session().await.unwrap().user_id)
            .await
            .unwrap();
        let mut writer = BackupWriter::to_body(&front);
        for (conversation, event_id) in [
            ("a-channel", Some("$event")),
            ("a-channel", Some("$other")),
            ("a-channel", None),
            ("c-chat", Some("$event")),
            ("nowhere", Some("$event")),
        ] {
            let item = FileItem {
                conversation: ConversationId::new(conversation),
                message: MessageId::new("another ID"),
                event_id: event_id.map(EventId::new),
                role: FileRole::Document,
                size: 1,
                unproven: None,
            };
            assert!(writer.file(&item));
            writer.piece(b"1");
        }
        let taken = take(&alice, &writer.finish(), Origin::Own).await.unwrap();
        // The messages are not in the backup either: that is no loss.
        assert_eq!(
            taken,
            Imported {
                files: 1,
                ..Imported::default()
            }
        );
        let there = contents(&*alice.archive).await;
        assert_eq!(there.len(), 1);
        assert_eq!(
            of_message(&there, "a-channel", "000001"),
            [(FileRole::Document, b"1".to_vec())]
        );
    });
}

/// The rest of a file is missing, and the next one has just as many bytes. It
/// is none that this phone takes, and does not end up in the one before.
#[test]
fn a_file_cut_short_does_not_go_on_with_the_next() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1345).await;
        let alice = Arc::new(restarted(&alice.identity));
        let there = vec![
            conversation("c-chat", ConversationKind::Direct, json!({})),
            message("c-chat", 1),
        ];
        alice.archive.commit(there).await.unwrap();
        let front = alice
            .backup_front(&alice.own_session().await.unwrap().user_id)
            .await
            .unwrap();
        let mut writer = BackupWriter::to_body(&front);
        let first = bytes(PIECE_BYTES);
        for (conversation, size, piece) in [
            ("c-chat", PIECE_BYTES + 3, first.as_slice()),
            ("nowhere", 3, b"abc".as_slice()),
        ] {
            let item = FileItem {
                conversation: ConversationId::new(conversation),
                message: MessageId::new("000001"),
                event_id: None,
                role: FileRole::Picture,
                size: size as u64,
                unproven: None,
            };
            assert!(writer.file(&item));
            writer.piece(piece);
        }
        let taken = take(&alice, &writer.finish(), Origin::Own).await.unwrap();
        assert_eq!((taken.files, taken.left_out), (0, 1));
        assert!(contents(&*alice.archive).await.is_empty());
    });
}

/// What the phone has whole stays. Of what it has a part of, the backup has
/// the rest too.
#[test]
fn whole_files_stay_and_others_make_way() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, all) = with_files(&setup, 1350).await;
        let (body, _) = backup(&alice).await;
        let new = Arc::new(restarted(&alice.identity));
        let archive = &*new.archive;
        put(archive, "c-chat", "000001", FileRole::Picture, b"another one").await;
        let delete_small = Mutation::ClearFiles {
            conversation: ConversationId::new("c-chat"),
            role: FileRole::Small,
        };
        archive.commit(vec![delete_small]).await.unwrap();
        let before = contents(archive).await;
        assert_eq!(
            of_message(&before, "c-chat", "000001"),
            [(FileRole::Picture, b"another one".to_vec())]
        );
        let mut on_its_way = begin(archive, "c-chat", "000100", b"0001").await;
        assert_eq!(contents(archive).await.len(), before.len() - 1);

        assert_eq!(take(&new, &body, Origin::Own).await.unwrap(), all);
        let there = contents(archive).await;
        let of_the_first = of_message(&there, "c-chat", "000001");
        assert_eq!(of_the_first[0], (FileRole::Picture, b"another one".to_vec()));
        assert_eq!(of_the_first[1], (FileRole::Small, bytes(700)));
        assert_eq!(
            of_message(&there, "c-chat", "000100"),
            [(FileRole::Picture, b"000100".to_vec())]
        );
        // Whoever fetched it hears that it is gone.
        assert_eq!(on_its_way.write(b"00").await.unwrap_err().kind, ErrorKind::NotFound);
    });
}

/// What a file is to its message can be something that only a later version of
/// the app knows. Everything else comes, and the user hears what to do.
#[test]
fn a_file_of_a_later_version_asks_for_an_update() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, all) = with_files(&setup, 1365).await;
        let (mut body, _) = backup(&alice).await;
        let (role, later) = (br#""role":"voice""#, br#""role":"dance""#);
        let at = body.windows(role.len()).position(|at| at == role).unwrap();
        body[at..at + later.len()].copy_from_slice(later);
        let new = restored(&setup, &body, 1366).await;
        let expected = Imported {
            files: all.files - 1,
            needs_update: true,
            ..all
        };
        assert_eq!(take(&new, &body, Origin::Own).await.unwrap(), expected);
    });
}

/// A backup that is only read keeps its files: the import ends with the first
/// one, and that is no loss.
#[test]
fn a_backup_that_is_only_read_leaves_the_files_out() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, all) = with_files(&setup, 1360).await;
        let (body, _) = backup(&alice).await;
        let archive = Arc::new(MemoryArchive::new());
        let mut import = Import::to_read(BackupReader::from_body(), archive.clone(), false);
        let mut pushed = 0;
        let ended_at = loop {
            let next = &body[pushed..(pushed + 1000).min(body.len())];
            if !import.push(next).await.unwrap() {
                break pushed;
            }
            pushed += next.len();
        };
        assert!(import.has_messages() && ended_at < body.len() - PIECE_BYTES);
        let expected = Imported {
            room_keys: 0,
            files: 0,
            unsent: 0,
            ..all
        };
        assert_eq!(import.end().await.unwrap(), expected);
        assert!(contents(&*archive).await.is_empty());
        assert_eq!(archive.files_of_nobody(), 0);

        // Written once more, those that the archive tells of go along, unless
        // the user does without them.
        let front = front_of(&body);
        put(&*archive, "c-chat", "000001", FileRole::Picture, b"whatever").await;
        let again = || Export::again(BackupWriter::to_body(&front), archive.clone());
        for (mut export, files) in [(again(), 1), (again().without_files(), 0)] {
            while export.next().await.unwrap().is_some() {}
            assert_eq!((export.exported().files, export.exported().left_out), (files, 0));
        }
    });
}

/// A file of which the end is missing brings every file before the damage.
#[test]
fn a_damaged_backup_brings_the_files_before_the_damage() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, all) = with_files(&setup, 1370).await;
        let (body, _) = backup(&alice).await;
        let old = contents(&*alice.identity.archive).await;
        // In the middle of the voice message, after three others.
        let broken = &body[..body.len() - PIECE_BYTES];
        let new = next_phone(&setup, &alice.user_id(), 1380).await;
        new.restore_from_backup(&front_of(&body)).await.unwrap();
        let mut import = Import::into_account(
            BackupReader::from_body(),
            new.clone(),
            Chats::new(&new.archive),
            usir_types::archive::ImportSource::File,
            Origin::Own,
            true,
        );
        assert!(import.push(broken).await.unwrap());
        let expected = Imported {
            files: 2,
            damaged: true,
            ..all
        };
        assert_eq!(import.end().await.unwrap(), expected);
        let there = contents(&*new.archive).await;
        assert_eq!(there.len(), 3);
        assert!(there.iter().all(|(which, content)| old[which] == *content));
    });
}

/// What the other phone has already is not written, and is counted.
#[test]
fn what_is_there_already_is_not_written() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (alice, _) = with_files(&setup, 1390).await;
        let mut own = OwnFiles::of(alice.identity.archive.clone());
        let mut there = HashSet::new();
        while let Some(file) = own.next().await.unwrap() {
            if there.len() < 5 {
                there.insert(file.name());
            }
        }
        assert_eq!(there.len(), 5);
        let front = alice.identity.backup_front(&alice.user_id()).await.unwrap();
        let writer = BackupWriter::to_body(&front);
        let mut export = Export::new(writer, None, alice.identity.archive.clone()).without(there);
        let about = export.bytes_of_files().await.unwrap();
        assert!(about > 0 && about < PIECE_BYTES as u64, "{about}");
        let mut len = 0;
        while let Some(next) = export.next().await.unwrap() {
            len += next.len();
            assert_eq!(export.bytes_of_files().await.unwrap(), about);
        }
        assert!(len < PIECE_BYTES, "none of the long ones");
        let exported = export.exported();
        // One of the first five is the small one.
        assert_eq!((exported.files, exported.skipped, exported.left_out), (FILES - 5, 4, 0));
        assert_eq!(exported.messages, 700);
    });
}
