// SPDX-License-Identifier: AGPL-3.0-only

//! Messages with files. Those have to be on the server before the message
//! goes, and what the user writes meanwhile does not wait for that.

use std::fs;
use std::pin::pin;

use futures::future::join;
use usir_media::content::{file_of, small_of};
use usir_media::{NewFile, State, TakenIn};
use usir_testkit::matrix::FileRequest::{self, Declare, Release, Upload};
use usir_types::archive::{ArchiveChange, FileOwner, FileRole};
use usir_types::clock::timeout;
use usir_types::error::codes::NOT_FOUND;
use usir_types::error_codes::{USIR_MEDIA_CLAIM_EXPIRED, USIR_MEDIA_NOT_ALLOWED, USIR_MEDIA_QUOTA_EXCEEDED};
use usir_types::media::{InCommunity, MediaUse};

use super::super::super::stamp::said;
use super::*;
use crate::SystemClock;

/// How large files are that go to the server in one piece, and in several
/// ([`FakeMatrix::stop_files_after`]).
const SMALL: usize = 1000;
const LARGE: usize = 200_000;

/// So many bytes, of which no two pieces are the same.
pub(super) fn bytes(length: usize) -> Vec<u8> {
    (0..length).map(|number| (number * number % 251) as u8).collect()
}

/// An image that is just too large to stand in a list as it is. One that
/// `is_large` goes to the server in several pieces.
fn image(is_large: bool) -> Vec<u8> {
    let (width, height) = (801, 289);
    let shade = |pixel: u32| match is_large {
        // Nothing that could be packed.
        true => (pixel.wrapping_mul(pixel).wrapping_mul(0x9E37_79B9) >> 17) as u8,
        false => (pixel / width + pixel % width) as u8,
    };
    let pixels: Vec<u8> = (0..width * height).map(shade).collect();
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    file
}

fn network() -> UsirError {
    UsirError::network("no way there")
}

impl Community {
    /// The server lets every file go on only so far that the small ones are
    /// there, or lets all of them go on.
    fn holds_large_files(&self, holds: bool) {
        self.server.stop_files_after(holds.then_some(2));
    }

    /// What somebody has asked the server for since the last time.
    fn requests(&self) -> Vec<FileRequest> {
        let all = self.server.file_requests();
        let seen = self.seen.swap(all.len() as u64, Ordering::SeqCst);
        all[usize::try_from(seen).unwrap()..].to_vec()
    }

    /// How many bytes the server keeps for the account of `phone`.
    pub(super) async fn used(&self, phone: &Phone) -> u64 {
        let token = phone.matrix.session().unwrap().access_token;
        let server = self.network.api(Some(&token));
        server.media_usage(None).await.unwrap().account.used
    }
}

impl Phone {
    pub(super) async fn takes_in(&self, what: NewFile, file: &[u8]) -> TakenIn {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chosen");
        fs::write(&path, file).unwrap();
        self.media.take_in(&path, what).await.unwrap()
    }

    /// The user sends what the phone has taken in, a second after the last
    /// message.
    async fn sends_files(&self, taken: TakenIn) -> MessageId {
        self.clock.advance(SECOND);
        let chat = self.conversation();
        let files = |id: &MessageId| [taken.belong_to(&chat, id), taken.to_upload()].concat();
        let sent = self.channels.send_with(&self.room, taken.content.clone(), files);
        sent.await.unwrap()
    }

    /// The user sends a file with this name, and so many bytes.
    pub(super) async fn sends_file(&self, name: &str, size: usize) -> MessageId {
        let name = name.to_owned();
        let taken = self.takes_in(NewFile::Other { name }, &bytes(size)).await;
        self.sends_files(taken).await
    }

    /// The user sends an image, that is `large` or not.
    async fn sends_image(&self, body: &str, large: bool) -> MessageId {
        let (original, name) = (true, None);
        let what = NewFile::Image { original, name };
        let mut taken = self.takes_in(what, &image(large)).await;
        taken.content["body"] = body.into();
        self.sends_files(taken).await
    }

