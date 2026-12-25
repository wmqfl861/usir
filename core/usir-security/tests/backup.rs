// SPDX-License-Identifier: AGPL-3.0-only

//! Backup files (`contracts/formats/backup.md`) against the test vectors of
//! `contracts/testvectors/backup/`, which the Python reference
//! implementation and a second Python reader agree on, and a writer's files
//! read back.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::Arc;

use common::{bytes_of, cases, hex, id, load, text, to_hex};
use serde_json::{Value as Json, json};
use sha2::{Digest as _, Sha256};
use usir_security::backup::body::index::Indexing;
use usir_security::backup::body::{BackupReader, BackupSecrets, BackupWriter, Entry, Front, LineKind};
use usir_security::backup::file::{FileWriter, HEADER_BYTES, Header, NewFileError, ReadAt};
use usir_security::backup::files::{FileItem, PIECE_BYTES, Unproven};
use usir_security::backup::import::{Check, Import};
use usir_security::backup::{BackupError, codes, tar};
use usir_security::declaration::DeclarationError;
use usir_security::password::{KdfParams, Password, Weakness};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::block_on;
use usir_types::archive::FileRole;
use usir_types::time::Timestamp;
use usir_types::{ConversationId, EventId, MessageId, Rng, UserId};
use zeroize::Zeroizing;

mod common;

fn sha256(bytes: &[u8]) -> String {
    to_hex(&Sha256::digest(bytes))
}

fn params(case: &Json) -> KdfParams {
    let number = |field: &str| case[field].as_u64().unwrap().try_into().unwrap();
    KdfParams::new(number("m_kib"), number("t")).unwrap()
}

/// The salt of a vector: writing a file draws nothing else.
struct Salt([u8; 16]);

impl Rng for Salt {
    fn fill_bytes(&self, dest: &mut [u8]) {
        dest.copy_from_slice(&self.0);
    }
}

// ---------------------------------------------------------------------------
// The layers, one by one

#[test]
fn passwords() {
    let data = load("backup/password.json");
    for case in cases(&data, "normalize") {
        let password = Password::new(text(case, "password"));
        assert_eq!(to_hex(password.expose()), text(case, "utf8_hex"), "{}", id(case));
        let as_new = match password.weakness() {
            None => "fine",
            Some(Weakness::TooShort) => "too_short",
            Some(Weakness::TooSimple) => "too_simple",
        };
        assert_eq!(as_new, text(case, "for_export"), "{}", id(case));
    }
    for case in cases(&data, "derive") {
        let password = Password::new(text(case, "password"));
        let salt = hex(text(case, "salt_hex")).try_into().unwrap();
        let key = password.stretch(&salt, params(case)).unwrap();
        assert_eq!(to_hex(key.as_ref()), text(case, "argon2id_hex"), "{}", id(case));
        // The header with its check value opens.
        let header = hex(text(case, "header_start_hex")).into_iter();
        let header: Vec<u8> = header.chain(hex(text(case, "check_hex"))).collect();
        let header = Header::parse(&header).unwrap();
        assert_eq!(header.params(), params(case), "{}", id(case));
        assert!(header.unlock(&password).is_ok(), "{}", id(case));
    }
}

/// Reads a whole tar file, given in parts of `part` bytes.
fn read_tar(data: &[u8], part: usize) -> Result<Vec<(String, Vec<u8>)>, BackupError> {
    let mut reader = tar::Reader::new();
    let mut items: Vec<(String, Vec<u8>)> = Vec::new();
    for mut bytes in data.chunks(part) {
        while !bytes.is_empty() {
            let (used, step) = reader.step(bytes)?;
            match step {
                tar::Step::Item { name, .. } => items.push((name, Vec::new())),
                tar::Step::Content => items.last_mut().unwrap().1.extend_from_slice(&bytes[..used]),
                tar::Step::Passed => {}
            }
            bytes = &bytes[used..];
        }
    }
    reader.end().map(|()| items)
}

fn write_tar(items: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, content) in items {
        let size = content.len() as u64;
        out.extend_from_slice(&tar::header(name, size));
        out.extend_from_slice(content);
        out.extend_from_slice(&vec![0; tar::padding(size)]);
    }
    out.extend_from_slice(&tar::END);
    out
}

