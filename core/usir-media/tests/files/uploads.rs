// SPDX-License-Identifier: AGPL-3.0-only

use std::collections::BTreeSet;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use futures::{FutureExt, StreamExt};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use usir_media::{Progress, State};
use usir_testkit::matrix::FileRequest::{self, Declare, Download, Release, Reserve, Upload};
use usir_types::archive::{FileOwner, FileRecord, FileRole, FileWriter, MessageRecord, Mutation};
use usir_types::error::codes::{M_NOT_YET_UPLOADED, NETWORK, NOT_FOUND, TIMEOUT};
use usir_types::error_codes::USIR_MEDIA_QUOTA_EXCEEDED;
use usir_types::media::{MediaDeclaration, MediaUri};
use usir_types::{Archive, ErrorKind, MatrixGateway, MessageId, NetworkState, Result, ServerApi, UsirError};

use crate::phone::{Begun, Phone, all, bytes, encrypt, now};

const SECOND: Duration = Duration::from_secs(1);
const HOUR: Duration = Duration::from_secs(60 * 60);
/// How much of a file goes at a time.
const PIECE: u64 = 64 << 10;
/// How large the files of [`Phone::sends_image`] are: the image, and its small
/// version.
pub const SIZES: [usize; 2] = [150_000, 9_000];
/// The media type of what only those with the key can read.
const ANYTHING: &str = "application/octet-stream";

impl Phone {
    /// The user sends a message that says this, with these files.
    fn sends(&mut self, content: Value, files: &[(FileRole, &[u8])]) -> MessageId {
        let id = self.next();
        let message = MessageRecord {
            sender: self.client.session().unwrap().user_id,
            ..self.record(&id, content)
        };
        let mut mutations = vec![Mutation::InsertMessage(message)];
        for (role, bytes) in files {
            let mut writer: Box<dyn FileWriter> = now(self.archive.create_file(Some(bytes.len() as u64))).unwrap();
            now(writer.write(bytes)).unwrap();
            now(writer.finish()).unwrap();
            let file = writer.id().clone();
            let owner = FileOwner::Message {
                conversation: self.chat.clone(),
                id: id.clone(),
                role: *role,
            };
            mutations.push(Mutation::PutFile {
                id: file.clone(),
                owner,
            });
            mutations.push(Mutation::SetFileNote {
                id: file,
                module: "media".to_owned(),
                value: Some(json!({})),
            });
        }
        self.commit_all(mutations);
        id
    }

    /// The user sends an image with a small version.
    pub fn sends_image(&mut self) -> MessageId {
        let small = json!({ "mimetype": "image/webp", "size": SIZES[1], "w": 600, "h": 800 });
        let info = json!({ "mimetype": "image/jpeg", "size": SIZES[0], "w": 1200, "h": 1600, "thumbnail_info": small });
        let content = json!({ "msgtype": "m.image", "body": "a.jpg", "info": info, "org.usir.number": 7 });
        let [image, small] = SIZES.map(bytes);
        self.sends(content, &[(FileRole::Picture, &image), (FileRole::Small, &small)])
    }

    /// The user sends any other file with so many bytes.
    pub fn sends_file(&mut self, length: usize) -> MessageId {
        let info = json!({ "mimetype": "application/pdf", "size": length });
        let content = json!({ "msgtype": "m.file", "body": "a.pdf", "info": info });
        self.sends(content, &[(FileRole::Document, &bytes(length))])
    }

    fn content(&self, message: &MessageId) -> Value {
        now(self.archive.message(&self.chat, message)).unwrap().unwrap().content
    }

    /// Begins to have the files of `message` on the server.
    pub fn begin_upload(&mut self, message: &MessageId, is_encrypted: bool) -> Begun<Value> {
        let (media, chat) = (self.media.clone(), self.chat.clone());
        let (message, used_for) = (message.clone(), self.used_for.clone());
        self.begin(async move { media.upload(&chat, &message, &used_for, is_encrypted).await })
    }

    fn uploaded(&self, message: &MessageId, is_encrypted: bool) -> Result<Option<Value>> {
        now(self.media.uploaded(&self.chat, message, is_encrypted))
    }

    pub fn try_upload(&mut self, message: &MessageId, is_encrypted: bool) -> Result<Value> {
        self.begin_upload(message, is_encrypted).now().expect("an end")
    }