    /// The user speaks for so many bytes.
    async fn speaks(&self, body: &str, size: usize) -> MessageId {
        let what = NewFile::Voice {
            duration_ms: 3000,
            waveform: vec![100, 50],
        };
        let mut taken = self.takes_in(what, &bytes(size)).await;
        taken.content["body"] = body.into();
        self.sends_files(taken).await
    }

    /// What the file of `message` is when the user opens it.
    pub(super) async fn opens_file(&self, message: &MessageId) -> Vec<u8> {
        let chat = self.conversation();
        let mut news = self.media.news(&chat);
        self.media.fetch(&chat, message).await.unwrap();
        let record = self.message(message).await;
        // An image is unpacked meanwhile, on a thread.
        let mut comes = pin!(async {
            while self.media.state(&record) == Some(State::Coming) {
                news.next().await;
            }
        });
        let bringing = pin!(self.media.clone().run());
        let ends = timeout(&SystemClock, Duration::from_secs(60), select(bringing, &mut comes)).await;
        assert!(ends.is_ok(), "the file still comes");
        let files = self
            .archive
            .files_of(&chat, std::slice::from_ref(message))
            .await
            .unwrap();
        let is_own = |owner: &FileOwner| {
            let small = FileRole::Small;
            matches!(owner, FileOwner::Message { role, .. } if *role != small)
        };
        let file = files.iter().find(|file| is_own(&file.owner)).expect("the file is here");
        let reader = self.archive.open_file(&file.id).await.unwrap();
        let size = usize::try_from(reader.size()).unwrap();
        reader.read_at(0, size).await.unwrap()
    }

    /// Whether the server keeps the files that `message` shows for good. It
    /// has heard everything by now that this phone has to say about files.
    pub(super) async fn has_its_files_kept(&self, community: &Community, message: &MessageId) -> bool {
        self.media.settle_all().await.unwrap();
        community.clock.advance(DAY * 3);
        let content = self.message(message).await.content;
        let own = file_of(&content).expect("it says where its file is");
        let all = [Some(own), small_of(&content)].into_iter().flatten();
        all.into_iter()
            .all(|file| community.server.file_at(&file.uri).is_some())
    }
}

#[tokio::test]
async fn a_file_goes_before_its_message() {
    for encrypted in [false, true] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let id = alice.sends_file("plan.pdf", LARGE).await;
        let picture = alice.sends_image("image.png", false).await;
        assert_eq!(alice.shows().await, ["plan.pdf (sending)", "image.png (sending)"]);
        assert_eq!(community.requests(), [], "what the user chose is safe first");

        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.shows().await, ["plan.pdf", "image.png"]);
        let requests = community.requests();
        let used_for = requests.iter().filter_map(|request| match request {
            Declare(declaration) => Some(declaration.used_for.clone()),
            _ => None,
        });
        let community_id = usir_types::CommunityRef {
            server_name: SERVER.to_owned(),
            space_id: community.space.clone(),
        };
        let used_for: Vec<_> = used_for.collect();
        let for_messages = MediaUse::Community(community_id, InCommunity::Channel("general".to_owned()));
        assert_eq!(used_for, vec![for_messages; 3], "the image has a small version");

        // The others get what the user has chosen.
        bob.sync().await;
        let there = bob.messages().await;
        let there = &there[there.len() - 2..];
        for (id, there) in [&id, &picture].into_iter().zip(there) {
            let here = alice.message(id).await;
            assert_eq!(said(there), said(&here));
            assert_eq!(there.event_id, here.event_id);
            assert_eq!(there.content[NUMBER].is_object(), encrypted);
            assert_eq!(there.content.get("url").is_some(), !encrypted);
            assert_eq!(there.content.get("file").is_some(), encrypted);
            assert!(alice.has_its_files_kept(&community, id).await);
        }
        assert_eq!(bob.opens_file(&there[0].id).await, bytes(LARGE));
        assert_eq!(bob.opens_file(&there[1].id).await, alice.opens_file(&picture).await);
        assert_eq!(alice.archive.noted_files("media").await.unwrap(), []);
    }
}