fn items(case: &Json) -> Vec<(String, Vec<u8>)> {
    let items = case["items"].as_array().unwrap().iter();
    items
        .map(|item| (text(item, "name").to_owned(), bytes_of(&item["content"], b"")))
        .collect()
}

#[test]
fn tar_files() {
    let data = load("backup/tar.json");
    for case in cases(&data, "write") {
        let items = items(case);
        let file = write_tar(&items);
        assert_eq!(file, bytes_of(&case["tar"], b""), "{}", id(case));
        assert_eq!(sha256(&file), text(case, "sha256"), "{}", id(case));
        for part in [file.len(), 512, 100, 1] {
            assert_eq!(read_tar(&file, part).as_ref(), Ok(&items), "{} in {part}", id(case));
        }
    }
    for case in cases(&data, "refuse") {
        let file = bytes_of(&case["tar"], b"");
        for part in [file.len().max(1), 100] {
            let refused = read_tar(&file, part).unwrap_err();
            assert_eq!(refused.code(), text(case, "error"), "{} in {part}", id(case));
        }
    }
}

// ---------------------------------------------------------------------------
// What a reader takes from a backup

/// Everything a reader gives, `part` bytes at a time, and what it left out,
/// as the vectors write it.
fn outcome(mut reader: BackupReader, data: &[u8], part: usize) -> (Vec<Entry>, Json) {
    let mut entries = Vec::new();
    let mut ended = Ok(());
    let mut parts = data.chunks(part);
    'reading: loop {
        loop {
            match reader.next_entry() {
                Ok(Some(entry)) => entries.push(entry),
                Ok(None) => break,
                Err(error) => {
                    assert_eq!(reader.next_entry(), Err(error), "an error stays");
                    ended = Err(error);
                    break 'reading;
                }
            }
        }
        match parts.next() {
            Some(bytes) => reader.push(bytes),
            None if entries.last() == Some(&Entry::End) => break,
            None => reader.end(),
        }
    }
    if let Err(error) = ended {
        return (entries, json!({ "result": error.code() }));
    }
    let left_out = reader.left_out();
    let Some(Entry::Front(front)) = entries.first() else {
        panic!("a backup starts with its front");
    };
    let count = |wanted: fn(&Entry) -> bool| entries.iter().filter(|entry| wanted(entry)).count();
    let files: Vec<_> = files_of(&entries)
        .into_iter()
        .map(|(file, content)| {
            json!({
                "conversation": file.conversation.as_str(),
                "message": file.message.as_str(),
                "event_id": file.event_id.as_ref().map(EventId::as_str),
                "role": role_name(file.role),
                "size": file.size,
                "unproven": file.unproven.map(unproven_name),
                "sha256": sha256(&content),
            })
        })
        .collect();
    assert_eq!(count(|entry| matches!(entry, Entry::Front(_))), 1);
    assert_eq!(count(|entry| matches!(entry, Entry::End)), 1);
    let mut kinds = BTreeMap::new();
    for entry in &entries {
        if let Entry::Archive(kind, _) = entry {
            *kinds.entry(kind.name()).or_insert(0) += 1;
        }
    }
    let identity = match (&front.identity, left_out.identity) {
        (Some(_), None) => Some("valid"),
        (None, reason) => reason.map(DeclarationError::code),
        (Some(_), Some(_)) => panic!("used and left out"),
    };
    let secrets = front.secrets.by_name().into_iter();
    let secrets: Vec<_> = secrets
        .filter_map(|(name, value)| value.as_ref().map(|_| name))
        .collect();
    assert!(!left_out.secrets || secrets.is_empty());
    let result = json!({
        "result": "valid",
        "user_id": front.user_id.as_str(),
        "created_ts": front.created.as_millis(),
        "identity": identity,
        "secrets": if left_out.secrets { Json::Null } else { json!(secrets) },
        "room_keys": count(|entry| matches!(entry, Entry::RoomKey(_))),
        "archive": kinds,
        "files": files,
        "unknown": {
            "items": left_out.unknown_items,
            "secrets": left_out.unknown_secrets,
            "archive": left_out.unknown_kinds,
            "files": left_out.unknown_roles,
        },
        "unreadable": {
            "room_keys": left_out.room_keys,
            "archive": left_out.archive,
            "files": left_out.files,
        },
    });
    (entries, result)
}

