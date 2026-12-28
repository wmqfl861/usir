// SPDX-License-Identifier: AGPL-3.0-only

//! Pictures, voice messages and files that the user looks at in a backup file.

use std::fs;
use std::path::{Path, PathBuf};

use futures::StreamExt as _;
use serde_json::json;
use tempfile::TempDir;
use usir_security::backup::body::{BackupSecrets, BackupWriter, Front};
use usir_security::backup::export::Exported;
use usir_security::backup::file::FileWriter;
use usir_security::backup::files::{FileItem, PIECE_BYTES, Unproven};
use usir_security::backup::rows::to_line;
use usir_security::backup::tar;
use usir_security::password::{KdfParams, Password};
use usir_testkit::platform::SeededRng;
use usir_types::archive::{ConversationKind, RecalledBy};
use usir_types::{Timestamp, UserId};

use super::*;
use crate::backup_files::tests::PASSWORD;
use crate::backup_files::{FileArchive, write};

fn chat() -> ConversationId {
    ConversationId::new("dm/!room:fake.usir.test")
}

fn message(id: &str) -> MessageRecord {
    MessageRecord {
        conversation: chat(),
        id: MessageId::new(id),
        sender: UserId::new("@bob:fake.usir.test"),
        timestamp: Timestamp::from_millis(5),
        event_id: Some(EventId::new(format!("${id}"))),
        content: json!({ "msgtype": "m.image", "body": "a picture" }),
    }
}

/// A file of the message `id`, as a backup tells of it.
fn file(id: &str, role: FileRole, content: &[u8]) -> (FileItem, Vec<u8>) {
    let item = FileItem {
        conversation: chat(),
        message: MessageId::new(id),
        event_id: None,
        role,
        size: content.len() as u64,
        unproven: None,
    };
    (item, content.to_vec())
}

/// Somewhere for backup files, and for what is read from them.
struct Desk {
    dir: TempDir,
    rng: Arc<SeededRng>,
}

impl Desk {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            rng: Arc::new(SeededRng::new(1)),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Writes a backup with these messages and files, whatever they are.
    fn writes(&self, messages: Vec<MessageRecord>, files: &[(FileItem, Vec<u8>)]) -> PathBuf {
        self.writes_also(messages, files, &[])
    }

    /// The same with other items after that, by their names.
    fn writes_also(
        &self,
        messages: Vec<MessageRecord>,
        files: &[(FileItem, Vec<u8>)],
        others: &[(&str, &[u8])],
    ) -> PathBuf {
        let front = Front {
            user_id: UserId::new("@uaaaaaaaaaaaaaaaa:fake.usir.test"),
            created: Timestamp::from_millis(1_800_000_000_000),
            identity: None,
            secrets: BackupSecrets::default(),
        };
        let mut writer = BackupWriter::to_body(&front);
        let conversation = ConversationRecord {
            id: chat(),
            kind: ConversationKind::Direct,
            room_id: None,
            last_activity: Timestamp::from_millis(5),
            data: json!({ "peer": "@bob:fake.usir.test" }),
        };
        let messages = messages.into_iter().map(ArchiveRow::Message);
        for row in [ArchiveRow::Conversation(conversation)].into_iter().chain(messages) {
            let (kind, line) = to_line(row);
            assert!(writer.archive(kind, &line));
        }
        for (file, content) in files {
            assert!(writer.file(file));
            content.chunks(PIECE_BYTES).for_each(|piece| writer.piece(piece));
        }
        let mut body = writer.finish().to_vec();
        body.truncate(body.len() - tar::END.len());
        for (name, content) in others {
            let size = content.len() as u64;
            body.extend([&tar::header(name, size), *content, &vec![0; tar::padding(size)]].concat());
        }
        body.extend(tar::END);
        let (password, params) = (Password::new(PASSWORD), KdfParams::new(19_456, 2).unwrap());
        let mut written = Vec::new();
        let mut file = FileWriter::new(&password, params, &*self.rng, &mut written).unwrap();
        file.write(&body, &mut written);
        file.finish(&mut written);
        let path = self.path("a.usir");
        fs::write(&path, written).unwrap();
        path
    }

