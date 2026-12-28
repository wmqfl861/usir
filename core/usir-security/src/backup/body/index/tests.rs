// SPDX-License-Identifier: AGPL-3.0-only

//! An index has the files that somebody finds who reads all of the backup. The
//! same against the shared cases of `contracts/testvectors/backup/body.json`
//! is in `tests/backup.rs`.

use std::collections::BTreeSet;

use usir_types::time::Timestamp;
use usir_types::{EventId, UserId};

use super::*;
use crate::backup::body::{BackupReader, BackupSecrets, BackupWriter, Entry, Front};
use crate::backup::file::FileReader;

/// What there is of the files in a backup.
#[derive(Debug, Default, PartialEq)]
struct Found {
    /// The whole ones, with their content; without it if that is damaged.
    files: Vec<(FileItem, Option<Vec<u8>>)>,
    left_out: u64,
    needs_update: bool,
    damaged: bool,
}

/// What somebody finds who reads all of `file`. `None` if it does not even
/// begin as a backup.
fn read_through(reader: &FileReader, file: &[u8]) -> Option<Found> {
    let mut found = Found::default();
    let mut backup = BackupReader::from_file(reader.again());
    backup.push(file.get(HEADER_BYTES..).unwrap_or_default());
    backup.end();
    loop {
        match backup.next_entry() {
            Ok(Some(Entry::File(file))) => {
                found.files.pop_if(|last| !is_whole(last));
                found.files.push((*file, Some(Vec::new())));
            }
            Ok(Some(Entry::Piece(bytes))) => {
                let (_, content) = found.files.last_mut().unwrap();
                content.as_mut().unwrap().extend_from_slice(&bytes);
            }
            Ok(Some(Entry::End)) => break,
            Ok(Some(_)) => {}
            Ok(None) => unreachable!("all of it is there"),
            Err(_) => {
                found.damaged = true;
                break;
            }
        }
    }
    found.files.pop_if(|last| !is_whole(last));
    let left_out = backup.left_out();
    found.left_out = left_out.files;
    found.needs_update = !left_out.unknown_items.is_empty() || !left_out.unknown_roles.is_empty();
    backup.has_begun().then_some(found)
}

fn is_whole((file, content): &(FileItem, Option<Vec<u8>>)) -> bool {
    content.as_ref().unwrap().len() as u64 == file.size
}

fn index(reader: &FileReader, file: &[u8]) -> Indexed<Vec<u8>> {
    let mut indexing = Indexing::new(reader.body(file.to_vec(), file.len() as u64));
    let mut before = indexing.done();
    while indexing.step().unwrap() {
        let done = indexing.done();
        assert!(done >= before && before >= HEADER_BYTES as u64, "it only goes on");
        before = done;
    }
    let is_all = indexing.done() == file.len() as u64;
    let indexed = indexing.finish();
    assert!(is_all || indexed.damaged, "at the end it has come to the end");
    indexed
}

/// What the index of `file` has.
fn look_into(reader: &FileReader, file: &[u8]) -> Found {
    let indexed = index(reader, file);
    let index = &indexed.index;
    let mut files: Vec<(FileItem, _)> = Vec::new();
    // In parts, as an export asks for them.
    while let described = index.descriptions(files.len() as u32, 3).unwrap()
        && !described.is_empty()
    {
        for (file, item) in described {
            assert_eq!(file.number as usize, files.len());
            assert_eq!(
                (file.role, file.size, file.unproven),
                (item.role, item.size, item.unproven)
            );
            assert_eq!(index.file(file.number), Some(file));
            let is_first = files.iter().all(|(other, _)| !is_as_good(other, &item));
            let its = index.files_of(&item.conversation, &item.message);
            assert_eq!(its.contains(&file), is_first);
            assert!(its.is_sorted_by_key(|file| file.number));
            files.push((item, content(index, file)));
        }
    }
    assert_eq!(files.len(), index.count() as usize);
    let of_the_user = files.iter().filter(|(file, _)| file.role != FileRole::Small);
    assert_eq!(indexed.files, of_the_user.count() as u64);
    Found {
        files,
        left_out: indexed.left_out,
        needs_update: indexed.needs_update,
        damaged: indexed.damaged,
    }
}