#[tokio::test]
async fn what_is_written_meanwhile_does_not_wait_for_a_file() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.holds_large_files(true);
    let plan = alice.sends_file("plan.pdf", LARGE).await;
    alice.writes("one").await;
    alice.sends_file("list.txt", SMALL).await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["plan.pdf (sending)", "one", "list.txt"]);
    // It goes where it is on the server, once it is there.
    alice.sync().await;
    assert_eq!(alice.shows().await, ["one", "list.txt", "plan.pdf (sending)"]);
    alice.writes("two").await;
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    let now = ["one", "list.txt", "two", "plan.pdf (sending)"];
    assert_eq!(alice.shows().await, now);
    community.holds_large_files(false);
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    let now = ["one", "list.txt", "two", "plan.pdf"];
    assert_eq!(alice.shows().await, now);
    assert_eq!(community.has(&bob).await, now);
    assert!(alice.has_its_files_kept(&community, &plan).await);
}

/// Several pictures arrive as the user has chosen them, and voice messages as
/// they were spoken, however large each is.
#[tokio::test]
async fn pictures_and_voice_messages_stay_in_order() {
    for are_pictures in [false, true] {
        let community = Community::new(true).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        community.holds_large_files(true);
        let second = match are_pictures {
            true => {
                alice.sends_image("first", true).await;
                alice.sends_image("second", false).await
            }
            false => {
                alice.speaks("first", LARGE).await;
                alice.speaks("second", SMALL).await
            }
        };
        // The others do not wait for that.
        match are_pictures {
            true => alice.speaks("another", SMALL).await,
            false => alice.sends_image("another", false).await,
        };
        alice.sends_file("file", SMALL).await;
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(
            alice.shows().await,
            ["first (sending)", "second (sending)", "another", "file"]
        );
        assert_eq!(community.has(&bob).await, ["another", "file"]);
        community.holds_large_files(false);
        community.requests();
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(community.has(&bob).await, ["another", "file", "first", "second"]);
        let was_there = file_of(&alice.message(&second).await.content).unwrap();
        let requests = community.requests();
        assert!(requests.iter().any(|request| matches!(request, Upload(_))));
        assert!(!requests.contains(&Upload(was_there.uri)));
    }
}

/// But one that does not get anywhere does not hold up the others for long.
#[tokio::test]
async fn one_that_gets_nowhere_lets_the_others_go_first() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.holds_large_files(true);
    alice.speaks("first", LARGE).await;
    alice.speaks("second", SMALL).await;
    assert_eq!(alice.sends_out().await, []);
    community.server.fail_files(Some(network()));
    for _ in 0..2 {
        assert_eq!(alice.sends_out().await.len(), 1);
        assert_eq!(alice.shows().await, ["first (waiting)", "second (sending)"]);
    }
    assert_eq!(alice.sends_out().await.len(), 1);
    assert_eq!(alice.shows().await, ["first (waiting)", "second"]);
    community.server.fail_files(None);
    community.holds_large_files(false);
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(community.has(&bob).await, ["second", "first"]);
}

/// Nor does one that the server may have already wait for them, also after the
/// app has begun anew: it says already where its files are.
#[tokio::test]
async fn one_that_was_tried_waits_for_no_other() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.holds_large_files(true);
    alice.speaks("first", LARGE).await;
    alice.speaks("second", SMALL).await;
    assert_eq!(alice.sends_out().await, []);
    community.server.fail_files(Some(network()));
    community.server.refuse_messages(Some(unwell()));
    for _ in 0..3 {
        alice.sends_out().await;
    }
    assert_eq!(alice.shows().await, ["first (waiting)", "second (waiting)"]);
    let alice = community.reopen(alice).await;
    alice.has_its_rule().await;
    community.server.refuse_messages(None);
    assert_eq!(alice.sends_out().await, [network()]);
    assert_eq!(alice.shows().await, ["first (waiting)", "second"]);
    assert_eq!(community.has(&bob).await, ["second"]);
}