/// The files that are whole, with their content.
fn files_of(entries: &[Entry]) -> Vec<(FileItem, Vec<u8>)> {
    let mut files: Vec<(FileItem, Vec<u8>)> = Vec::new();
    let is_whole = |(file, content): &(FileItem, Vec<u8>)| content.len() as u64 == file.size;
    for entry in entries {
        match entry {
            Entry::File(file) => {
                files.pop_if(|last| !is_whole(last));
                files.push(((**file).clone(), Vec::new()));
            }
            Entry::Piece(bytes) => {
                let (file, content) = files.last_mut().expect("a piece belongs to a file");
                content.extend_from_slice(bytes);
                assert!(!bytes.is_empty() && content.len() as u64 <= file.size);
            }
            _ => {}
        }
    }
    files.pop_if(|last| !is_whole(last));
    files
}

fn unproven_name(why: Unproven) -> &'static str {
    match why {
        Unproven::Doubt => "doubt",
        Unproven::OldBackup => "old_backup",
    }
}

fn role_name(role: FileRole) -> &'static str {
    match role {
        FileRole::Picture => "picture",
        FileRole::Document => "document",
        FileRole::Voice => "voice",
        FileRole::Small => "small",
    }
}

/// What a case expects, without its inputs. Unknown names are compared as a
/// set.
fn expected(case: &Json) -> Json {
    let inputs = ["id", "note", "items", "password", "file_base64", "body_sha256"];
    let mut expected = case.as_object().unwrap().clone();
    expected.retain(|field, _| !inputs.contains(&field.as_str()));
    let unknown = expected.get_mut("unknown").and_then(Json::as_object_mut);
    for names in unknown.into_iter().flat_map(|unknown| unknown.values_mut()) {
        let sorted: BTreeSet<_> = names
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        *names = json!(sorted);
    }
    Json::Object(expected)
}

#[test]
fn the_items_of_a_backup() {
    let data = load("backup/body.json");
    let mut valid = 0;
    for case in cases(&data, "cases") {
        let body = write_tar(&items(case));
        for part in [body.len(), 700, 64] {
            let (_, got) = outcome(BackupReader::from_body(), &body, part);
            assert_eq!(got, expected(case), "{} in {part}", id(case));
        }
        valid += usize::from(case["result"] == "valid");
    }
    assert!(valid > 40);
}

/// Every body goes into an archive as far as it can be read: what the vector
/// says of it is what the import tells the user.
#[test]
fn backups_are_imported_to_be_read() {
    let data = load("backup/body.json");
    let codes = [codes::DAMAGED, codes::MALFORMED, codes::NEWER_FORMAT];
    let mut taken = 0;
    for case in cases(&data, "cases") {
        let body = write_tar(&items(case));
        let (entries, _) = outcome(BackupReader::from_body(), &body, 700);
        let begun = matches!(entries.first(), Some(Entry::Front(_)));
        // Nobody asks for the files, so the import ends with the first one.
        let ends_early = entries.iter().any(|entry| matches!(entry, Entry::File(_)));
        let archive = Arc::new(MemoryArchive::new());
        let read = |accept_damaged| {
            let mut import = Import::to_read(BackupReader::from_body(), archive.clone(), accept_damaged);
            block_on(async {
                for bytes in body.chunks(700) {
                    import.push(bytes).await?;
                }
                import.end().await
            })
        };
        let mut check = Check::new(BackupReader::from_body());
        let checked = body.chunks(700).try_for_each(|bytes| check.push(bytes));
        let checked = checked.and_then(|()| check.end());
        let whole = case["result"] == "valid";
        match read(false) {
            Ok(imported) => {
                assert!(whole == checked.is_ok() && !imported.damaged, "{}", id(case));
                if !whole {
                    assert!(ends_early, "{}", id(case));
                    continue;
                }
                let said = json!([
                    case["unknown"]["items"],
                    case["unknown"]["secrets"],
                    case["unknown"]["archive"]
                ]);
                let later = said != json!([[], [], []]) || case["identity"] == "unsupported_version";
                let is_said = imported.needs_update == later;
                assert!(is_said || (ends_early && !imported.needs_update), "{}", id(case));
                assert_eq!(imported.files, 0, "{}", id(case));
                let messages = case["archive"]["message"].as_u64().unwrap_or(0);
                assert!(imported.messages <= messages, "{}", id(case));
                let unreadable = &case["unreadable"];
                let left_out = unreadable["room_keys"].as_u64().unwrap() + unreadable["archive"].as_u64().unwrap();
                assert!(imported.left_out >= left_out, "{}", id(case));
                taken += imported.messages;
            }
            Err(error) => {
                assert!(!whole, "{}: {error}", id(case));
                assert_eq!(checked.unwrap_err().code, error.code, "{}", id(case));
                assert!(codes.contains(&error.code.as_str()), "{}: {error}", id(case));
                // Once its beginning is read, the good part of it can be had.
                assert_eq!(error.code == codes::DAMAGED, begun, "{}", id(case));
                assert_eq!(read(true).is_ok_and(|part| part.damaged), begun, "{}", id(case));
            }
        }
    }
    assert!(taken > 10);
}