/// Whether a message that may have one of the two may have the other as well,
/// but gets only the first.
fn is_as_good(one: &FileItem, other: &FileItem) -> bool {
    let class = |file: &FileItem| (file.role == FileRole::Small, file.unproven);
    (&one.conversation, &one.message) == (&other.conversation, &other.message) && class(one) == class(other)
}

/// All of a file, unless it is damaged.
fn content(index: &FileIndex<Vec<u8>>, file: IndexedFile) -> Option<Vec<u8>> {
    match index.read(file, 0, usize::MAX) {
        Ok(content) => {
            assert_eq!(content.len() as u64, file.size);
            Some(content)
        }
        Err(error) => {
            assert!(is_damage(&error), "{error}");
            None
        }
    }
}

fn front() -> Front {
    Front {
        user_id: UserId::new("@uaaaaaaaaaaaaaaaa:hs1.usir.test"),
        created: Timestamp::from_millis(1_800_000_000_000),
        identity: None,
        secrets: BackupSecrets::default(),
    }
}

fn item(message: &str, role: FileRole, size: usize) -> FileItem {
    FileItem {
        conversation: ConversationId::new("dm-1"),
        message: MessageId::new(message),
        event_id: Some(EventId::new(format!("${message}"))),
        role,
        size: size as u64,
        unproven: None,
    }
}

/// So many bytes, others for each `file`.
fn bytes(file: usize, size: usize) -> Vec<u8> {
    (0..size).map(|at| (at / 251 + at + 31 * file) as u8).collect()
}