#[tokio::test]
async fn without_a_network_a_file_waits() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let mut outgoing = alice.channels.outgoing(&community.room);
    assert_eq!(outgoing.next().await, Some(Vec::new()));
    community.network.set_reachable(false);
    let id = alice.sends_file("plan.pdf", LARGE).await;
    let is = |state| Some(Some(vec![Outgoing { id: id.clone(), state }]));
    assert_eq!(outgoing.next().now_or_never(), is(OutgoingState::Sending));
    for _ in 0..7 {
        let errors = alice.sends_out().await;
        assert_eq!(errors.len(), 1);
        assert!(errors[0].is_retryable());
    }
    assert_eq!(outgoing.next().now_or_never(), is(OutgoingState::Waiting));
    // Another attempt is nothing new, nor that it gets somewhere.
    community.network.set_reachable(true);
    community.holds_large_files(true);
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(outgoing.next().now_or_never(), None);
    community.holds_large_files(false);
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(outgoing.next().now_or_never(), Some(Some(Vec::new())));
    assert!(alice.has_its_files_kept(&community, &id).await);
    // That says nothing about whether the account is in the community.
    assert_eq!(alice.told.lost.lock().unwrap().len(), 0);
}

#[tokio::test]
async fn a_file_that_the_server_refuses_holds_nothing_up() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.network.set_file_limits(5000, 5000);
    let plan = alice.sends_file("plan.pdf", LARGE).await;
    alice.sends_file("list.txt", SMALL).await;
    alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    let refused = format!("plan.pdf ({USIR_MEDIA_QUOTA_EXCEEDED})");
    assert_eq!(alice.shows().await, [&refused, "list.txt", "one"]);
    alice.sync().await;
    let order = ["one", "list.txt"];
    assert_eq!(community.has(&bob).await, order);
    // It could be that the server had lost that the account is there.
    let lost = std::mem::take(&mut *alice.told.lost.lock().unwrap());
    assert_eq!(lost, std::slice::from_ref(&community.room));

    // Neither the app nor the next login tries that again by itself.
    let alice = community.reopen(alice).await;
    alice.has_its_rule().await;
    community.requests();
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(community.requests(), []);
    community.network.set_file_limits(1 << 30, 1 << 30);
    alice.channels.send_again(&community.room, &plan).await.unwrap();
    assert_eq!(alice.shows().await, [&order[..], &["plan.pdf (sending)"]].concat());
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(community.has(&bob).await, [&order[..], &["plan.pdf"]].concat());
    assert!(alice.has_its_files_kept(&community, &plan).await);
}

/// Not even the pictures after it. And nobody sees it wait first for something
/// that does not come.
#[tokio::test]
async fn a_picture_that_the_server_refuses_holds_nothing_up() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    community.network.set_file_limits(100_000, 100_000);
    alice.archive.take_turns();
    alice.sends_image("first", true).await;
    alice.sends_image("second", false).await;
    let mut waited = false;
    let sees = async {
        let mut outgoing = alice.channels.outgoing(&community.room);
        while let Some(all) = outgoing.next().await {
            waited |= all.iter().any(|one| one.state == OutgoingState::Waiting);
        }
    };
    let Either::Left((errors, _)) = select(Box::pin(alice.sends_out()), Box::pin(sees)).await else {
        panic!("nobody shows it any more");
    };
    assert_eq!((errors, waited), (Vec::new(), false));
    let refused = format!("first ({USIR_MEDIA_QUOTA_EXCEEDED})");
    assert_eq!(alice.shows().await, [&refused, "second"]);
}

/// The server had lost that the account is in the community.
#[tokio::test]
async fn a_file_goes_once_the_account_is_back() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    community.network.set_file_limits(5000, 5000);
    let network = community.network.clone();
    *alice.told.comes_back.lock().unwrap() = Box::new(move || {
        network.set_file_limits(1 << 30, 1 << 30);
        Ok(true)
    });
    alice.sends_file("plan.pdf", LARGE).await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["plan.pdf"]);
    assert_eq!(alice.told.lost.lock().unwrap().len(), 1);
    // That does not go on for ever.
    community.network.set_file_limits(5000, 5000);
    *alice.told.comes_back.lock().unwrap() = Box::new(|| Ok(true));
    alice.sends_file("again.pdf", LARGE).await;
    assert_eq!(alice.sends_out().await, []);
    let refused = format!("again.pdf ({USIR_MEDIA_QUOTA_EXCEEDED})");
    assert_eq!(alice.shows().await, ["plan.pdf", &refused]);
    assert_eq!(alice.told.lost.lock().unwrap().len(), 2);
}