    pub fn uploads(&mut self, message: &MessageId, is_encrypted: bool) -> Value {
        self.try_upload(message, is_encrypted).unwrap()
    }

    /// The file at this address as the server has it, and its media type.
    fn at(&self, uri: &Value) -> Option<(String, Vec<u8>)> {
        self.server.file_at(&parse(uri))
    }

    /// The file that a message shows with this `EncryptedFile`, as those read
    /// it who have the message. Whoever has only the server learns nothing.
    fn opened(&self, file: &Value) -> Vec<u8> {
        let (media_type, bytes) = self.at(&file["url"]).expect("a file there");
        assert_eq!(media_type, ANYTHING);
        let (key, start) = (key(file), start(file));
        let expected = json!({
            "v": "v2",
            "url": file["url"],
            "key": {
                "kty": "oct",
                "key_ops": ["encrypt", "decrypt"],
                "alg": "A256CTR",
                "k": URL_SAFE_NO_PAD.encode(key),
                "ext": true,
            },
            "iv": STANDARD_NO_PAD.encode(start),
            "hashes": { "sha256": STANDARD_NO_PAD.encode(Sha256::digest(&bytes)) },
        });
        assert_eq!(*file, expected);
        assert_eq!(start[8..], [0; 8]);
        encrypt(&bytes, key, start)
    }

    /// How much of the account's space the server has given away.
    pub fn used(&self) -> u64 {
        now(self.api.media_usage(None)).unwrap().account.used
    }

    fn declaration(&self, uri: &Value, size: usize, media_type: Option<&str>) -> FileRequest {
        Declare(MediaDeclaration {
            uri: parse(uri),
            used_for: self.used_for.clone(),
            size: size as u64,
            media_type: media_type.map(str::to_owned),
        })
    }
}

pub fn parse(uri: &Value) -> MediaUri {
    MediaUri::parse(uri.as_str().expect("an address")).unwrap()
}

/// The key of an `EncryptedFile`.
fn key(file: &Value) -> [u8; 32] {
    let key = URL_SAFE_NO_PAD.decode(file["key"]["k"].as_str().unwrap());
    key.unwrap().try_into().unwrap()
}

/// Where its counter begins.
fn start(file: &Value) -> [u8; 16] {
    let start = STANDARD_NO_PAD.decode(file["iv"].as_str().unwrap());
    start.unwrap().try_into().unwrap()
}

/// The `EncryptedFile`s of an image and of its small version.
fn files(says: &Value) -> [&Value; 2] {
    [&says["file"], &says["info"]["thumbnail_file"]]
}

/// So much of a file has gone.
fn gone(done: u64, total: usize) -> Progress {
    Progress {
        done,
        total: Some(total as u64),
        leaves: true,
    }
}

#[test]
fn only_those_who_get_the_message_read_its_files() {
    let mut phone = Phone::new();
    let image = phone.sends_image();
    let before = phone.content(&image);
    let mut says = phone.uploads(&image, true);
    let requests = phone.requests();
    for (file, size) in files(&says).into_iter().zip(SIZES) {
        assert_eq!(phone.opened(file), bytes(size));
        let uri = &file["url"];
        let about_it = requests.iter().filter(|request| match request {
            Declare(declaration) => declaration.uri == parse(uri),
            request => **request == Upload(parse(uri)),
        });
        let about_it: Vec<_> = about_it.cloned().collect();
        // What it is the server does not hear.
        assert_eq!(about_it, [phone.declaration(uri, size, None), Upload(parse(uri))]);
    }
    assert_eq!(requests.len(), 6);
    assert_eq!(requests.iter().filter(|request| **request == Reserve).count(), 2);
    let [large, small] = files(&says);
    assert_ne!((key(large), start(large)), (key(small), start(small)));

    // Nothing else has changed.
    says.as_object_mut().unwrap().remove("file");
    says["info"].as_object_mut().unwrap().remove("thumbnail_file");
    assert_eq!(says, before);
    assert_eq!(phone.content(&image), before);
}