/// A file that is all in the memory.
struct InMemory(Vec<u8>);

impl ReadAt for InMemory {
    fn read_exact_at(&self, buffer: &mut [u8], at: u64) -> io::Result<()> {
        let there = self.0[at as usize..].get(..buffer.len());
        buffer.copy_from_slice(there.ok_or(io::ErrorKind::UnexpectedEof)?);
        Ok(())
    }
}

/// Whoever only looks where the files are finds the same ones as whoever reads
/// all of a backup.
#[test]
fn the_files_are_found_without_the_rest() {
    let data = load("backup/body.json");
    let params = KdfParams::new(19_456, 2).unwrap();
    let password = Password::new(PASSWORD);
    let (mut unlocked, mut found, mut spoiled) = (None, 0, 0);
    for case in cases(&data, "cases") {
        let items = items(case);
        if !items.iter().any(|(name, _)| name.starts_with("attachments/")) {
            continue;
        }
        let body = write_tar(&items);
        if body.len() > 4 << 20 {
            // An item that is too large, which takes long to encrypt. Both
            // readers leave it to the same code to refuse it.
            continue;
        }
        let mut file = Vec::new();
        // The salt is always the same, and so is the key.
        let mut writer = FileWriter::new(&password, params, &Salt([7; 16]), &mut file).unwrap();
        writer.write(&body, &mut file);
        writer.finish(&mut file);
        let unlocked = unlocked.get_or_insert_with(|| Header::parse(&file).unwrap().unlock(&password).unwrap());
        let len = file.len() as u64;
        let mut indexing = Indexing::new(unlocked.body(InMemory(file), len));
        while indexing.step().unwrap() {}
        let indexed = indexing.finish();
        let index = &indexed.index;

        let (entries, got) = outcome(BackupReader::from_body(), &body, 700);
        let is_whole = got["result"] == "valid";
        assert_eq!(indexed.damaged, !is_whole, "{}", id(case));
        let files = files_of(&entries);
        let described = index.descriptions(0, usize::MAX).unwrap();
        assert_eq!(described.len(), files.len(), "{}", id(case));
        for ((file, item), (expected, content)) in described.iter().zip(&files) {
            assert_eq!(item, expected, "{}", id(case));
            assert!(index.read(*file, 0, usize::MAX).unwrap() == *content, "{}", id(case));
        }
        if is_whole {
            assert_eq!(json!(indexed.left_out), got["unreadable"]["files"], "{}", id(case));
            let later = [&got["unknown"]["items"], &got["unknown"]["files"]];
            assert_eq!(indexed.needs_update, later != [&json!([]); 2], "{}", id(case));
        }
        found += files.len();
        spoiled += usize::from(!is_whole);
    }
    assert!(found > 20 && spoiled > 5, "{found} files, {spoiled} spoiled");
}

/// What is too large is refused before any of it has been kept in memory.
#[test]
fn the_size_of_an_item_is_checked_before_its_content() {
    let data = load("backup/body.json");
    let case = cases(&data, "cases").iter().find(|case| id(case) == "item-over-8-mib");
    let body = write_tar(&items(case.unwrap()));
    let mut reader = BackupReader::from_body();
    // The manifest and its header take two blocks, the next header one.
    reader.push(&body[..3 * 512]);
    assert_eq!(reader.next_entry(), Err(BackupError::Malformed));
}