    async fn reads(&self, path: &Path) -> FileArchive {
        let file = BackupFile::open(path.to_owned(), PASSWORD).await.unwrap();
        let read = file.read(self.dir.path(), self.rng.clone(), |_| Ok(()));
        read.await.unwrap()
    }

    /// Writes what is in `archive` to another file.
    async fn writes_again(&self, archive: &FileArchive) -> (PathBuf, Exported) {
        let path = self.path("b.usir");
        let rest = |writer| archive.export(writer);
        let password = Password::new(PASSWORD);
        let written = write(path.clone(), archive.front(), password, self.rng.clone(), rest, |_| {
            Ok(())
        });
        let exported = written.await.unwrap();
        (path, exported)
    }
}

/// All of a file.
async fn content(archive: &dyn Archive, file: &FileRecord) -> Result<Vec<u8>> {
    let reader = archive.open_file(&file.id).await?;
    assert_eq!(Some(reader.size()), file.size);
    reader.read_at(0, usize::MAX).await
}

/// The files of messages, `limit` at a time: whose each is, what it is, and
/// what is in it.
async fn all_files(archive: &dyn Archive, limit: usize) -> Vec<(String, FileRole, Vec<u8>)> {
    let (mut files, mut after) = (Vec::new(), None);
    loop {
        let found = archive.message_files(after.as_ref(), limit).await.unwrap();
        assert!(found.len() <= limit && found.is_sorted_by(|one, next| one.id < next.id));
        let Some(last) = found.last() else {
            return files;
        };
        assert!(after < Some(last.id.clone()));
        after = Some(last.id.clone());
        for file in &found {
            let FileOwner::Message { conversation, id, role } = &file.owner else {
                panic!("a file of a message: {file:?}")
            };
            assert_eq!(*conversation, chat());
            let its = archive.files_of(conversation, std::slice::from_ref(id)).await.unwrap();
            assert!(its.contains(file));
            files.push((id.to_string(), *role, content(archive, file).await.unwrap()));
        }
    }
}

/// So many bytes, others for each `file`.
fn bytes(file: usize, size: usize) -> Vec<u8> {
    (0..size).map(|at| (at / 251 + at + 31 * file) as u8).collect()
}

/// Whoever wrote the backup chose what is in it. A message has the files that
/// an import would give it: none that is less certain than the message, none
/// that was taken back, and one of a kind.
#[tokio::test]
async fn a_message_has_the_files_that_an_import_would_give_it() {
    let mut old = message("old");
    assert!(old.mark_from_old_backup());
    let mut gone = message("gone");
    gone.recall(RecalledBy::Sender);
    let doubtful = |(item, content): (FileItem, Vec<u8>)| {
        let unproven = Some(Unproven::Doubt);
        (FileItem { unproven, ..item }, content)
    };
    let desk = Desk::new();
    let path = desk.writes(
        vec![message("clear"), message("other"), old, gone],
        &[
            file("clear", FileRole::Picture, b"the picture"),
            file("clear", FileRole::Small, b"small"),
            file("clear", FileRole::Document, b"another one"),
            file("old", FileRole::Voice, b"her voice"),
            file("gone", FileRole::Document, b"taken back"),
            doubtful(file("other", FileRole::Document, b"made up")),
            file("other", FileRole::Document, b"the plan"),
            file("nowhere", FileRole::Voice, b"of no message"),
            doubtful(file("old", FileRole::Small, b"")),
        ],
    );
    let read = desk.reads(&path).await;
    let archive = &**read.with_files();
    let expected = [
        ("clear", FileRole::Picture, "the picture"),
        ("clear", FileRole::Small, "small"),
        ("old", FileRole::Voice, "her voice"),
        ("other", FileRole::Document, "the plan"),
        ("old", FileRole::Small, ""),
    ];
    let expected = expected.map(|(id, role, content)| (id.to_owned(), role, content.as_bytes().to_vec()));
    for limit in [1, 2, 3, 100, usize::MAX] {
        assert_eq!(all_files(archive, limit).await, expected, "{limit}");
    }
    let ids = ["other", "nowhere", "gone", "clear"].map(MessageId::new);
    let files = archive.files_of(&chat(), &ids).await.unwrap();
    let owners: Vec<_> = files.iter().map(|file| file.owner.clone()).collect();
    let owner = |id: &str, role| FileOwner::Message {
        conversation: chat(),
        id: MessageId::new(id),
        role,
    };
    assert_eq!(
        owners,
        [
            owner("other", FileRole::Document),
            owner("clear", FileRole::Picture),
            owner("clear", FileRole::Small)
        ]
    );
    assert!(files.iter().all(|file| file.notes.is_empty()));
    let elsewhere = ConversationId::new("dm/!other:fake.usir.test");
    assert!(archive.files_of(&elsewhere, &ids).await.unwrap().is_empty());
    assert!(archive.message_files(None, 0).await.unwrap().is_empty());

    // Another backup of it has the same ones.
    let (path, exported) = desk.writes_again(&read).await;
    assert_eq!((exported.messages, exported.files, exported.left_out), (4, 3, 0));
    let again = desk.reads(&path).await;
    assert_eq!(all_files(&**again.with_files(), 100).await, expected);
}