#[test]
fn where_everybody_may_read_nothing_is_encrypted() {
    let mut phone = Phone::new();
    let image = phone.sends_image();
    let says = phone.uploads(&image, false);
    let mut expected = phone.content(&image);
    let [uri, small] = [&says["url"], &says["info"]["thumbnail_url"]];
    expected["url"] = uri.clone();
    expected["info"]["thumbnail_url"] = small.clone();
    assert_eq!(says, expected);
    let requests = phone.requests();
    for (uri, size, media_type) in [(uri, SIZES[0], "image/jpeg"), (small, SIZES[1], "image/webp")] {
        assert_eq!(phone.at(uri), Some((media_type.to_owned(), bytes(size))));
        assert!(requests.contains(&phone.declaration(uri, size, Some(media_type))));
    }

    // A file of which the message does not say what it is.
    let content = json!({ "msgtype": "m.file", "body": "a", "info": { "size": 3 } });
    let file = phone.sends(content, &[(FileRole::Document, b"abc")]);
    let says = phone.uploads(&file, false);
    assert_eq!(phone.at(&says["url"]), Some((ANYTHING.to_owned(), b"abc".to_vec())));
}

#[test]
fn what_is_there_does_not_go_again() {
    let mut phone = Phone::new();
    let (image, file) = (phone.sends_image(), phone.sends_file(1));
    let says = [&image, &file].map(|message| phone.uploads(message, true));
    phone.requests();
    for _ in 0..2 {
        // The network can be away: nothing is asked of the server.
        phone.modules.set_reachable(false);
        assert_eq!([&image, &file].map(|message| phone.uploads(message, true)), says);
        phone.modules.set_reachable(true);
        phone.restart();
        phone.settle();
    }
    assert_eq!(phone.requests(), []);
}

#[test]
fn a_message_without_a_file_comes_back_as_it_is() {
    let mut phone = Phone::new();
    let content = json!({ "msgtype": "m.text", "body": "hello", "org.usir.number": 1 });
    let text = phone.sends(content.clone(), &[]);
    assert_eq!(phone.uploads(&text, true), content);
    assert_eq!(phone.requests(), []);
}

#[test]
fn a_file_that_is_not_here_does_not_go() {
    let mut phone = Phone::new();
    let content = json!({ "msgtype": "m.file", "body": "a", "info": { "size": 3 } });
    let without = phone.hears(content);
    for message in [without, MessageId::new("nobody-said-this")] {
        let error = phone.try_upload(&message, true).unwrap_err();
        assert_eq!((error.kind, &*error.code), (ErrorKind::NotFound, NOT_FOUND));
    }
    assert_eq!(phone.requests(), []);
}

/// The sending queue asks this right before a message goes out, when it cannot
/// wait for a file.
#[test]
fn whether_everything_is_there_is_known_without_the_network() {
    let mut phone = Phone::new();
    phone.modules.set_reachable(false);
    let text = json!({ "msgtype": "m.text", "body": "hello" });
    let message = phone.sends(text.clone(), &[]);
    assert_eq!(phone.uploaded(&message, true), Ok(Some(text)));
    let file = phone.sends_file(1);
    assert_eq!(phone.uploaded(&file, true), Ok(None));
    let nowhere = phone.hears(json!({ "msgtype": "m.file", "body": "a" }));
    assert_eq!(phone.uploaded(&nowhere, true).unwrap_err().kind, ErrorKind::NotFound);

    phone.modules.set_reachable(true);
    let image = phone.sends_image();
    phone.server.stop_files_after(Some(2));
    let upload = phone.begin_upload(&image, true);
    // The small version is there, and the image is not.
    assert_eq!(phone.uploaded(&image, true), Ok(None));
    drop(upload);
    phone.server.stop_files_after(None);
    let says = phone.uploads(&image, true);
    phone.requests();
    assert_eq!(phone.uploaded(&image, true), Ok(Some(says.clone())));
    assert_eq!(phone.uploaded(&image, false), Ok(None));
    phone.wait(23 * HOUR - SECOND);
    assert_eq!(phone.uploaded(&image, true), Ok(Some(says)));
    phone.wait(SECOND);
    assert_eq!(phone.uploaded(&image, true), Ok(None));
    assert_eq!(phone.requests(), []);

    // Now it is the small version that is not there.
    phone.uploads(&image, true);
    let files = now(phone.archive.files_of(&phone.chat, std::slice::from_ref(&image))).unwrap();
    let is_small = |file: &&FileRecord| {
        matches!(
            &file.owner,
            FileOwner::Message {
                role: FileRole::Small,
                ..
            }
        )
    };
    phone.commit(Mutation::SetFileNote {
        id: files.iter().find(is_small).unwrap().id.clone(),
        module: "media".to_owned(),
        value: Some(json!({})),
    });
    assert_eq!(phone.uploaded(&image, true), Ok(None));
}