/// Opens a file whose header the caller has not read yet.
fn open(password: &str, file: &[u8], part: usize) -> Result<Vec<u8>, BackupError> {
    let header = Header::parse(&file[..file.len().min(HEADER_BYTES)])?;
    let mut reader = header.unlock(&Password::new(password))?;
    let mut opened = Vec::new();
    for bytes in file[HEADER_BYTES..].chunks(part) {
        reader.push(bytes);
        while let Some(chunk) = reader.next_chunk()? {
            opened.extend_from_slice(&chunk);
        }
        assert!(!reader.is_complete(), "nobody can tell before the end");
    }
    reader.end();
    while let Some(chunk) = reader.next_chunk()? {
        opened.extend_from_slice(&chunk);
    }
    assert!(reader.is_complete());
    assert_eq!(reader.next_chunk(), Ok(None));
    Ok(opened)
}

#[test]
fn backup_files() {
    let data = load("backup/file.json");
    let mut files = BTreeMap::new();
    for case in cases(&data, "seal") {
        let body = bytes_of(&case["body"], b"");
        let salt = Salt(hex(text(case, "salt_hex")).try_into().unwrap());
        for part in [body.len(), 65_536, 1000] {
            let mut file = Vec::new();
            let password = Password::new(text(case, "password"));
            let mut writer = FileWriter::new(&password, params(case), &salt, &mut file).unwrap();
            assert_eq!(to_hex(&file), text(case, "header_hex"), "{}", id(case));
            body.chunks(part).for_each(|bytes| writer.write(bytes, &mut file));
            writer.finish(&mut file);
            assert_eq!(sha256(&file), text(case, "file_sha256"), "{} in {part}", id(case));
            files.insert(id(case), file);
        }
        for part in [files[id(case)].len(), 65_552, 1000] {
            let opened = open(text(case, "password"), &files[id(case)], part);
            assert_eq!(opened.as_ref(), Ok(&body), "{} in {part}", id(case));
        }
    }
    for case in cases(&data, "open") {
        let file = bytes_of(&case["file"], &files[text(case, "base")]);
        let refused = open(text(case, "password"), &file, 50_000).unwrap_err();
        assert_eq!(refused.code(), text(case, "error"), "{}", id(case));
    }
}

#[test]
fn a_complete_sample_and_a_key_file() {
    use base64::Engine as _;
    let data = load("backup/file.json");
    for case in cases(&data, "samples") {
        let file = base64::engine::general_purpose::STANDARD.decode(text(case, "file_base64"));
        let file = file.unwrap();
        let header = Header::parse(&file).unwrap();
        let reader = header.unlock(&Password::new(text(case, "password"))).unwrap();
        let (entries, got) = outcome(BackupReader::from_file(reader), &file[HEADER_BYTES..], 1000);
        assert_eq!(got, expected(case));
        let Some(Entry::Front(front)) = entries.first() else {
            panic!("no front");
        };
        let identity = front.identity.as_ref().unwrap();
        assert_eq!(identity.chain.current_key(), identity.seed.identity_key().public_key());
        let key_file = id(case) == "key-file";
        assert_eq!(front.secrets.key_backup_version.as_deref(), (!key_file).then_some("3"));
        // A key file ends with the identity.
        assert_eq!(entries.len() == 2, key_file);
    }
}

// ---------------------------------------------------------------------------
// Writing

const USER: &str = "@uaaaaaaaaaaaaaaaa:hs1.usir.test";
const PASSWORD: &str = "correct horse battery staple";

fn front(user_id: &str) -> Front {
    Front {
        user_id: UserId::new(user_id),
        created: Timestamp::from_millis(1_797_940_000_000),
        identity: None,
        secrets: BackupSecrets::default(),
    }
}

fn object(value: Json) -> serde_json::Map<String, Json> {
    match value {
        Json::Object(object) => object,
        other => panic!("not an object: {other}"),
    }
}

fn message(conversation: &str, id: &str, content: Json) -> serde_json::Map<String, Json> {
    object(json!({ "conversation": conversation, "id": id, "content": content }))
}

fn conversation(id: &str) -> serde_json::Map<String, Json> {
    object(json!({ "id": id, "kind": "direct", "data": {} }))
}

fn read_back(body: &[u8]) -> (Vec<Entry>, Json) {
    outcome(BackupReader::from_body(), body, 10_000)
}