/// The content of a backup with these items.
fn tar_of(items: &[(impl AsRef<str>, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, content) in items {
        let size = content.len() as u64;
        out.extend_from_slice(&tar::header(name.as_ref(), size));
        out.extend_from_slice(content);
        out.extend_from_slice(&vec![0; tar::padding(size)]);
    }
    out.extend_from_slice(&tar::END);
    out
}

/// Everything that can come in a backup with files, in less than a chunk.
fn all_sorts() -> Vec<(&'static str, Vec<u8>)> {
    let describe = |message, role, size| item(message, role, size).to_json().into_bytes();
    let later = item("4", FileRole::Voice, 3).to_json().replace("voice", "film");
    let doubtful = FileItem {
        unproven: Some(Unproven::Doubt),
        ..item("6", FileRole::Voice, 700)
    };
    let front = BackupWriter::to_body(&front()).finish();
    let manifest = front[tar::BLOCK_BYTES..].split(|byte| *byte == 0).next().unwrap();
    vec![
        ("manifest.json", manifest.to_vec()),
        ("archive/000001.jsonl", vec![b'\n'; 1000]),
        ("attachments/000000001.json", describe("1", FileRole::Picture, 5000)),
        ("attachments/000000001/000001", bytes(1, 5000)),
        ("attachments/000000002.json", describe("1", FileRole::Small, 512)),
        ("attachments/index/later.bin", vec![5; 600]),
        ("attachments/000000002/000001", bytes(2, 512)),
        // An empty one.
        ("attachments/000000003.json", describe("3", FileRole::Document, 0)),
        ("attachments/000000004.json", later.into_bytes()),
        ("attachments/000000004/000001", bytes(4, 3)),
        // Too little comes of this one.
        ("attachments/000000005.json", describe("5", FileRole::Document, 20)),
        ("attachments/000000005/000001", bytes(5, 19)),
        ("attachments/000000006.json", doubtful.to_json().into_bytes()),
        ("attachments/000000006/000001", bytes(6, 700)),
        // Nobody knows what this is.
        ("attachments/000000007.json", b"{}".to_vec()),
        ("attachments/000000007/000001", bytes(7, 5)),
        ("attachments/000000008.json", describe("8", FileRole::Voice, 900)),
        ("attachments/000000008/000001", bytes(8, 900)),
    ]
}

/// The same and two more, which begin in one chunk and end in another.
fn in_three_chunks() -> Vec<(&'static str, Vec<u8>)> {
    let mut items = all_sorts();
    items.extend([
        (
            "attachments/000000009.json",
            item("9", FileRole::Voice, 90_000).to_json().into_bytes(),
        ),
        ("attachments/000000009/000001", bytes(9, 90_000)),
        (
            "attachments/000000010.json",
            item("10", FileRole::Picture, 70_000).to_json().into_bytes(),
        ),
        ("attachments/000000010/000001", bytes(10, 70_000)),
    ]);
    items
}

#[test]
fn it_has_the_files_that_are_whole() {
    let reader = FileReader::of_a_test();
    let file = reader.seal(&tar_of(&in_three_chunks()));
    let found = look_into(&reader, &file);
    assert_eq!(Some(&found), read_through(&reader, &file).as_ref());
    let files: Vec<_> = found
        .files
        .iter()
        .map(|(file, content)| (file.message.as_str(), file.role, content.clone().unwrap()))
        .collect();
    let expected = [
        ("1", FileRole::Picture, bytes(1, 5000)),
        ("1", FileRole::Small, bytes(2, 512)),
        ("3", FileRole::Document, Vec::new()),
        ("6", FileRole::Voice, bytes(6, 700)),
        ("8", FileRole::Voice, bytes(8, 900)),
        ("9", FileRole::Voice, bytes(9, 90_000)),
        ("10", FileRole::Picture, bytes(10, 70_000)),
    ];
    assert!(files == expected);
    let rest = (found.left_out, found.needs_update, found.damaged);
    assert_eq!(rest, (2, true, false));
    let index = index(&reader, &file).index;
    let of = |conversation, message| {
        let files = index.files_of(&ConversationId::new(conversation), &MessageId::new(message));
        files.into_iter().map(|file| file.number).collect::<Vec<_>>()
    };
    assert_eq!((of("dm-1", "1"), of("dm-1", "8")), (vec![0, 1], vec![4]));
    // Not of this message, nor of this conversation, nor of any whose IDs are
    // the same one after the other.
    assert!(of("dm-1", "5").is_empty() && of("dm-2", "1").is_empty() && of("dm-", "11").is_empty());
}

/// Somebody can make up any number of files for one message. That makes no
/// more work of the files that it may get.
#[test]
fn a_message_gets_no_more_than_the_first_of_each_kind() {
    let reader = FileReader::of_a_test();
    let mut writer = BackupWriter::to_body(&front());
    let certainties = [Some(Unproven::OldBackup), None, Some(Unproven::Doubt)];
    let roles = [FileRole::Voice, FileRole::Small, FileRole::Picture, FileRole::Document];
    let mut files = Vec::new();
    for _ in 0..20 {
        for unproven in certainties {
            files.extend(roles.map(|role| FileItem {
                unproven,
                ..item("1", role, 0)
            }));
        }
        files.push(item("2", FileRole::Small, 0));
    }
    for file in &files {
        assert!(writer.file(file));
    }
    let file = reader.seal(&writer.finish());
    let found = look_into(&reader, &file);
    assert!(found.files.iter().map(|(file, _)| file).eq(&files));
    let index = index(&reader, &file).index;
    let of = |message| {
        let its = index.files_of(&ConversationId::new("dm-1"), &MessageId::new(message));
        its.into_iter().map(|file| file.number).collect::<Vec<_>>()
    };
    assert_eq!((of("1"), of("2")), (vec![0, 1, 4, 5, 8, 9], vec![12]));
}

/// The same numbers in every run.
struct Random(u64);

impl Random {
    /// A number from 0 on, below `limit`.
    fn below(&mut self, limit: usize) -> usize {
        // A linear congruential generator.
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % limit
    }

    /// Takes a byte out, puts one in, writes another one, or cuts the rest off.
    fn change(&mut self, bytes: &mut Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        let at = self.below(bytes.len());
        match self.below(5) {
            0 => bytes.truncate(at),
            1 => drop(bytes.remove(at)),
            2 => bytes.insert(at, self.below(256) as u8),
            _ => bytes[at] = self.below(256) as u8,
        }
    }
}

/// These items, with the numbers in the names of those of files that they have
/// where they are.
fn numbered(items: Vec<(&str, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    let (mut file, mut piece) = (0, 0);
    let mut name = |name: &str| {
        if !name.starts_with("attachments/0") {
            name.to_owned()
        } else if name.ends_with(".json") {
            (file, piece) = (file + 1, 0);
            format!("attachments/{file:09}.json")
        } else {
            piece += 1;
            format!("attachments/{file:09}/{piece:06}")
        }
    };
    items.into_iter().map(|(old, content)| (name(old), content)).collect()
}

/// Whoever wrote a backup can have made it up. The index has the files that
/// somebody has who reads all of it.
#[test]
fn whatever_is_in_a_backup_it_has_the_same_files() {
    let reader = FileReader::of_a_test();
    let mut random = Random(1);
    let mut kinds = BTreeSet::new();
    for _ in 0..150 {
        let mut items = all_sorts();
        for _ in 0..=random.below(3) {
            // The first one is its manifest, without which nobody reads on.
            let [at, other] = [0; 2].map(|_| 1 + random.below(items.len() - 1));
            match random.below(5) {
                0 => drop(items.remove(at)),
                1 => items.insert(at, items[other].clone()),
                2 => items.swap(at, other),
                _ => random.change(&mut items[at].1),
            }
        }
        let mut body = match random.below(2) {
            0 => tar_of(&items),
            _ => tar_of(&numbered(items)),
        };
        if random.below(3) == 0 {
            random.change(&mut body);
        }
        let file = reader.seal(&body);
        if let Some(through) = read_through(&reader, &file) {
            assert!(look_into(&reader, &file) == through);
            kinds.insert((through.damaged, through.files.len(), through.left_out));
        }
    }
    // It was not the same every time.
    assert!(kinds.len() > 12, "{kinds:?}");
}

/// Somebody changed what they cannot read. That costs what is in the same
/// chunk, and nobody takes the rest for something else.
#[test]
fn a_changed_file_has_the_rest_as_it_was() {
    let reader = FileReader::of_a_test();
    let original = reader.seal(&tar_of(&in_three_chunks()));
    let files = look_into(&reader, &original).files;
    let mut random = Random(2);
    let mut more = 0;
    for _ in 0..35 {
        let mut file = original.clone();
        random.change(&mut file);
        if let Some(through) = read_through(&reader, &file) {
            let found = look_into(&reader, &file);
            let before = through.files.len();
            assert!(through.damaged && found.files[..before] == through.files[..]);
            for (index, (file, content)) in found.files.iter().enumerate() {
                let (as_it_was, whole) = &files[index];
                assert!(file == as_it_was && (content.is_none() || content == whole));
            }
            more += usize::from(found.files.len() > before);
        }
    }
    assert!(more > 5, "{more}");
}

/// A file that was cut short has the files before that.
#[test]
fn a_backup_cut_short_has_the_files_before() {
    let reader = FileReader::of_a_test();
    let file = reader.seal(&tar_of(&in_three_chunks()));
    let mut counts = BTreeSet::new();
    // Also between two chunks.
    let whole_chunks = [1, 2].map(|chunks| HEADER_BYTES + sealed_len(chunks * CHUNK_BYTES as u64) as usize);
    let cuts = (HEADER_BYTES..file.len()).step_by(9973).chain(whole_chunks);
    for len in cuts.chain([file.len() - 1]) {
        let found = look_into(&reader, &file[..len]);
        assert!(found.damaged, "{len}");
        if let Some(through) = read_through(&reader, &file[..len]) {
            assert!(found == through, "{len}");
            counts.insert(found.files.len());
        }
    }
    assert_eq!(counts, BTreeSet::from([5, 6]));
    let nothing = look_into(&reader, &reader.seal(&tar::END));
    let damaged = Found {
        damaged: true,
        ..Found::default()
    };
    assert_eq!(nothing, damaged);
}

/// What is not asked for is not read. So it takes no longer to find the files
/// of a large backup, and each can be read from anywhere.
#[test]
fn a_large_file_is_read_from_anywhere() {
    let reader = FileReader::of_a_test();
    let content = bytes(1, 2 * PIECE_BYTES + 3);
    let mut writer = BackupWriter::to_body(&front());
    for (message, content) in [("1", &content[..]), ("2", &content[..PIECE_BYTES]), ("3", &[9; 9])] {
        assert!(writer.file(&item(message, FileRole::Document, content.len())));
        content.chunks(PIECE_BYTES).for_each(|piece| writer.piece(piece));
    }
    let mut file = reader.seal(&writer.finish());
    // In the middle of the second piece of the first one.
    let spoiled = PIECE_BYTES + 5 * CHUNK_BYTES;
    file[spoiled] ^= 1;
    let indexed = index(&reader, &file);
    assert_eq!((indexed.files, indexed.left_out, indexed.damaged), (3, 0, false));
    let index = &indexed.index;
    let [first, second, third] = [0, 1, 2].map(|number| index.file(number).unwrap());
    for (at, len) in [
        (0, 10),
        (0, PIECE_BYTES),
        (PIECE_BYTES - 5, 10),
        (2 * PIECE_BYTES - 1, 3),
        (2 * PIECE_BYTES, 100),
        (2 * PIECE_BYTES + 3, 1),
        (usize::MAX, usize::MAX),
    ] {
        let end = content.len().min(at.saturating_add(len));
        let read = index.read(first, at as u64, len).unwrap();
        assert!(read == content.get(at..end).unwrap_or_default(), "{len} from {at}");
    }
    for (at, len) in [(spoiled - 5000, 5000), (0, usize::MAX)] {
        assert!(
            is_damage(&index.read(first, at as u64, len).unwrap_err()),
            "{len} from {at}"
        );
    }
    assert!(index.read(second, 0, usize::MAX).unwrap() == content[..PIECE_BYTES]);
    assert_eq!(index.read(third, 0, usize::MAX).unwrap(), [9; 9]);
}

/// Nobody runs out of memory over a backup with more files than any phone has.
#[test]
fn it_holds_only_so_many() {
    let reader = FileReader::of_a_test();
    let mut writer = BackupWriter::to_body(&front());
    let files = [
        ("1", FileRole::Picture),
        ("1", FileRole::Small),
        ("2", FileRole::Voice),
        ("3", FileRole::Voice),
    ];
    for (message, role) in files {
        assert!(writer.file(&item(message, role, 4)));
        writer.piece(&[4; 4]);
    }
    let file = reader.seal(&writer.finish());
    for (most, files, left_out) in [(0, 0, 4), (1, 1, 3), (3, 2, 1), (4, 3, 0)] {
        let mut indexing = Indexing::new(reader.body(file.clone(), file.len() as u64));
        indexing.most = most;
        while indexing.step().unwrap() {}
        let indexed = indexing.finish();
        assert_eq!(
            (indexed.files, indexed.left_out, indexed.damaged),
            (files, left_out, false)
        );
        assert_eq!(indexed.index.count() as usize, most);
        assert_eq!(indexed.index.pieces.len(), most);
    }
}

/// What a backup says about a file can be as long as an item. A look at many
/// at once ends when that is much.
#[test]
fn long_descriptions_come_one_by_one() {
    let reader = FileReader::of_a_test();
    let mut writer = BackupWriter::to_body(&front());
    let long = "m".repeat(2 * DESCRIPTIONS_BYTES);
    for message in ["1", &long, "2", "3"] {
        assert!(writer.file(&item(message, FileRole::Voice, 0)));
    }
    let file = reader.seal(&writer.finish());
    let index = index(&reader, &file).index;
    let lens = |first| -> Vec<_> {
        let described = index.descriptions(first, 100).unwrap();
        described.iter().map(|(_, file)| file.message.as_str().len()).collect()
    };
    assert_eq!((lens(0), lens(2)), (vec![1, long.len()], vec![1, 1]));
    assert!(lens(4).is_empty() && lens(u32::MAX).is_empty());
}