/// Whatever the phone has not heard, nothing goes twice, nothing takes space
/// twice, and in the end everything is there.
#[test]
fn no_answer_that_is_lost_costs_anything() {
    for lost in 0.. {
        let mut phone = Phone::new();
        let image = phone.sends_image();
        phone.modules.lose_answer_after(lost);
        let first = phone.try_upload(&image, true);
        if first.is_ok() {
            // An address, a declaration and the file itself, twice.
            assert_eq!(lost, 6);
            return;
        }
        assert!(first.unwrap_err().is_retryable());
        assert_eq!(phone.state(&image), None);
        if lost % 2 == 0 {
            phone.restart();
        }
        let says = phone.uploads(&image, true);
        for (file, size) in files(&says).into_iter().zip(SIZES) {
            assert_eq!(phone.opened(file), bytes(size));
        }
        let requests = phone.requests();
        let gone = requests.iter().filter_map(|request| match request {
            Upload(uri) => Some(uri),
            _ => None,
        });
        let gone: Vec<_> = gone.collect();
        assert_eq!((gone.len(), BTreeSet::from_iter(gone).len()), (2, 2), "{lost}");
        assert_eq!(phone.used(), SIZES.iter().sum::<usize>() as u64);
    }
}

/// An account can have only so many addresses to which nothing went, and the
/// server keeps them for a day.
#[test]
fn a_phone_without_space_does_not_take_another_address_each_time() {
    let mut phone = Phone::new();
    let files = [1000, 2000].map(|length| phone.sends_file(length));
    for file in files.iter().cycle().take(6) {
        phone.archive.fail_next_commit();
        phone.try_upload(file, true).unwrap_err();
    }
    for (file, length) in files.iter().zip([1000, 2000]) {
        let says = phone.uploads(file, true);
        assert_eq!(phone.opened(&says["file"]), bytes(length));
    }
    let requests = phone.requests();
    let [Reserve, Declare(_), Upload(one), Reserve, Declare(_), Upload(other)] = &requests[..] else {
        panic!("{requests:?}");
    };
    assert_ne!(one, other);

    // By then the server has let go of it.
    let file = phone.sends_file(1000);
    phone.archive.fail_next_commit();
    phone.try_upload(&file, true).unwrap_err();
    phone.wait(25 * HOUR);
    let says = phone.uploads(&file, true);
    assert_eq!(phone.opened(&says["file"]), bytes(1000));
    let requests = phone.requests();
    assert!(
        matches!(&requests[..], [Reserve, Declare(_), Reserve, Declare(_), Upload(_)]),
        "{requests:?}"
    );
}

/// Nor when the one that a file had is too old by now.
#[test]
fn a_phone_without_space_takes_one_address_for_one_that_is_too_old() {
    let mut phone = Phone::new();
    let file = phone.sends_file(1000);
    phone.uploads(&file, true);
    phone.wait(25 * HOUR);
    phone.requests();
    for _ in 0..6 {
        phone.archive.fail_next_commit();
        phone.try_upload(&file, true).unwrap_err();
    }
    let says = phone.uploads(&file, true);
    assert_eq!(phone.opened(&says["file"]), bytes(1000));
    let requests = phone.requests();
    let reserved = requests.iter().filter(|request| matches!(request, Reserve)).count();
    assert_eq!(reserved, 1, "{requests:?}");
}

#[test]
fn what_broke_off_goes_again_to_the_same_place() {
    let mut phone = Phone::new();
    let file = phone.sends_file(SIZES[0]);
    phone.server.stop_files_after(Some(1));
    let upload = phone.begin_upload(&file, true);
    assert_eq!(phone.state(&file), Some(State::Leaving));
    drop(upload);
    phone.settle();
    assert_eq!(phone.state(&file), None);
    let requests = phone.requests();
    let [Reserve, Declare(_), Upload(uri)] = &requests[..] else {
        panic!("{requests:?}");
    };

    phone.server.stop_files_after(None);
    let says = phone.uploads(&file, true);
    assert_eq!(parse(&says["file"]["url"]), *uri);
    assert_eq!(phone.opened(&says["file"]), bytes(SIZES[0]));
    // Perhaps it was only the answer that did not come.
    assert_eq!(phone.requests(), [Download(uri.clone()), Upload(uri.clone())]);
    assert_eq!(phone.used(), SIZES[0] as u64);
}