/// Nobody knows whether something like that passes, so it is tried a few
/// times.
#[tokio::test]
async fn an_odd_answer_to_a_file_is_not_the_last_word() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let odd = || UsirError::internal("odd");
    let plan = alice.sends_file("plan.pdf", LARGE).await;
    community.server.fail_files(Some(odd()));
    for _ in 0..4 {
        assert_eq!(alice.sends_out().await, [odd()]);
        assert_eq!(alice.shows().await, ["plan.pdf (waiting)"]);
    }
    assert_eq!(alice.sends_out().await, []);
    let refused = format!("plan.pdf ({})", odd().code);
    assert_eq!(alice.shows().await, [refused]);
    // Whoever sends it again begins to count anew.
    alice.channels.send_again(&community.room, &plan).await.unwrap();
    assert_eq!(alice.shows().await, ["plan.pdf (sending)"]);
    assert_eq!(alice.sends_out().await, [odd()]);
    community.server.fail_files(None);
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["plan.pdf"]);
}

/// How often the server has refused what was written after a file says nothing
/// about the file, which goes first once it is there.
#[tokio::test]
async fn a_file_has_all_its_attempts() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let odd = || UsirError::internal("odd");
    alice.sends_file("plan.pdf", LARGE).await;
    alice.writes("one").await;
    community.server.refuse_messages(Some(odd()));
    for is_held_up in [true, true, true, false] {
        community.holds_large_files(is_held_up);
        assert_eq!(alice.sends_out().await, [odd()]);
    }
    for _ in 0..4 {
        assert_eq!(alice.sends_out().await, [odd()]);
        assert_eq!(alice.shows().await, ["plan.pdf (waiting)", "one (waiting)"]);
    }
    community.server.refuse_messages(None);
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["plan.pdf", "one"]);
}

/// Nothing of it stays on the server, whatever was going on with it.
#[tokio::test]
async fn what_is_taken_back_does_not_go() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let recall = async |id: &MessageId| alice.channels.recall(&community.room, id).await.unwrap();
    community.holds_large_files(true);

    // Nobody has begun with it.
    let id = alice.sends_file("one.pdf", LARGE).await;
    recall(&id).await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(community.requests(), []);

    // It is going up right now, and somebody goes on with that.
    let mut sending = Box::pin(alice.channels.keep_sending(|| (), |(), _, _| pending()));
    let id = alice.sends_file("two.pdf", LARGE).await;
    assert_eq!(goes_on(&mut sending, 500).await, None);
    assert_eq!(community.used(&alice).await, LARGE as u64);
    let work = select(Box::pin(recall(&id)), &mut sending).await;
    assert!(matches!(work, Either::Left(_)));
    assert_eq!(goes_on(&mut sending, 500).await, None);
    drop(sending);
    assert_eq!(alice.shows().await, Vec::<String>::new());
    alice.media.settle_all().await.unwrap();
    assert!(matches!(community.requests()[..], [.., Release(_)]));
    assert_eq!(community.used(&alice).await, 0);
    assert_eq!(alice.told.lost.lock().unwrap().len(), 0, "nobody goes on with it");

    // The server has refused it, or the message.
    community.holds_large_files(false);
    community.server.refuse_messages(Some(forbidden()));
    let id = alice.sends_file("three.pdf", LARGE).await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, [format!("three.pdf ({M_FORBIDDEN})")]);
    recall(&id).await;
    alice.media.settle_all().await.unwrap();
    assert_eq!(community.used(&alice).await, 0);
    assert_eq!(alice.archive.noted_files("media").await.unwrap(), []);
    assert_eq!(community.has(&bob).await, Vec::<String>::new());
}