/// Writes what was read, except for the entry that ends it.
fn write_again(mut writer: BackupWriter, entries: &[Entry]) -> Vec<u8> {
    let mut out = writer.take().to_vec();
    for entry in entries {
        match entry {
            Entry::RoomKey(key) => assert!(writer.room_key(key)),
            Entry::Archive(kind, value) => assert!(writer.archive(*kind, value)),
            Entry::File(file) => assert!(writer.file(file)),
            Entry::Piece(bytes) => writer.piece(bytes),
            Entry::Front(_) | Entry::End => {}
        }
        out.extend_from_slice(&writer.take());
    }
    out.extend_from_slice(&writer.finish());
    out
}

/// The writer gives the bytes that the reference implementation gives.
#[test]
fn a_sample_written_again_is_the_same_file() {
    use base64::Engine as _;
    let data = load("backup/file.json");
    for case in cases(&data, "samples") {
        let file = base64::engine::general_purpose::STANDARD.decode(text(case, "file_base64"));
        let file = file.unwrap();
        let header = Header::parse(&file).unwrap();
        let password = Password::new(text(case, "password"));
        let reader = BackupReader::from_file(header.unlock(&password).unwrap());
        let (entries, _) = outcome(reader, &file[HEADER_BYTES..], 4096);
        let Some(Entry::Front(front)) = entries.first() else {
            panic!("no front");
        };
        let body = write_again(BackupWriter::to_body(front), &entries);
        assert_eq!(sha256(&body), text(case, "body_sha256"), "{}", id(case));
        let salt = Salt(file[23..39].try_into().unwrap());
        let writer = BackupWriter::to_file(front, &password, header.params(), &salt).unwrap();
        assert!(write_again(writer, &entries) == file, "{}", id(case));
    }
}

/// A body of the front alone, and secrets with a version that needs escapes.
#[test]
fn what_is_missing_is_not_written() {
    let mut front = front(USER);
    let (entries, _) = read_back(&BackupWriter::to_body(&front).finish());
    assert_eq!(entries.len(), 2);
    front.secrets.record_key = Some(Zeroizing::new("a\"b\\c".to_owned()));
    front.secrets.key_backup_version = Some("\n\"5\"".to_owned());
    let (entries, _) = read_back(&BackupWriter::to_body(&front).finish());
    let Some(Entry::Front(read)) = entries.into_iter().next() else {
        panic!("no front");
    };
    assert_eq!(*read, front);
}

/// The sender of a message decides what is in it: one that a reader could
/// not read must not take the rest of the backup along.
#[test]
fn a_line_that_cannot_be_read_back_is_not_written() {
    let nested = |levels: usize| (0..levels).fold(json!(0), |inner, _| json!([inner]));
    let mut writer = BackupWriter::to_body(&front(USER));
    assert!(writer.archive(LineKind::Conversation, &conversation("dm-1")));
    // The line, the message, its content and the arrays: 127 levels at most.
    assert!(writer.archive(LineKind::Message, &message("dm-1", "1", json!({ "x": nested(124) }))));
    assert!(!writer.archive(LineKind::Message, &message("dm-1", "2", json!({ "x": nested(125) }))));
    // As long as an item, with and without room for the newline.
    let empty = json!({ "message": message("dm-1", "3", json!("")) }).to_string().len();
    let long = |bytes: usize| message("dm-1", "3", json!("a".repeat(bytes - empty)));
    assert!(writer.archive(LineKind::Message, &long(8 * 1024 * 1024 - 1)));
    assert!(!writer.archive(LineKind::Message, &long(8 * 1024 * 1024)));
    // Out of place.
    assert!(!writer.archive(LineKind::Message, &message("dm-2", "4", json!({}))));
    assert!(!writer.archive(LineKind::Conversation, &object(json!({ "kind": "direct" }))));
    // A conversation that was left out does not become the one before.
    let mut deep = conversation("dm-2");
    deep.insert("data".to_owned(), nested(126));
    assert!(!writer.archive(LineKind::Conversation, &deep));
    assert!(!writer.archive(LineKind::Unread, &object(json!({ "conversation": "dm-2", "count": 1 }))));
    assert!(writer.archive(LineKind::Unread, &object(json!({ "conversation": "dm-1", "count": 1 }))));
    let (_, got) = read_back(&writer.finish());
    assert_eq!(got["archive"], json!({ "conversation": 1, "message": 2, "unread": 1 }));
    assert_eq!(got["unreadable"], json!({ "room_keys": 0, "archive": 0, "files": 0 }));
}