#[test]
fn a_server_that_is_still_at_it_is_waited_for() {
    let mut phone = Phone::new();
    let file = phone.sends_file(SIZES[0]);
    phone.server.cut_off_uploads(true);
    assert_eq!(phone.try_upload(&file, true).unwrap_err().kind, ErrorKind::Network);
    let Some(Upload(uri)) = phone.requests().pop() else {
        panic!("no upload");
    };
    let look = || Download(uri.clone());
    let error = phone.try_upload(&file, true).unwrap_err();
    assert_eq!((error.kind, &*error.code), (ErrorKind::Unavailable, M_NOT_YET_UPLOADED));
    assert_eq!(phone.requests(), [look(), Upload(uri.clone()), look()]);

    // It is there by the time that this one has gone.
    phone.server.stop_files_after(Some(1));
    let mut upload = phone.begin_upload(&file, true);
    phone.server.cut_off_uploads(false);
    phone.server.stop_files_after(None);
    phone.settle();
    let says = upload.now().unwrap().unwrap();
    assert_eq!(phone.opened(&says["file"]), bytes(SIZES[0]));
    assert_eq!(parse(&says["file"]["url"]), uri);
    assert_eq!(phone.requests(), [look(), Upload(uri.clone()), look()]);
}

/// The server keeps a file for a day unless it hears of a message that shows
/// it.
#[test]
fn a_file_that_has_waited_for_long_goes_anew() {
    let mut phone = Phone::new();
    let file = phone.sends_file(SIZES[0]);
    let first = phone.uploads(&file, true);
    let nearly = 23 * HOUR - SECOND;
    phone.wait(nearly);
    assert_eq!(phone.uploads(&file, true), first);
    phone.requests();

    // The message would have to be out and heard of within an hour.
    phone.wait(SECOND);
    let second = phone.uploads(&file, true);
    let [old, new] = [&first["file"], &second["file"]].map(|file| parse(&file["url"]));
    assert_ne!(old, new);
    assert_eq!(phone.opened(&second["file"]), bytes(SIZES[0]));
    let requests = phone.requests();
    let [Reserve, Declare(declared), Upload(uploaded), Release(_)] = &requests[..] else {
        panic!("{requests:?}");
    };
    assert_eq!((&declared.uri, uploaded), (&new, &new));
    assert_eq!((phone.server.file_at(&old), phone.used()), (None, SIZES[0] as u64));
    // The same key never encrypts something at two places.
    assert_ne!(key(&first["file"]), key(&second["file"]));
    assert_ne!(start(&first["file"]), start(&second["file"]));
}

/// Operators can say for how long a server waits.
#[test]
fn where_the_server_waits_for_less_so_does_the_phone() {
    let mut phone = Phone::new();
    let file = phone.sends_file(SIZES[0]);
    phone.server.set_files_wait(HOUR);
    let first = phone.uploads(&file, true);
    phone.wait(HOUR / 2 - SECOND);
    assert_eq!(phone.uploads(&file, true), first);
    phone.wait(SECOND);
    let second = phone.uploads(&file, true);
    assert_ne!(second, first);
    assert_eq!(phone.opened(&second["file"]), bytes(SIZES[0]));

    // The time is over while a file is on its way: it goes once more.
    let file = phone.sends_file(SIZES[0]);
    phone.server.set_files_wait(100 * SECOND);
    phone.server.stop_files_after(Some(1));
    let mut upload = phone.begin_upload(&file, true);
    phone.wait(50 * SECOND);
    phone.server.stop_files_after(Some(2));
    phone.wait(50 * SECOND);
    assert!(upload.now().is_none());
    phone.requests();
    phone.server.stop_files_after(None);
    phone.settle();
    let says = upload.now().unwrap().unwrap();
    assert_eq!(phone.opened(&says["file"]), bytes(SIZES[0]));
    let requests = phone.requests();
    assert!(
        matches!(&requests[..], [Reserve, Declare(_), Upload(_)]),
        "{requests:?}"
    );

    // Where that does not help either it is for later.
    phone.server.set_files_wait(Duration::ZERO);
    let file = phone.sends_file(1);
    let error = phone.try_upload(&file, true).unwrap_err();
    assert_eq!((error.kind, &*error.code), (ErrorKind::Network, TIMEOUT));
    assert_eq!(phone.requests().len(), 2 * 3);
}

