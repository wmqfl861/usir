// SPDX-License-Identifier: AGPL-3.0-only

//! What the user sends: how it gets into the archive, and what the message
//! says about it.

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use usir_media::picture::{Kind, Picture};
use usir_media::{NewFile, TakenIn, codes, here};
use usir_types::archive::{FileOwner, FileRecord, FileRole, Mutation, codes as archive_codes};
use usir_types::error::codes::{INTERNAL, INVALID_INPUT};
use usir_types::{Archive, ErrorKind, MessageId, Result, UsirError};

use crate::images::{bare, is_bare, noise, photo};
use crate::phone::{Phone, bytes, now};
use crate::pixels::png;

impl Phone {
    /// The user has chosen a file with these bytes.
    fn try_take_in(&mut self, file: &[u8], what: NewFile) -> Result<TakenIn> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chosen");
        std::fs::write(&path, file).unwrap();
        // Files are read on a thread of their own.
        let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _inside = threads.enter();
        let taken_in = self.pool.run_until(self.media.take_in(&path, what));
        // It is the app's, which deletes it.
        assert_eq!(std::fs::read(&path).unwrap(), file);
        taken_in
    }

    /// Commits the message that shows what was taken in.
    fn commits(&mut self, taken_in: &TakenIn) -> MessageId {
        let id = self.has(taken_in);
        self.commit_all(taken_in.to_upload());
        id
    }

    /// The same, but nothing of it is to go to the server: somebody else has
    /// sent it.
    fn has(&mut self, taken_in: &TakenIn) -> MessageId {
        let id = self.next();
        let message = self.record(&id, taken_in.content.clone());
        let mut mutations = vec![Mutation::InsertMessage(message)];
        mutations.extend(taken_in.belong_to(&self.chat, &id));
        self.commit_all(mutations);
        id
    }

    /// Somebody else has sent a file with these bytes, and it is here.
    fn has_file(&mut self, file: &[u8]) -> MessageId {
        let taken_in = self.try_take_in(file, other("file")).unwrap();
        self.has(&taken_in)
    }

    fn file_of(&self, message: &MessageId) -> Option<FileRecord> {
        now(here::file(&*self.archive, &self.chat, message)).unwrap()
    }

    /// The user sends on what `message` has.
    fn try_take_again(&mut self, message: &MessageId, what: NewFile) -> Result<TakenIn> {
        let file = self.file_of(message).unwrap();
        let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _inside = threads.enter();
        self.pool.run_until(self.media.take_again(&file, what))
    }

    /// Takes a file in for a message: what that says then, and which files
    /// it has, its own one first.
    fn takes_in(&mut self, file: &[u8], what: NewFile) -> (Value, Vec<(FileRole, Vec<u8>)>) {
        let taken_in = self.try_take_in(file, what).unwrap();
        self.shows(&taken_in)
    }

    fn shows(&mut self, taken_in: &TakenIn) -> (Value, Vec<(FileRole, Vec<u8>)>) {
        assert_eq!(self.left_over(), taken_in.to_upload().len());
        let message = self.commits(taken_in);
        assert_eq!(self.left_over(), 0);
        let mut files = vec![self.kept(&message).unwrap()];
        if files.len() < taken_in.to_upload().len() {
            let small = self.small(&message).now().unwrap().unwrap();
            files.push((FileRole::Small, small));
        }
        (taken_in.content.clone(), files)
    }
}

fn an_image(original: bool, name: Option<&str>) -> NewFile {
    let name = name.map(str::to_owned);
    NewFile::Image { original, name }
}

fn other(name: &str) -> NewFile {
    NewFile::Other { name: name.to_owned() }
}

/// What a message says about a file with these bytes.
fn info(media_type: &str, file: &[u8]) -> Value {
    let sha256 = STANDARD_NO_PAD.encode(Sha256::digest(file));
    json!({ "mimetype": media_type, "size": file.len(), "org.usir.sha256": sha256 })
}

/// The same for a picture of so many pixels.
fn info_of_picture(media_type: &str, file: &[u8], [width, height]: [u32; 2]) -> Value {
    let mut info = info(media_type, file);
    (info["w"], info["h"]) = (width.into(), height.into());
    info
}

#[test]
fn a_photo_goes_into_the_archive_as_it_is_sent() {
    let mut phone = Phone::new();
    let photo = photo(2000, 1500, 95);
    let (content, files) = phone.takes_in(&photo, an_image(false, Some("Lake.JPEG")));
    let [(FileRole::Picture, large), (FileRole::Small, small)] = &files[..] else {
        panic!("an image and its small version");
    };
    assert!(large.len() < photo.len() / 3);
    assert!(is_bare(large) && is_bare(small));
    let mut expected = info_of_picture("image/jpeg", large, [1200, 1600]);
    expected["thumbnail_info"] = info_of_picture("image/jpeg", small, [600, 800]);
    assert_eq!(
        content,
        json!({ "msgtype": "m.image", "body": "Lake.JPEG", "info": expected })
    );

    // The original has another size, and also goes without what it tells.
    let (content, files) = phone.takes_in(&photo, an_image(true, Some("Lake.JPEG")));
    assert_eq!(files[0], (FileRole::Picture, bare(&photo)));
    assert!(photo.windows(6).any(|part| part == b"SECRET") && !files[0].1.windows(6).any(|part| part == b"SECRET"));
    let mut expected = info_of_picture("image/jpeg", &files[0].1, [1500, 2000]);
    expected["thumbnail_info"] = info_of_picture("image/jpeg", &files[1].1, [600, 800]);
    assert_eq!(content["info"], expected);
}