#[test]
fn many_lines_go_into_several_items() {
    let mut writer = BackupWriter::to_body(&front(USER));
    let mut body = Vec::new();
    let key = object(json!({ "session_key": "k".repeat(300_000) }));
    for _ in 0..5 {
        assert!(writer.room_key(&key));
    }
    assert!(writer.archive(LineKind::Conversation, &conversation("dm-1")));
    for number in 0..3000 {
        let content = json!({ "body": "x".repeat(1000) });
        assert!(writer.archive(LineKind::Message, &message("dm-1", &number.to_string(), content)));
        body.extend_from_slice(&writer.take());
    }
    assert!(body.len() > 1024 * 1024, "the first items are ready before the end");
    body.extend_from_slice(&writer.finish());
    let names: Vec<_> = read_tar(&body, 65_536)
        .unwrap()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names,
        [
            "manifest.json",
            "room-keys/000001.jsonl",
            "room-keys/000002.jsonl",
            "archive/000001.jsonl",
            "archive/000002.jsonl",
            "archive/000003.jsonl",
            "archive/000004.jsonl",
        ]
    );
    let (entries, got) = read_back(&body);
    assert_eq!(
        (&got["room_keys"], &got["archive"]["message"]),
        (&json!(5), &json!(3000))
    );
    let ids = entries.iter().filter_map(|entry| match entry {
        Entry::Archive(LineKind::Message, message) => message["id"].as_str(),
        _ => None,
    });
    assert!(ids.eq((0..3000).map(|number| number.to_string())), "in their order");
}

fn picture(message: &str, size: u64) -> FileItem {
    FileItem {
        conversation: ConversationId::new("dm-1"),
        message: MessageId::new(message),
        event_id: None,
        role: FileRole::Picture,
        size,
        unproven: None,
    }
}

/// Each file is a description and pieces of the same length, the last one of
/// what is left. An empty one has none.
#[test]
fn files_go_in_pieces() {
    let content: Vec<u8> = (0..2 * PIECE_BYTES + 3).map(|at| (at % 251) as u8).collect();
    let mut writer = BackupWriter::to_body(&front(USER));
    assert!(writer.archive(LineKind::Conversation, &conversation("dm-1")));
    for (message, len) in [("1", content.len()), ("2", 0), ("3", PIECE_BYTES)] {
        assert!(writer.file(&picture(message, len as u64)));
        content[..len].chunks(PIECE_BYTES).for_each(|piece| writer.piece(piece));
    }
    let body = writer.finish();
    let items = read_tar(&body, 65_536).unwrap();
    let names: Vec<_> = items
        .iter()
        .map(|(name, content)| (name.as_str(), content.len()))
        .collect();
    let description = |message, size| picture(message, size).bytes_in_backup();
    assert_eq!(
        names[2..],
        [
            ("attachments/000000001.json", names[2].1),
            ("attachments/000000001/000001", PIECE_BYTES),
            ("attachments/000000001/000002", PIECE_BYTES),
            ("attachments/000000001/000003", 3),
            ("attachments/000000002.json", names[6].1),
            ("attachments/000000003.json", names[7].1),
            ("attachments/000000003/000001", PIECE_BYTES),
        ]
    );
    // What the progress of an export counts for each: headers and padding too.
    let before = write_tar(&items[..2]).len();
    let files = [("1", content.len()), ("2", 0), ("3", PIECE_BYTES)];
    let counted: u64 = files
        .map(|(message, len)| description(message, len as u64))
        .iter()
        .sum();
    assert_eq!(before as u64 + counted, body.len() as u64);
    let (entries, _) = read_back(&body);
    let read: Vec<_> = files_of(&entries)
        .into_iter()
        .map(|(file, content)| (file.message, content))
        .collect();
    let expected = files.map(|(message, len)| (MessageId::new(message), content[..len].to_vec()));
    assert!(read == expected);
}