/// A file can be there so late that nobody would send it any more. But where
/// that is because the network is slow, another upload takes as long.
#[test]
fn what_took_long_can_go_for_a_while() {
    let mut phone = Phone::new();
    let file = phone.sends_file(SIZES[0]);
    phone.server.set_files_wait(100 * SECOND);
    phone.server.stop_files_after(Some(1));
    let mut upload = phone.begin_upload(&file, true);
    phone.wait(40 * SECOND);
    phone.server.stop_files_after(Some(2));
    phone.wait(40 * SECOND);
    phone.server.stop_files_after(None);
    phone.settle();
    let says = upload.now().unwrap().unwrap();
    // For half of the time that the server still waits.
    let instant = Duration::from_millis(1);
    phone.wait(10 * SECOND - instant);
    assert_eq!(phone.uploaded(&file, true), Ok(Some(says)));
    phone.wait(instant);
    assert_eq!(phone.uploaded(&file, true), Ok(None));
}

/// The server may have the message, with nobody knowing it here.
#[test]
fn a_file_that_a_message_may_show_stays_for_as_long_as_it_can() {
    let mut phone = Phone::new();
    let image = phone.sends_image();
    let first = phone.uploads(&image, true);
    let mut message = phone.record(&image, first.clone());
    message.content["org.usir.number"] = 8.into();
    phone.commit(Mutation::PutMessage(message.clone()));
    phone.requests();

    phone.wait(24 * HOUR - SECOND);
    assert_eq!(phone.uploads(&image, true), message.content);
    assert_eq!(phone.requests(), []);
    phone.wait(SECOND);
    let second = phone.uploads(&image, true);
    assert_eq!(second["org.usir.number"], 8);
    for ((new, old), size) in files(&second).into_iter().zip(files(&first)).zip(SIZES) {
        assert_ne!(new["url"], old["url"]);
        assert_eq!(phone.opened(new), bytes(size));
    }

    // Also when it has to go another way: it is not the phone that deletes
    // what others may see.
    message.content = second.clone();
    phone.commit(Mutation::PutMessage(message));
    phone.requests();
    let open = phone.uploads(&image, false);
    let requests = phone.requests();
    assert_eq!(requests.len(), 2 * 3);
    assert!(!requests.iter().any(|request| matches!(request, Release(_))));
    for (now, before) in [&open["url"], &open["info"]["thumbnail_url"]]
        .into_iter()
        .zip(files(&second))
    {
        assert!(requests.contains(&Upload(parse(now))));
        assert!(phone.at(&before["url"]).is_some());
    }
}

/// A channel can become an encrypted one while a message waits.
#[test]
fn another_way_to_send_it_takes_another_upload() {
    let mut phone = Phone::new();
    let image = phone.sends_image();
    let open = phone.uploads(&image, false);
    let encrypted = phone.uploads(&image, true);
    assert!(encrypted.get("url").is_none() && encrypted["info"].get("thumbnail_url").is_none());
    for (file, size) in files(&encrypted).into_iter().zip(SIZES) {
        assert_eq!(phone.opened(file), bytes(size));
    }
    // What everybody could read is not there any more.
    assert_eq!(
        [&open["url"], &open["info"]["thumbnail_url"]].map(|uri| phone.at(uri)),
        [None, None]
    );
    assert_eq!(phone.used(), SIZES.iter().sum::<usize>() as u64);

    // Also when the message says already how it was to go.
    phone.commit(Mutation::PutMessage(phone.record(&image, encrypted)));
    let open = phone.uploads(&image, false);
    assert!(open.get("file").is_none() && open["info"].get("thumbnail_file").is_none());
    assert_eq!(phone.at(&open["url"]).unwrap().1, bytes(SIZES[0]));
}

#[test]
fn what_the_server_refuses_does_not_go() {
    let mut phone = Phone::new();
    let file = phone.sends_file(1001);
    phone.modules.set_file_limits(1000, 1000);
    for _ in 0..2 {
        let error = phone.try_upload(&file, true).unwrap_err();
        assert_eq!(
            (error.kind, &*error.code),
            (ErrorKind::Forbidden, USIR_MEDIA_QUOTA_EXCEEDED)
        );
        assert_eq!(phone.state(&file), None);
    }
    // It has one address, for which it asks again each time.
    let requests = phone.requests();
    assert!(matches!(&requests[..], [Reserve, Declare(first), Declare(second)] if first == second));

    phone.modules.set_file_limits(1001, 1001);
    let says = phone.uploads(&file, true);
    assert_eq!(phone.opened(&says["file"]), bytes(1001));

    // Not even at another address.
    let error = UsirError::new(ErrorKind::Forbidden, "M_FORBIDDEN", "no");
    let other = phone.sends_file(1);
    phone.modules.set_file_limits(2000, 2000);
    phone.server.refuse_uploads([error.clone()]);
    phone.requests();
    assert_eq!(phone.try_upload(&other, true).unwrap_err(), error);
    let requests = phone.requests();
    assert!(
        matches!(&requests[..], [Reserve, Declare(_), Upload(_)]),
        "{requests:?}"
    );
}