#[tokio::test]
async fn any_part_of_a_file_can_be_read() {
    let desk = Desk::new();
    let long = bytes(1, 2 * PIECE_BYTES + 5);
    let files = [
        file("1", FileRole::Picture, &long),
        file("1", FileRole::Small, &bytes(2, 700)),
        file("2", FileRole::Document, &bytes(3, 90_000)),
    ];
    let path = desk.writes(vec![message("1"), message("2")], &files);
    let read = desk.reads(&path).await;
    let imported = read.imported();
    assert_eq!((imported.files, imported.left_out, imported.damaged), (2, 0, false));
    let archive = &**read.with_files();
    let mut space = archive.file_space().await.unwrap();
    space.sort_by_key(|space| space.role);
    let of = |role, files, bytes: usize| FileSpace {
        conversation: chat(),
        role,
        files,
        bytes: bytes as u64,
        begun_bytes: 0,
    };
    assert_eq!(
        space,
        [
            of(FileRole::Picture, 1, long.len()),
            of(FileRole::Document, 1, 90_000),
            of(FileRole::Small, 1, 700)
        ]
    );

    // The app deletes its copy of what the user picked, and may write another
    // file there.
    fs::remove_file(&path).unwrap();
    fs::write(&path, b"another file").unwrap();
    let picture = &archive.files_of(&chat(), &[MessageId::new("1")]).await.unwrap()[0];
    let reader = archive.open_file(&picture.id).await.unwrap();
    for (at, len) in [
        (0, 1),
        (PIECE_BYTES - 1, 2),
        (PIECE_BYTES, PIECE_BYTES),
        (2 * PIECE_BYTES + 1, 100),
        (2 * PIECE_BYTES + 5, 1),
        (usize::MAX, 1),
    ] {
        let expected = long.get(at..long.len().min(at.saturating_add(len))).unwrap_or_default();
        assert!(
            reader.read_at(at as u64, len).await.unwrap() == expected,
            "{len} from {at}"
        );
    }
    for unknown in ["0000003", "4294967295", "4294967296", "-1", "picture", ""] {
        let refused = archive.open_file(&FileId::new(unknown)).await;
        assert_eq!(refused.err().unwrap().kind, ErrorKind::NotFound, "{unknown}");
        let after = archive.message_files(Some(&FileId::new(unknown)), 10).await;
        assert!(after.unwrap().is_empty(), "{unknown}");
    }
    // The archive goes, and who still reads one of its files can go on.
    drop(read);
    assert!(reader.read_at(5, 5).await.unwrap() == long[5..10]);
}