/// When the phone cannot keep that it was taken back, it goes on.
#[tokio::test]
async fn what_could_not_be_taken_back_goes() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.holds_large_files(true);
    let mut sending = Box::pin(alice.channels.keep_sending(|| (), |(), _, _| pending()));
    let id = alice.sends_file("plan.pdf", LARGE).await;
    assert_eq!(goes_on(&mut sending, 500).await, None);
    alice.archive.fail_next_commit();
    let recall = Box::pin(alice.channels.recall(&community.room, &id));
    let Either::Left((recalled, _)) = select(recall, &mut sending).await else {
        panic!("it goes on for ever");
    };
    recalled.unwrap_err();
    assert_eq!(alice.shows().await, ["plan.pdf (sending)"]);
    community.holds_large_files(false);
    assert_eq!(goes_on(&mut sending, 500).await, None);
    assert_eq!(community.has(&bob).await, ["plan.pdf"]);
    assert!(alice.has_its_files_kept(&community, &id).await);
}

/// What the server has in the clear is not what an encrypted channel gets.
#[tokio::test]
async fn a_channel_can_turn_to_encryption_after_a_file_is_there() {
    let community = Community::new(false).await;
    let (mut alice, bob) = (community.member("alice").await, community.member("bob").await);
    let id = alice.sends_file("plan.pdf", LARGE).await;
    let busy = UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "not so fast");
    community.server.refuse_messages(Some(busy.clone()));
    assert_eq!(alice.sends_out().await, [busy]);
    assert_eq!(alice.shows().await, ["plan.pdf (waiting)"]);
    let in_the_clear = file_of(&alice.message(&id).await.content).unwrap();
    assert!(in_the_clear.secret.is_none());

    let encryption = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
    let encryption = StateEvent::new("m.room.encryption", encryption);
    community.service.send_state(&community.room, encryption).await.unwrap();
    let space = community.space.clone();
    alice.rule = KeyRule::Community { space };
    alice.sync().await;
    community.server.refuse_messages(None);
    community.requests();
    assert_eq!(alice.sends_out().await, []);
    let uploads = community.requests();
    let uploads = uploads.iter().filter(|request| matches!(request, Upload(_)));
    assert_eq!(uploads.count(), 1);
    let encrypted = file_of(&alice.message(&id).await.content).unwrap();
    assert!(encrypted.secret.is_some() && encrypted.uri != in_the_clear.uri);
    assert!(alice.message(&id).await.content.get("url").is_none());
    assert_eq!(community.has(&bob).await.len(), 1);
    // The server throws the other one away when no message has shown it for a
    // day.
    assert!(alice.has_its_files_kept(&community, &id).await);
    assert_eq!(community.server.file_at(&in_the_clear.uri), None);
    assert_eq!(community.used(&alice).await, LARGE as u64);
}

/// The server keeps a file for a day when it does not hear of a message.
#[tokio::test]
async fn a_file_that_has_waited_for_too_long_goes_again() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let id = alice.sends_file("plan.pdf", LARGE).await;
    let busy = UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "not so fast");
    community.server.refuse_messages(Some(busy.clone()));
    assert_eq!(alice.sends_out().await.len(), 1);
    let first = file_of(&alice.message(&id).await.content).unwrap();
    community.clock.advance(HOUR * 23);
    let mut changes = alice.archive.changes();
    assert_eq!(alice.sends_out().await.len(), 1);
    while let Some(Some(batch)) = changes.next().now_or_never() {
        let is_new = |change: &ArchiveChange| matches!(change, ArchiveChange::MessageUpdated { .. });
        assert!(!batch.iter().any(is_new), "it says the same");
    }
    assert_eq!(file_of(&alice.message(&id).await.content).unwrap(), first);
    community.clock.advance(HOUR);
    community.server.refuse_messages(None);
    assert_eq!(alice.sends_out().await, []);
    let second = file_of(&alice.message(&id).await.content).unwrap();
    assert_ne!(second.uri, first.uri);
    assert!(alice.has_its_files_kept(&community, &id).await);
}

/// But not for ever: when it cannot go for days the user hears of it.
#[tokio::test]
async fn a_file_goes_again_only_so_many_times() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    alice.sends_file("plan.pdf", SMALL).await;
    let busy = UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "not so fast");
    community.server.refuse_messages(Some(busy.clone()));
    for _ in 0..5 {
        assert_eq!(alice.sends_out().await, std::slice::from_ref(&busy));
        assert_eq!(alice.shows().await, ["plan.pdf (waiting)"]);
        community.clock.advance(DAY);
    }
    assert_eq!(alice.sends_out().await, []);
    let expired = format!("plan.pdf ({USIR_MEDIA_CLAIM_EXPIRED})");
    assert_eq!(alice.shows().await, [expired]);
}