/// One that was there when the phone asked for it, but is not any more when
/// the file comes.
#[test]
fn a_lost_address_is_replaced_once() {
    let mut phone = Phone::new();
    let file = phone.sends_file(1000);
    // The server knows of the file, but not the phone that it does.
    phone.modules.lose_answer_after(1);
    phone.try_upload(&file, true).unwrap_err();
    phone.wait(25 * HOUR);
    let says = phone.uploads(&file, true);
    assert_eq!(phone.opened(&says["file"]), bytes(1000));
    let requests = phone.requests();
    let [
        Reserve,
        Declare(old),
        Declare(tried),
        Reserve,
        Declare(new),
        Upload(uri),
    ] = &requests[..]
    else {
        panic!("{requests:?}");
    };
    assert_eq!((old, &new.uri), (tried, uri));
    assert_ne!(old.uri, new.uri);

    // Or it says so when the phone asks whether the file is there.
    let file = phone.sends_file(1000);
    phone.server.stop_files_after(Some(0));
    drop(phone.begin_upload(&file, true));
    phone.server.stop_files_after(None);
    let Some(Upload(uri)) = phone.requests().pop() else {
        panic!("no upload");
    };
    phone.server.lose_file(&uri);
    let says = phone.uploads(&file, true);
    assert_eq!(phone.opened(&says["file"]), bytes(1000));
    let requests = phone.requests();
    assert!(
        matches!(&requests[..], [Download(old), Reserve, Declare(_), Upload(_), Release(_)] if *old == uri),
        "{requests:?}"
    );

    for kind in [ErrorKind::NotFound, ErrorKind::InvalidInput] {
        let error = UsirError::new(kind, "M_UNKNOWN", "not there");
        for refused in [1, 2] {
            let file = phone.sends_file(1000);
            phone.server.refuse_uploads(vec![error.clone(); refused]);
            let answer = phone.try_upload(&file, true);
            let requests = phone.requests();
            let [
                Reserve,
                Declare(first),
                Upload(_),
                Reserve,
                Declare(second),
                Upload(uri),
                Release(_),
            ] = &requests[..]
            else {
                panic!("{requests:?}");
            };
            assert_eq!(second.uri, *uri);
            assert_ne!(first.uri, second.uri);
            match refused {
                1 => assert_eq!(phone.opened(&answer.unwrap()["file"]), bytes(1000)),
                // It is not the address.
                _ => assert_eq!(answer.unwrap_err(), error),
            }
        }
    }
}

#[test]
fn only_so_many_go_at_a_time() {
    let mut phone = Phone::new();
    phone.server.stop_files_after(Some(0));
    let images: Vec<_> = (0..3).map(|_| phone.sends_image()).collect();
    let others: Vec<_> = (0..3).map(|_| phone.sends_file(1000)).collect();
    let messages: Vec<_> = images.iter().chain(&others).cloned().collect();
    let mut uploads: Vec<_> = messages
        .iter()
        .map(|message| phone.begin_upload(message, true))
        .collect();
    let going = |phone: &Phone| {
        let requests = phone.server.file_requests();
        requests.iter().filter(|request| matches!(request, Upload(_))).count()
    };
    // Four of what somebody looks at, and two others.
    assert_eq!(going(&phone), 4 + 2);
    assert!(uploads.iter_mut().all(|upload| upload.now().is_none()));
    assert!(
        messages
            .iter()
            .all(|message| phone.state(message) == Some(State::Leaving))
    );

    // Whoever stops makes room.
    uploads.pop();
    let first = uploads.remove(0);
    drop(first);
    phone.settle();
    assert_eq!(going(&phone), 6 + 2);
    phone.server.stop_files_after(None);
    phone.settle();
    assert!(
        uploads
            .iter_mut()
            .all(|upload| upload.now().is_some_and(|says| says.is_ok()))
    );
    assert!(messages.iter().all(|message| phone.state(message).is_none()));
}