#[test]
fn an_image_is_called_what_it_is() {
    let mut phone = Phone::new();
    // Too many colors for a PNG file.
    let drawn = png(400, 1, &noise(400 * 300));
    for (original, name, expected) in [
        (false, Some("a.b.PNG"), "a.b.jpg"),
        (true, Some("a.b.PNG"), "a.b.PNG"),
        // As the app has made it of something else.
        (true, Some("a.HEIC"), "a.png"),
        (false, None, "image.jpg"),
        (true, None, "image.png"),
        (false, Some("雪山"), "雪山.jpg"),
    ] {
        let (content, files) = phone.takes_in(&drawn, an_image(original, name));
        let kind = Picture::of(&files[0].1).unwrap().kind;
        assert_eq!(kind, if original { Kind::Png } else { Kind::Jpeg });
        assert_eq!(content["body"], expected);
        // It is small enough for a preview.
        let media_type = if original { "image/png" } else { "image/jpeg" };
        assert_eq!(content["info"], info_of_picture(media_type, &files[0].1, [400, 300]));
        assert_eq!(files.len(), 1);
    }
}

#[test]
fn an_image_that_no_phone_shows_goes_as_a_file() {
    let mut phone = Phone::new();
    let mut huge = photo(400, 300, 80);
    let size = huge.windows(4).position(|part| part == [1, 44, 1, 144]).unwrap();
    huge[size..size + 4].fill(0xc0);
    let (content, files) = phone.takes_in(&huge, an_image(false, Some("map.jpg")));
    assert_eq!(files, [(FileRole::Document, bare(&huge))]);
    let expected = json!({ "msgtype": "m.file", "body": "map.jpg", "info": info("image/jpeg", &files[0].1) });
    assert_eq!(content, expected);
}

#[test]
fn a_voice_message_says_how_loud_it_is() {
    let mut phone = Phone::new();
    let (voice, duration_ms) = (bytes(9_000), 2_345);
    let waveform = vec![0, 50, 100];
    let (content, files) = phone.takes_in(&voice, NewFile::Voice { duration_ms, waveform });
    let mut info = info("audio/mp4", &voice);
    info["duration"] = 2_345.into();
    let expected = json!({
        "msgtype": "m.audio",
        "body": "voice.m4a",
        "info": info,
        "org.matrix.msc1767.audio": { "duration": 2_345, "waveform": [0, 512, 1024] },
        "org.matrix.msc3245.voice": {},
    });
    assert_eq!((content, files), (expected, vec![(FileRole::Voice, voice)]));
}

#[test]
fn any_other_file_stays_as_it_is() {
    let mut phone = Phone::new();
    // More than is read at a time, and what is no picture any more otherwise.
    for (file, name, media_type) in [
        (bytes(600_000), "报告.PDF", "application/pdf"),
        (photo(400, 300, 80), "photo.jpg", "image/jpeg"),
        (b"<script>".to_vec(), "page.html", "application/octet-stream"),
        (vec![0], "", "application/octet-stream"),
    ] {
        let (content, files) = phone.takes_in(&file, other(name));
        let expected = json!({ "msgtype": "m.file", "body": name, "info": info(media_type, &file) });
        assert_eq!((content, files), (expected, vec![(FileRole::Document, file)]));
    }
}

#[test]
fn what_cannot_be_sent_leaves_nothing() {
    let mut phone = Phone::new();
    let voice = || NewFile::Voice {
        duration_ms: 1,
        waveform: vec![],
    };
    let refused = |error: UsirError| (error.kind, error.code);
    for what in [an_image(false, None), an_image(true, None), other("a.pdf"), voice()] {
        let empty = phone.try_take_in(b"", what).err().unwrap();
        assert_eq!(refused(empty), (ErrorKind::InvalidInput, codes::EMPTY.to_owned()));
    }
    for original in [false, true] {
        let error = phone.try_take_in(b"%PDF-1.7", an_image(original, None)).err().unwrap();
        assert_eq!(refused(error), (ErrorKind::InvalidInput, INVALID_INPUT.to_owned()));
    }
    phone.archive.fill_up();
    for what in [an_image(true, None), other("a.pdf"), voice()] {
        let error = phone.try_take_in(&photo(400, 300, 80), what).err().unwrap();
        assert_eq!(error.code, archive_codes::STORAGE_FULL);
    }
    phone.archive.make_room();
    assert_eq!(phone.left_over(), 0);

    // The path stays out of the error.
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _inside = threads.enter();
    let gone = tempfile::tempdir().unwrap().path().join("private.pdf");
    let error = phone.pool.run_until(phone.media.take_in(&gone, other("a.pdf")));
    let error = error.err().unwrap();
    assert_eq!(error.code, INTERNAL);
    assert!(!error.to_string().contains("private"));
}