/// Whoever has it open sees which one is damaged. The others are fine, and
/// another backup of it has them.
#[tokio::test]
async fn a_damaged_picture_costs_only_itself() {
    let desk = Desk::new();
    let files = [
        file("1", FileRole::Picture, &bytes(1, 1000)),
        file("2", FileRole::Picture, &bytes(2, 3 * PIECE_BYTES)),
        file("3", FileRole::Picture, &bytes(3, 1000)),
    ];
    let path = desk.writes(["1", "2", "3"].map(message).to_vec(), &files);
    let mut damaged = fs::read(&path).unwrap();
    let middle = damaged.len() / 2;
    damaged[middle] ^= 1;
    fs::write(&path, damaged).unwrap();
    let read = desk.reads(&path).await;
    let imported = read.imported();
    assert_eq!((imported.messages, imported.files, imported.damaged), (3, 3, false));
    let archive = &**read.with_files();
    let found = archive.message_files(None, 10).await.unwrap();
    let [first, second, third] = &found[..] else {
        panic!("{found:?}")
    };
    assert!(content(archive, first).await.unwrap() == files[0].1);
    assert!(content(archive, third).await.unwrap() == files[2].1);
    assert_eq!(content(archive, second).await.unwrap_err().code, codes::FILE_DAMAGED);
    // What of it is before the damage can be read.
    let reader = archive.open_file(&second.id).await.unwrap();
    assert!(reader.read_at(0, PIECE_BYTES).await.unwrap() == files[1].1[..PIECE_BYTES]);

    let (path, exported) = desk.writes_again(&read).await;
    assert_eq!((exported.messages, exported.files, exported.left_out), (3, 2, 1));
    let again = desk.reads(&path).await;
    let whole = all_files(&**again.with_files(), 10).await;
    let whole: Vec<_> = whole.into_iter().map(|(id, _, content)| (id, content)).collect();
    assert!(
        whole
            == [
                ("1".to_owned(), files[0].1.clone()),
                ("3".to_owned(), files[2].1.clone())
            ]
    );
}

/// The user hears that not all of it is there, and why.
#[tokio::test]
async fn it_says_what_is_missing() {
    let desk = Desk::new();
    let (unfinished, _) = file("2", FileRole::Voice, b"her voice");
    let files = [(unfinished, Vec::new()), file("1", FileRole::Voice, b"her voice")];
    let later: &[(&str, &[u8])] = &[("attachments/index.bin", b"?")];
    for (others, needs_update) in [(&[][..], false), (later, true)] {
        let path = desk.writes_also(["1", "2"].map(message).to_vec(), &files, others);
        let imported = desk.reads(&path).await.imported();
        assert_eq!((imported.messages, imported.files, imported.left_out), (2, 1, 1));
        assert_eq!((imported.needs_update, imported.damaged), (needs_update, false));
    }
}

/// They are looked up some at a time.
#[tokio::test]
async fn a_backup_can_have_many_files() {
    let desk = Desk::new();
    let ids: Vec<_> = (0..=FILES).map(|n| n.to_string()).collect();
    let files: Vec<_> = ids.iter().map(|id| file(id, FileRole::Voice, b"voice")).collect();
    let path = desk.writes(ids.iter().map(|id| message(id)).collect(), &files);
    let read = desk.reads(&path).await;
    let archive = &**read.with_files();
    let space = archive.file_space().await.unwrap();
    let many = files.len() as u64;
    assert_eq!((space.len(), space[0].files, space[0].bytes), (1, many, 5 * many));
    let there = all_files(archive, usize::MAX).await;
    assert!(there.iter().map(|(id, ..)| id).eq(&ids));
}