#[test]
fn one_that_does_not_go_on_is_given_up() {
    let mut phone = Phone::new();
    let file = phone.sends_file(SIZES[0]);
    let moment = Duration::from_millis(1);
    phone.server.stop_files_after(Some(1));
    let mut upload = phone.begin_upload(&file, true);
    phone.wait(40 * SECOND);
    // With each piece the time begins anew.
    phone.server.stop_files_after(Some(2));
    phone.wait(60 * SECOND - moment);
    assert!(upload.now().is_none());
    phone.wait(moment);
    let error = upload.now().unwrap().unwrap_err();
    assert_eq!((error.kind, &*error.code), (ErrorKind::Network, TIMEOUT));
    assert_eq!(phone.state(&file), None);

    // The end may still be on its way after the phone has let go of it, and
    // the longer that is the longer it takes.
    let large = phone.sends_file(3_000_000);
    for (file, pieces, seconds) in [(file, 3, 32), (large, 46, 180)] {
        phone.server.stop_files_after(Some(pieces));
        let mut upload = phone.begin_upload(&file, true);
        phone.wait(seconds * SECOND - moment);
        assert!(upload.now().is_none());
        phone.wait(moment);
        assert_eq!(upload.now().unwrap().unwrap_err().code, TIMEOUT);
    }
}

/// What is on its way over the last one may never get there, and nothing says
/// so.
#[test]
fn another_network_lets_an_upload_begin_anew() {
    let mut phone = Phone::new();
    let file = phone.sends_file(SIZES[0]);
    for pieces in [1, 3] {
        for network in [NetworkState::Cellular, NetworkState::Offline, NetworkState::Wifi] {
            phone.server.stop_files_after(Some(pieces));
            let mut upload = phone.begin_upload(&file, true);
            phone.wait(SECOND);
            assert!(upload.now().is_none());
            phone.network.set(network);
            phone.settle();
            let error = upload.now().unwrap().unwrap_err();
            assert_eq!((error.kind, &*error.code), (ErrorKind::Network, NETWORK), "{network:?}");
        }
    }
    phone.server.stop_files_after(None);
    let mut upload = phone.begin_upload(&file, true);
    assert!(upload.now().unwrap().is_ok());
}

#[test]
fn the_page_sees_a_file_leave() {
    let mut phone = Phone::new();
    let file = phone.sends_file(SIZES[0]);
    let mut news = phone.media.news(&phone.chat);
    all(&mut news);
    phone.server.stop_files_after(Some(0));
    let mut upload = phone.begin_upload(&file, true);
    assert_eq!(phone.state(&file), Some(State::Leaving));
    assert_eq!(all(&mut news), std::slice::from_ref(&file));
    let mut progress = phone.media.progress(&phone.chat, &file);
    assert_eq!(all(&mut progress), [gone(0, SIZES[0])]);
    for pieces in [1, 2] {
        phone.server.stop_files_after(Some(pieces));
        phone.wait(SECOND);
        assert_eq!(all(&mut progress), [gone(pieces as u64 * PIECE, SIZES[0])]);
    }
    assert_eq!(all(&mut news), []);
    phone.server.stop_files_after(None);
    phone.settle();
    assert!(upload.now().is_some());
    assert_eq!(phone.state(&file), None);
    assert_eq!(all(&mut news), [file]);
    phone.wait(SECOND);
    assert_eq!(all(&mut progress), [gone(SIZES[0] as u64, SIZES[0])]);
    phone.wait(SECOND);
    assert_eq!(progress.next().now_or_never(), Some(None));

    // Of an image it is the image itself, also when its small version is
    // there already.
    let image = phone.sends_image();
    phone.requests();
    phone.server.stop_files_after(Some(2));
    let _upload = phone.begin_upload(&image, true);
    let requests = phone.requests();
    let is_there = |request: &&FileRequest| matches!(request, Upload(uri) if phone.server.file_at(uri).is_some());
    assert_eq!(requests.iter().filter(is_there).count(), 1);
    assert_eq!(phone.state(&image), Some(State::Leaving));
    let mut progress = phone.media.progress(&phone.chat, &image);
    assert_eq!(all(&mut progress), [gone(2 * PIECE, SIZES[0])]);
}