/// Whoever finds out halfway that a file is damaged goes on with the next
/// one, and a reader loses only the damaged one.
#[test]
fn a_file_that_is_not_whole_costs_only_itself() {
    let mut writer = BackupWriter::to_body(&front(USER));
    assert!(writer.file(&picture("1", PIECE_BYTES as u64 + 1)));
    writer.piece(&[1; PIECE_BYTES]);
    assert!(writer.file(&picture("2", 2)));
    writer.piece(&[2; 2]);
    assert!(writer.file(&picture("3", 3)));
    let (entries, got) = read_back(&writer.finish());
    let whole: Vec<_> = files_of(&entries).into_iter().map(|(file, _)| file).collect();
    assert_eq!(whole, [picture("2", 2)]);
    assert_eq!(got["unreadable"], json!({ "room_keys": 0, "archive": 0, "files": 2 }));
}

/// Six digits tell the pieces apart, so a file has less than a TiB.
#[test]
fn a_file_with_too_many_pieces_is_not_written() {
    let mut writer = BackupWriter::to_body(&front(USER));
    let most = 999_999 * PIECE_BYTES as u64;
    assert!(!writer.file(&picture("1", most + 1)));
    assert!(writer.file(&picture("2", most)));
    let names: Vec<_> = read_tar(&writer.finish(), 65_536).unwrap();
    assert_eq!(names.len(), 2);
    assert_eq!(names[1].0, "attachments/000000001.json");
}

#[test]
#[should_panic(expected = "the archive comes before the files")]
fn messages_after_a_file_are_a_mistake() {
    let mut writer = BackupWriter::to_body(&front(USER));
    writer.file(&picture("1", 0));
    writer.archive(LineKind::Setting, &object(json!({ "key": "k", "value": 1 })));
}

#[test]
#[should_panic(expected = "not the next piece of the file")]
fn a_piece_of_another_length_is_a_mistake() {
    let mut writer = BackupWriter::to_body(&front(USER));
    writer.file(&picture("1", PIECE_BYTES as u64 + 1));
    writer.piece(&[0; PIECE_BYTES - 1]);
}

#[test]
fn a_new_file_needs_a_good_password_and_gets_a_new_salt() {
    let least = KdfParams::new(19_456, 2).unwrap();
    let salts = [Salt([1; 16]), Salt([2; 16])];
    for (password, weakness) in [
        ("elevenchars", Weakness::TooShort),
        ("202612230930", Weakness::TooSimple),
    ] {
        let weak = BackupWriter::to_file(&front(USER), &Password::new(password), least, &salts[0]);
        assert_eq!(weak.unwrap_err(), NewFileError::WeakPassword(weakness), "{password}");
    }
    let [one, other] = salts.map(|salt| {
        let writer = BackupWriter::to_file(&front(USER), &Password::new(PASSWORD), least, &salt).unwrap();
        writer.finish()
    });
    assert_eq!(one.len(), other.len());
    assert_ne!(one[HEADER_BYTES..], other[HEADER_BYTES..]);
    assert!(open(PASSWORD, &one, 100).is_ok());
}

#[test]
#[should_panic(expected = "room keys come before the archive")]
fn room_keys_after_the_archive_are_a_mistake() {
    let mut writer = BackupWriter::to_body(&front(USER));
    writer.archive(LineKind::Setting, &object(json!({ "key": "k", "value": 1 })));
    writer.room_key(&object(json!({})));
}

/// A file that somebody else gives can hold anything: the reader answers
/// with an error or with fewer entries, never with a panic.
#[test]
fn changed_bodies_are_read_or_refused() {
    let data = load("backup/body.json");
    let complete = cases(&data, "cases").iter().find(|case| id(case) == "complete");
    let body = write_tar(&items(complete.unwrap()));
    let mut state = 1u64;
    let mut random = |below: usize| {
        // A linear congruential generator: the same changes in every run.
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % below
    };
    let mut results = BTreeSet::new();
    for _ in 0..4000 {
        let mut changed = body.clone();
        for _ in 0..=random(3) {
            let at = random(changed.len());
            match random(4) {
                0 => changed.truncate(at),
                1 => drop(changed.remove(at)),
                2 => changed.insert(at, random(256) as u8),
                _ => changed[at] = random(256) as u8,
            }
            changed.push(0);
        }
        let (_, got) = outcome(BackupReader::from_body(), &changed, 1 + random(5000));
        results.insert(got["result"].as_str().unwrap().to_owned());
    }
    assert!(results.contains("malformed"), "{results:?}");
}