/// The files come last in a backup, so they are what a cut costs first.
#[tokio::test]
async fn a_backup_cut_short_has_the_pictures_before() {
    let desk = Desk::new();
    let files = [1, 2, 3].map(|n| file(&n.to_string(), FileRole::Picture, &bytes(n, PIECE_BYTES)));
    let path = desk.writes(["1", "2", "3"].map(message).to_vec(), &files);
    let whole = fs::read(&path).unwrap();
    for (cut, pictures) in [(PIECE_BYTES / 2, 2), (3 * PIECE_BYTES / 2, 1), (5 * PIECE_BYTES / 2, 0)] {
        fs::write(&path, &whole[..whole.len() - cut]).unwrap();
        let read = desk.reads(&path).await;
        let imported = read.imported();
        assert!(imported.damaged, "{cut}");
        assert_eq!(
            (imported.messages, imported.files, imported.left_out),
            (3, pictures, 0),
            "{cut}"
        );
        let there = all_files(&**read.with_files(), 10).await;
        let there: Vec<_> = there.into_iter().map(|(_, _, content)| content).collect();
        let expected = files.iter().take(pictures as usize).map(|(_, content)| content.clone());
        assert!(there == expected.collect::<Vec<_>>(), "{cut}");
    }
}

/// The messages are those of the archive, and nothing changes them.
#[tokio::test]
async fn all_but_the_files_is_in_the_archive() {
    let desk = Desk::new();
    let mut unproven = message("2");
    assert!(unproven.mark_from_old_backup());
    let files = [file("1", FileRole::Picture, b"a picture")];
    let path = desk.writes(vec![message("1"), unproven], &files);
    let read = desk.reads(&path).await;
    let (with_files, messages) = (&**read.with_files(), &**read.archive());
    let record = Mutation::SetRecord {
        module: "community".to_owned(),
        key: "space/!a:fake.usir.test".to_owned(),
        value: Some(b"{}".to_vec()),
    };
    let setting = Mutation::SetSetting {
        key: "privacy.hide_ip".to_owned(),
        value: Some(json!(true)),
    };
    let unread = Mutation::SetUnread {
        conversation: chat(),
        count: 3,
    };
    let mut changes = with_files.changes();
    messages.commit(vec![record, setting, unread]).await.unwrap();
    assert_eq!(changes.next().await.unwrap().len(), 3);

    let (one, event) = (MessageId::new("1"), EventId::new("$2"));
    assert_eq!(with_files.message(&chat(), &one).await.unwrap(), Some(message("1")));
    let of_event = with_files.message_of_event(&chat(), &event).await.unwrap();
    assert_eq!(of_event.unwrap().id.as_str(), "2");
    let conversation = with_files.conversation(&chat()).await.unwrap();
    assert_eq!(with_files.conversations().await.unwrap(), [conversation.unwrap()]);
    let latest = with_files
        .messages(&chat(), Window::Latest { limit: 10 })
        .await
        .unwrap();
    assert_eq!(latest.len(), 2);
    assert!(with_files.messages_stamped(&chat(), "none").await.unwrap().is_empty());
    assert_eq!(with_files.unread(&chat()).await.unwrap(), 3);
    assert_eq!(with_files.total_unread().await.unwrap(), 3);
    let hidden = with_files.setting("privacy.hide_ip").await.unwrap();
    assert_eq!(hidden, Some(json!(true)));
    let key = "space/!a:fake.usir.test";
    assert_eq!(with_files.record("community", key).await.unwrap(), Some(b"{}".to_vec()));
    assert_eq!(with_files.records("community", "space/").await.unwrap().len(), 1);
    let rows = with_files.export(None, usize::MAX).await.unwrap();
    assert_eq!(rows, messages.export(None, usize::MAX).await.unwrap());

    let picture = &with_files.files_of(&chat(), &[one]).await.unwrap()[0];
    let id = picture.id.clone();
    let refused = with_files.commit(vec![Mutation::DeleteFile { id }]).await;
    assert_eq!(refused.unwrap_err().kind, ErrorKind::Unsupported);
    assert_eq!(content(with_files, picture).await.unwrap(), b"a picture");
}