/// The phone has lost the file while the message waited.
#[tokio::test]
async fn a_message_without_its_file_does_not_go() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let id = alice.sends_file("plan.pdf", SMALL).await;
    let busy = UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "not so fast");
    community.server.refuse_messages(Some(busy.clone()));
    assert_eq!(alice.sends_out().await, [busy]);
    let files = alice.archive.files_of(&alice.conversation(), &[id]).await.unwrap();
    let gone = files.into_iter().map(|file| Mutation::DeleteFile { id: file.id });
    alice.archive.commit(gone.collect()).await.unwrap();
    community.server.refuse_messages(None);
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, [format!("plan.pdf ({NOT_FOUND})")]);
}

/// The server may have the message, and those who have it need the files that
/// it shows. When these are gone nobody but the user can say what is to be
/// done.
#[tokio::test]
async fn what_the_server_may_have_shows_no_other_files() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.server.refuse_messages(Some(unwell()));
    let id = alice.sends_file("plan.pdf", LARGE).await;
    // The first attempt of which nobody knows what has become is a late one.
    community.network.set_reachable(false);
    assert_eq!(alice.sends_out().await.len(), 1);
    community.network.set_reachable(true);
    assert_eq!(alice.sends_out().await, [unwell()]);
    let first = alice.message(&id).await.content;
    community.requests();
    for _ in 0..2 {
        community.clock.advance(HOUR * 11);
        assert_eq!(alice.sends_out().await, [unwell()]);
    }
    assert_eq!(alice.message(&id).await.content, first);
    assert_eq!(community.requests(), [], "it says the same as before");
    let asks = || format!("plan.pdf ({MAY_BE_SENT})");

    // Another login does not know whether the server has it.
    community.clock.advance(HOUR * 2);
    let alice = community.reopen(alice).await;
    alice.has_its_rule().await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["plan.pdf (waiting)"]);
    alice.sync().await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, [asks()]);
    assert_eq!(community.requests(), []);
    community.server.refuse_messages(None);
    alice.channels.send_again(&community.room, &id).await.unwrap();
    assert_eq!(alice.sends_out().await, []);
    assert_ne!(alice.message(&id).await.content["file"], first["file"]);
    assert_eq!(community.has(&bob).await, ["plan.pdf"]);
    assert!(alice.has_its_files_kept(&community, &id).await);
}

#[tokio::test]
async fn no_file_goes_before_the_channel_is_known() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    alice.sends_file("plan.pdf", LARGE).await;
    let alice = community.reopen(alice).await;
    for state in ["sending", "sending", "waiting", "waiting"] {
        let errors = alice.sends_out().await;
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, codes::KEY_RULE_MISSING);
        assert_eq!(alice.shows().await, [format!("plan.pdf ({state})")]);
    }
    assert_eq!(community.requests(), []);
    alice.has_its_rule().await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["plan.pdf"]);
}

#[tokio::test]
async fn no_file_goes_to_a_channel_that_was_left() {
    for is_reopened in [false, true] {
        let community = Community::new(true).await;
        let mut alice = community.member("alice").await;
        alice.sends_file("plan.pdf", LARGE).await;
        alice.matrix.leave(&community.room).await.unwrap();
        // Only the server can say that by itself, once.
        let why = if is_reopened {
            alice = community.reopen(alice).await;
            let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
            alice.hear(&items).await;
            M_FORBIDDEN
        } else {
            USIR_MEDIA_NOT_ALLOWED
        };
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.shows().await, [format!("plan.pdf ({why})")]);
        let requests = community.requests();
        let uploads = requests.iter().filter(|request| matches!(request, Upload(_)));
        assert_eq!(uploads.count(), 0);
        assert_eq!(requests.is_empty(), is_reopened);
    }
}

#[tokio::test]
async fn while_the_account_is_suspended_no_file_goes() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    alice.sends_file("plan.pdf", LARGE).await;
    let alice = community.reopen_as(alice, true).await;
    alice.has_its_rule().await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(community.requests(), []);
    let alice = community.reopen(alice).await;
    alice.has_its_rule().await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["plan.pdf"]);
}