/// Whoever sends on what they have got sends what they would if they had
/// chosen the file on the phone, and the message keeps its own.
#[test]
fn what_a_message_has_goes_on_with_another_one() {
    let mut phone = Phone::new();
    // More than is read at a time. The photo still tells where it was taken.
    let (photo, notes) = (photo(2000, 1500, 95), bytes(600_000));
    let [his_photo, his_notes] = [&photo, &notes].map(|file| phone.has_file(file));
    let lake = || an_image(true, Some("Lake.JPEG"));
    let voice = || NewFile::Voice {
        duration_ms: 1_500,
        waveform: vec![1, 2, 3],
    };
    for (message, file, what, expected) in [
        (&his_photo, &photo, lake(), lake()),
        (&his_photo, &photo, other("Lake.JPEG"), lake()),
        // Nothing says that this is a picture.
        (&his_photo, &photo, other("Lake"), other("Lake")),
        // Nor is everything one that says so.
        (&his_notes, &notes, an_image(true, Some("a.png")), other("a.png")),
        (&his_notes, &notes, an_image(true, None), other("")),
        (&his_notes, &notes, other("a.png"), other("a.png")),
        (&his_notes, &notes, other("a.pdf"), other("a.pdf")),
        (&his_notes, &notes, voice(), voice()),
    ] {
        let expected = phone.takes_in(file, expected);
        let taken_in = phone.try_take_again(message, what).unwrap();
        assert!(phone.shows(&taken_in) == expected, "{}", expected.0);
        assert!(phone.kept(message) == Some((FileRole::Document, file.clone())));
    }
}

#[test]
fn what_cannot_be_read_does_not_go_on() {
    let mut phone = Phone::new();
    for what in [an_image(true, None), other("a.jpg"), other("a.pdf")] {
        let message = phone.has_file(&photo(400, 300, 80));
        phone.archive.damage_file(&phone.file_of(&message).unwrap().id);
        let error = phone.try_take_again(&message, what).err().unwrap();
        assert_eq!(error.code, archive_codes::FILE_DAMAGED);
        // It can come once more, from wherever it came.
        assert!(phone.file_of(&message).is_none());
    }

    // There is nothing in it.
    let mut empty = now(phone.archive.create_file(None)).unwrap();
    now(empty.finish()).unwrap();
    let message = phone.hears(json!({ "msgtype": "m.file", "body": "a" }));
    let owner = FileOwner::Message {
        conversation: phone.chat.clone(),
        id: message.clone(),
        role: FileRole::Document,
    };
    let id = empty.id().clone();
    phone.commit(Mutation::PutFile { id, owner });
    for what in [an_image(true, None), other("a.pdf")] {
        let error = phone.try_take_again(&message, what).err().unwrap();
        assert_eq!(error.code, codes::EMPTY);
    }
    assert_eq!(phone.left_over(), 0);
}

/// Whoever makes room on the phone does not lose what nobody else has yet.
#[test]
fn a_file_that_is_still_to_go_out_is_not_cleared() {
    let mut phone = Phone::new();
    let taken_in = phone.try_take_in(b"abc", other("a.pdf")).unwrap();
    let message = phone.commits(&taken_in);
    let clear = Mutation::ClearFiles {
        conversation: phone.chat.clone(),
        role: FileRole::Document,
    };
    phone.commit(clear.clone());
    let says = phone.uploads(&message, true);
    phone.commit(clear.clone());
    assert_eq!(phone.kept(&message), Some((FileRole::Document, b"abc".to_vec())));
    phone.has_sent(&message, says);
    phone.commit(clear);
    assert_eq!(phone.kept(&message), None);
}

#[test]
fn what_nobody_sends_after_all_goes() {
    let mut phone = Phone::new();
    let taken_in = phone.try_take_in(&photo(1000, 750, 95), an_image(false, None)).unwrap();
    assert_eq!(phone.left_over(), 2);
    phone.commit_all(taken_in.throw_away());
    assert_eq!(phone.left_over(), 0);
}

/// All of the way: what one phone takes in another one shows.
#[test]
fn whoever_gets_the_message_sees_what_was_taken_in() {
    let mut phone = Phone::new();
    let photo = photo(1000, 750, 95);
    let taken_in = phone.try_take_in(&photo, an_image(false, None)).unwrap();
    let sent = phone.commits(&taken_in);
    for is_encrypted in [false, true] {
        let says = phone.uploads(&sent, is_encrypted);
        let got = phone.hears(says);
        phone.settle();
        let small = |phone: &mut Phone, message| phone.small(message).now().unwrap().unwrap();
        assert_eq!(small(&mut phone, &got), small(&mut phone, &sent));
        phone.fetch(&got);
        assert_eq!(phone.kept(&got), phone.kept(&sent));
    }
}