/// One that came with a backup before it had gone.
#[tokio::test]
async fn a_file_of_a_backup_goes_when_the_user_wants_that() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let name = "plan.pdf".to_owned();
    let taken = alice.takes_in(NewFile::Other { name }, &bytes(LARGE)).await;
    let chat = alice.conversation();
    let message = MessageRecord {
        conversation: chat.clone(),
        id: MessageId::new("of the earlier phone"),
        sender: alice.me.clone(),
        timestamp: community.clock.now(),
        event_id: None,
        content: taken.content.clone(),
    };
    let id = message.id.clone();
    let mut comes = vec![Mutation::PutMessage(message)];
    comes.append(&mut taken.belong_to(&chat, &id));
    alice.sync().await;
    alice.archive.commit(comes).await.unwrap();
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["plan.pdf (from a backup)"]);
    alice.channels.send_again(&community.room, &id).await.unwrap();
    assert_eq!(alice.sends_out().await, []);
    bob.sync().await;
    let there = bob.messages().await.pop().unwrap();
    assert_eq!(bob.opens_file(&there.id).await, bytes(LARGE));
    assert!(alice.has_its_files_kept(&community, &id).await);
}

/// The community is deleted from the phone meanwhile. What the others have
/// keeps its files.
#[tokio::test]
async fn files_go_with_their_channel() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.holds_large_files(true);
    let mut sending = Box::pin(alice.channels.keep_sending(|| (), |(), _, _| pending()));
    alice.sends_file("plan.pdf", LARGE).await;
    alice.sends_file("list.txt", SMALL).await;
    assert_eq!(goes_on(&mut sending, 500).await, None);
    let (deleted, _) = join(community.is_deleted_from(&alice), goes_on(&mut sending, 500)).await;
    deleted.unwrap();
    assert_eq!(community.has(&bob).await, ["list.txt"]);
    alice.media.settle_all().await.unwrap();
    assert_eq!(community.used(&alice).await, SMALL as u64, "only what is out there");
    community.holds_large_files(false);
    community.requests();
    assert_eq!(goes_on(&mut sending, 500).await, None);
    assert_eq!(community.requests(), []);
}

/// The same while nobody on this phone knows whether the others have the
/// message.
#[tokio::test]
async fn a_file_that_others_may_see_does_not_go_with_its_channel() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.server.lose_answers_to_messages(true);
    alice.sends_file("lost.txt", SMALL).await;
    assert_eq!(alice.sends_out().await.len(), 1);
    community.is_deleted_from(&alice).await.unwrap();
    alice.media.settle_all().await.unwrap();
    assert_eq!(community.has(&bob).await, ["lost.txt"]);
    assert_eq!(community.used(&alice).await, SMALL as u64);
}

/// Wherever the app ends: what the user has sent goes out once, and so do its
/// files.
#[tokio::test]
async fn a_file_goes_once_wherever_the_app_ends() {
    for steps in 0.. {
        let community = Community::new(steps % 2 == 0).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let id = alice.sends_image("image", false).await;
        alice.archive.take_turns();
        let mut sending = Box::pin(alice.channels.keep_sending(|| (), |(), _, _| pending()));
        assert_eq!(goes_on(&mut sending, steps).await, None);
        drop(sending);
        let is_over = alice.message(&id).await.event_id.is_some();
        let alice = community.reopen(alice).await;
        alice.has_its_rule().await;
        assert_eq!(alice.sends_out().await, [], "after {steps} steps");
        assert_eq!(alice.shows().await, ["image"], "after {steps} steps");
        assert_eq!(community.has(&bob).await, ["image"], "after {steps} steps");
        assert!(alice.has_its_files_kept(&community, &id).await, "after {steps} steps");
        let content = alice.message(&id).await.content;
        let sizes = [&content["info"], &content["info"]["thumbnail_info"]].map(|info| info["size"].as_u64().unwrap());
        assert_eq!(community.used(&alice).await, sizes[0] + sizes[1], "after {steps} steps");
        if is_over {
            assert!(steps > 10, "it goes in many steps");
            break;
        }
    }
}
