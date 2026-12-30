// SPDX-License-Identifier: AGPL-3.0-only

//! The files that the two send each other, from the copy that the app makes
//! to what it shows on the other phone.

use std::fs;
use std::path::Path;

use futures::future::select_all;
use usir_media::codes::EMPTY;
use usir_testkit::matrix::FakeMatrix;
use usir_types::ErrorKind;
use usir_types::archive::FileRole;
use usir_types::error::codes::{CANCELLED, M_FORBIDDEN, M_UNKNOWN};

use super::*;
use crate::api::conversation::{AttachmentInfo, ForwardTarget};
use crate::api::task::TaskProgress;
use crate::conversation::files::Files;
use crate::conversation::forward;
use crate::conversation::tests::{Copies, DOT, file_of, is_here, kept_in, plain};

/// More than goes to the server in one piece, or comes from there.
const LARGE: usize = 200_000;

/// More than comes to a phone before its user asks for it.
const HUGE: usize = 21 << 20;

/// The archive writes files down in pieces of this size, and keeps the whole
/// ones when a file breaks off.
const WRITTEN: u64 = 64 << 10;

fn files<'a>(phone: &'a Phone, chat: &'a Chat) -> Files<'a> {
    Files {
        core: &phone.core,
        conversation: chat.conversation(),
        origin: chat.origin(),
    }
}

/// Whether the file of a message is `state`.
fn has(state: AttachmentState) -> impl Fn(&MessageView) -> bool {
    move |view| file_of(view).state == state
}

/// Whether an own message is this far, and its file as well.
fn is_so(sending: SendState, state: AttachmentState) -> impl Fn(&MessageView) -> bool {
    move |view| view.sending.as_ref() == Some(&sending) && file_of(view).state == state
}

impl Two {
    /// Waits until the two phones reach each other, which one of them has
    /// open as `page`.
    async fn reach_each_other(&self, page: &Chat) {
        let they_do = async {
            while page.file_route().await.unwrap().path != Some(MessagePath::Direct) {
                SystemClock.sleep(Duration::from_millis(5)).await;
            }
        };
        self.until(they_do).await;
    }

    /// No message in the chat has a file on `phone` any more.
    async fn clear(&self, phone: &Phone) {
        let clear = [FileRole::Picture, FileRole::Document, FileRole::Small].map(|role| Mutation::ClearFiles {
            conversation: ConversationId::new(&self.id),
            role,
        });
        archive(phone).await.commit(clear.to_vec()).await.unwrap();
    }
}

/// What the user of this phone saves of a message.
async fn saved(files: &Files<'_>, message: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved");
    let saved = files.export(message.to_owned(), path.to_string_lossy().into_owned());
    saved.await.unwrap();
    fs::read(path).unwrap()
}

#[tokio::test]
async fn what_one_sends_comes_to_the_phone_of_the_other() {
    let two = Two::talk().await;
    let [(hers, mut on_hers), (his, mut on_his)] = two.opened().await;
    two.reach_each_other(&hers).await;
    let note = messages(&on_hers.items.shows(|_| true).await)[0].message_id.clone();
    let copies = Copies::new();
    let info = |name: &str, size: usize, media_type: &str| AttachmentInfo {
        name: Some(name.to_owned()),
        size: Some(size as u64),
        media_type: Some(media_type.to_owned()),
        state: AttachmentState::Local,
    };
    let plan = vec![7; LARGE];
    let image = |path| NewContent::Image {
        path,
        original: false,
        name: None,
    };
    let voice = |path| NewContent::Voice {
        path,
        duration_ms: 1500,
        waveform: vec![0, 100, 50],
    };
    let file = |path| NewContent::File {
        path,
        name: "计划.pdf".to_owned(),
    };
    let there = [
        MessageContent::Image {
            file: info("image.gif", DOT.len(), "image/gif"),
            width: Some(1),
            height: Some(1),
        },
        MessageContent::Voice {
            file: info("voice.m4a", 2, "audio/mp4"),
            duration_ms: Some(1500),
            waveform: vec![0, 100, 50],
        },
        MessageContent::File {
            file: info("计划.pdf", LARGE, "application/pdf"),
        },
    ];
    type Content = fn(String) -> NewContent;
    let all: [(&[u8], Content); 3] = [(DOT, image), (b"Hi", voice), (&plan, file)];
    let (own, others) = (files(&two.alice, &hers), files(&two.bob, &his));
    for ((bytes, content), there) in all.into_iter().zip(there) {
        let message = NewMessage {
            reply_to: Some(note.clone()),
            ..plain(content(copies.of(bytes)))
        };
        let sent = hers.send(message).await.unwrap();
        // It is the core library's from now on.
        assert!(copies.are_gone());
        let came = two.until(on_his.shows(&sent, is_here)).await;
        assert_eq!(
            (came.content, came.quote.unwrap().message_id),
            (there.clone(), note.clone())
        );
        let gone = two.until(on_hers.shows(&sent, is(&SendState::Delivered))).await;
        assert_eq!((gone.content, gone.path), (there.clone(), Some(MessagePath::Direct)));
        for files in [&own, &others] {
            assert!(saved(files, &sent).await == bytes);
            match &there {
                MessageContent::File { .. } => {}
                _ => assert!(files.media(sent.clone()).await.unwrap() == bytes),
            }
            assert_eq!(files.progress(sent.clone()).next().await, None);
        }
        if let MessageContent::Image { .. } = there {
            let small = own.thumbnail(sent.clone()).await.unwrap();
            assert!(!small.is_empty() && others.thumbnail(sent).await.unwrap() == small);
        }
    }
}

/// The one who sends it sees that the other one has not asked for it yet.
#[tokio::test]
async fn a_large_file_comes_when_the_user_wants_it() {
    let two = Two::talk().await;
    let [(hers, mut on_hers), (his, mut on_his)] = two.opened().await;
    two.reach_each_other(&hers).await;
    let film = vec![7; HUGE];
    let sent = hers.send(Copies::new().file("film.mp4", &film)).await.unwrap();
    let (own, others) = (files(&two.alice, &hers), files(&two.bob, &his));
    let waits_for_him = || is_so(waits(WaitReason::PeerDownload), AttachmentState::Local);
    two.until(on_his.shows(&sent, has(AttachmentState::Remote))).await;
    two.until(on_hers.shows(&sent, waits_for_him())).await;
    assert_eq!(own.progress(sent.clone()).next().await, None);

    let step = Duration::from_millis(20);
    let goes = is_so(SendState::Sending, AttachmentState::Transferring);
    let is_part = |stage: &'static str, more_than: u64| {
        move |now: &TaskProgress| {
            assert_eq!(now.stage, stage);
            now.total == Some(HUGE as u64) && now.done > more_than
        }
    };
    let begins = async |on_hers: &mut Pane, on_his: &mut Pane, more_than: u64| {
        others.download(sent.clone()).await.unwrap();
        two.world
            .meanwhile(step, on_his.shows(&sent, has(AttachmentState::Transferring)))
            .await;
        two.world.meanwhile(step, on_hers.shows(&sent, &goes)).await;
        let mut leaves = Screen::of(own.progress(sent.clone()));
        let mut comes = Screen::of(others.progress(sent.clone()));
        let first = two
            .world
            .meanwhile(step, comes.shows(is_part("download", more_than)))
            .await;
        two.world.meanwhile(step, leaves.shows(is_part("upload", 0))).await;
        (first.done, leaves, comes)
    };
    let (_, leaves, comes) = begins(&mut on_hers, &mut on_his, 2 * WRITTEN).await;
    others.cancel(sent.clone()).await.unwrap();
    on_his.shows(&sent, has(AttachmentState::Remote)).await;
    two.until(on_hers.shows(&sent, waits_for_him())).await;
    let came = two.until(comes.ends()).await.unwrap().done;
    assert!(came < HUGE as u64);
    two.until(leaves.ends()).await;

    // It goes on from where it was.
    let (first, _leaves, mut comes) = begins(&mut on_hers, &mut on_his, 0).await;
    assert!(first + WRITTEN > came, "{first} after {came}");
    // On a busy machine all of it takes longer than a screen is waited for.
    for quarter in 1..4 {
        let is_there = is_part("download", quarter * HUGE as u64 / 4);
        two.world.meanwhile(step, comes.shows(is_there)).await;
    }
    two.world.meanwhile(step, on_his.shows(&sent, is_here)).await;
    two.until(on_hers.shows(&sent, is(&SendState::Delivered))).await;
    assert!(saved(&others, &sent).await == film);
}

/// With the phone of the other one off, a file goes the way that the messages
/// go. There it waits until the user wants it.
#[tokio::test]
async fn a_file_waits_on_the_server_for_a_phone_that_is_off() {
    let two = Two::talk().await;
    two.lose_bob().await;
    let hers = two.open(&two.alice).await;
    let mut on_hers = Pane::of(&hers, WindowStart::Latest).await;
    let note = messages(&on_hers.items.shows(|_| true).await)[0].message_id.clone();
    let own = files(&two.alice, &hers);
    let route = FileRoute {
        path: Some(MessagePath::Server),
        max_bytes: Some(100 << 20),
    };
    assert_eq!(two.until(hers.file_route()).await.unwrap(), route);
    let (server, copies, plan) = (&two.world.matrix, Copies::new(), vec![7; LARGE]);
    server.stop_files_after(Some(2));
    let sent = hers.send(copies.file("计划.pdf", &plan)).await.unwrap();
    let goes = is_so(SendState::Sending, AttachmentState::Transferring);
    two.until(on_hers.shows(&sent, goes)).await;
    let mut progress = Screen::of(own.progress(sent.clone()));
    let part = |stage: &str, done: usize| TaskProgress {
        done: done as u64,
        total: Some(LARGE as u64),
        stage: stage.to_owned(),
    };
    let half = part("upload", 128 << 10);
    let is_half = |now: &TaskProgress| {
        assert_eq!(now.stage, "upload");
        *now == half
    };
    two.until(progress.shows(is_half)).await;
    assert_eq!(own.progress(note).next().await, None);
    server.stop_files_after(None);
    two.until(progress.ends()).await;
    let image = NewContent::Image {
        path: copies.of(DOT),
        original: false,
        name: None,
    };
    let photo = hers.send(plain(image)).await.unwrap();
    for id in [&sent, &photo] {
        let gone = two
            .until(on_hers.shows(id, is_so(SendState::Sent, AttachmentState::Local)))
            .await;
        assert_eq!(gone.path, Some(MessagePath::Server));
    }

    // Now her phone is off.
    two.alice.core.set_network(NetworkKind::None);
    two.bob.core.set_network(NetworkKind::Wifi);
    let his = two.open(&two.bob).await;
    let mut on_his = Pane::of(&his, WindowStart::Latest).await;
    let others = files(&two.bob, &his);
    for id in [&sent, &photo] {
        two.until(on_his.shows(id, has(AttachmentState::Remote))).await;
    }
    // Only what the list shows of an image comes by itself.
    let small = two.until(others.thumbnail(photo.clone())).await.unwrap();
    assert_eq!(small, own.thumbnail(photo.clone()).await.unwrap());
    on_his.shows(&photo, has(AttachmentState::Remote)).await;
    assert_eq!(code(others.media(photo.clone()).await), NOT_FOUND);

    server.stop_files_after(Some(2));
    others.download(sent.clone()).await.unwrap();
    on_his.shows(&sent, has(AttachmentState::Transferring)).await;
    let mut progress = Screen::of(others.progress(sent.clone()));
    let begun = part("download", 2 * FakeMatrix::PIECE);
    two.until(progress.shows(|now| *now == begun)).await;
    others.cancel(sent.clone()).await.unwrap();
    on_his.shows(&sent, has(AttachmentState::Remote)).await;
    assert_eq!(two.until(progress.ends()).await, Some(begun));
    server.stop_files_after(None);
    others.download(sent.clone()).await.unwrap();
    two.until(on_his.shows(&sent, is_here)).await;
    assert!(saved(&others, &sent).await == plan);

    // She hears of it when her phone is back. What she clears then comes from
    // the server again.
    two.alice.core.set_network(NetworkKind::Wifi);
    two.until(on_hers.shows(&sent, is(&SendState::Delivered))).await;
    two.clear(&two.alice).await;
    on_hers.shows(&sent, has(AttachmentState::Remote)).await;
    own.download(sent.clone()).await.unwrap();
    two.until(on_hers.shows(&sent, is_here)).await;

    // Whoever may only read the chats keeps what is here.
    two.bob.auth.log_out(true).await.unwrap();
    let is_read_only = |view: &MessageView| view.actions.is_empty() && is_here(view);
    on_his.shows(&sent, is_read_only).await;
    assert!(saved(&others, &sent).await == plan);
    assert_eq!(code(others.download(photo).await), NO_SESSION);
}

/// Those that the user has scrolled past make way for the others. The app asks
/// for them again when the user comes back, and the phone of the other one is
/// not asked for what the server has.
#[tokio::test]
async fn a_long_list_has_those_come_that_the_user_sees() {
    let two = Two::talk().await;
    two.lose_bob().await;
    let hers = two.open(&two.alice).await;
    let mut on_hers = Pane::of(&hers, WindowStart::Latest).await;
    let copies = Copies::new();
    let image = NewContent::Image {
        path: copies.of(DOT),
        original: false,
        name: None,
    };
    let photo = hers.send(plain(image)).await.unwrap();
    two.until(on_hers.shows(&photo, is(&SendState::Sent))).await;

    let archive = archive(&two.alice).await;
    let record = archive.message(hers.conversation(), &MessageId::new(photo)).await;
    let mut record = record.unwrap().unwrap();
    let ids: Vec<_> = (0..70).map(|n| format!("photo {n}")).collect();
    let others = ids.iter().map(|id| {
        record.id = MessageId::new(id);
        Mutation::PutMessage(record.clone())
    });
    archive.commit(others.collect()).await.unwrap();
    two.world.matrix.stop_files_after(Some(0));
    let own = files(&two.alice, &hers);
    let (first, ..) = two
        .until(select_all(ids.into_iter().map(|id| own.thumbnail(id).boxed_local())))
        .await;
    assert_eq!(code(first), CANCELLED);
}

/// Whoever waits for a file hears that it does not go any further.
#[tokio::test]
async fn a_file_stops_when_the_chat_is_deleted() {
    let two = Two::talk().await;
    two.lose_bob().await;
    two.world.matrix.stop_files_after(Some(0));
    let hers = two.open(&two.alice).await;
    let sent = hers.send(Copies::new().file("a.txt", b"Hi")).await.unwrap();
    let mut progress = Screen::of(files(&two.alice, &hers).progress(sent));
    progress.shows(|now| now.stage == "upload").await;
    two.alice.chats().delete_chat(two.id.clone()).await.unwrap();
    two.until(progress.ends()).await;
}

/// What the server does not take waits for the phone of the other one.
#[tokio::test]
async fn a_file_that_is_too_large_for_the_server_waits() {
    let two = Two::talk().await;
    two.lose_bob().await;
    let hers = two.open(&two.alice).await;
    let mut on_hers = Pane::of(&hers, WindowStart::Latest).await;
    two.world.server.set_info(|info| info.limits.file_bytes = Some(1000));
    let route = FileRoute {
        path: Some(MessagePath::Server),
        max_bytes: Some(1000),
    };
    let says_so = async {
        while hers.file_route().await.unwrap() != route {
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
    };
    two.until(says_so).await;
    let sent = hers.send(Copies::new().file("计划.pdf", &[7; 1001])).await.unwrap();
    let is_kept = is_so(waits(WaitReason::LargeFile), AttachmentState::Local);
    let shown = two.until(on_hers.shows(&sent, is_kept)).await;
    assert_eq!((shown.path, shown.actions), (None, vec![MessageAction::Recall]));

    two.bob.core.set_network(NetworkKind::Wifi);
    let his = two.open(&two.bob).await;
    let mut on_his = Pane::of(&his, WindowStart::Latest).await;
    let came = two.until(on_his.shows(&sent, is_here)).await;
    assert_eq!(came.path, Some(MessagePath::Direct));
    two.until(on_hers.shows(&sent, is(&SendState::Delivered))).await;
}

/// Whoever has made room gets a file again as long as the phone of the one
/// who sent it has it.
#[tokio::test]
async fn what_the_user_cleared_comes_again() {
    let two = Two::talk().await;
    let [(hers, mut on_hers), (his, mut on_his)] = two.opened().await;
    two.reach_each_other(&hers).await;
    let copies = Copies::new();
    let image = NewContent::Image {
        path: copies.of(DOT),
        original: true,
        name: None,
    };
    let photo = hers.send(plain(image)).await.unwrap();
    let plan = hers.send(copies.file("计划.pdf", b"a plan")).await.unwrap();
    let all = [&photo, &plan];
    for id in all {
        two.until(on_his.shows(id, is_here)).await;
        two.until(on_hers.shows(id, is(&SendState::Delivered))).await;
    }
    let others = files(&two.bob, &his);
    let small = others.thumbnail(photo.clone()).await.unwrap();

    two.clear(&two.bob).await;
    for id in all {
        on_his.shows(id, has(AttachmentState::Remote)).await;
    }
    assert!(two.until(others.thumbnail(photo.clone())).await.unwrap() == small);
    assert_eq!(code(others.media(photo.clone()).await), NOT_FOUND);
    // Whoever sends it on has it come first.
    let back = || ForwardTarget::Chat {
        chat_id: two.id.clone(),
    };
    two.until(forward(&two.bob.core, &his, &plan, back())).await.unwrap();
    let is_there = |items: &Vec<TimelineItem>| messages(items).len() == 4 && is_here(messages(items)[3]);
    let items = two.until(on_hers.items.shows(is_there)).await;
    let returned = messages(&items)[3].message_id.clone();
    assert!(saved(&files(&two.alice, &hers), &returned).await == b"a plan");
    on_his.shows(&plan, is_here).await;

    // She does not have it any more either.
    two.clear(&two.alice).await;
    for id in all {
        on_hers.shows(id, has(AttachmentState::Gone)).await;
    }
    two.clear(&two.bob).await;
    for id in all {
        on_his.shows(id, has(AttachmentState::Remote)).await;
        others.download(id.clone()).await.unwrap();
        two.until(on_his.shows(id, has(AttachmentState::Gone))).await;
    }
    assert_eq!(code(two.until(others.thumbnail(photo.clone())).await), NOT_FOUND);
    let refused = two.until(forward(&two.bob.core, &his, &plan, back())).await;
    assert_eq!(code(refused), NOT_FOUND);

    // Nobody gives anything in a chat that is over.
    let left = his.send(copies.file("a.txt", b"Hi")).await.unwrap();
    two.until(on_hers.shows(&left, is_here)).await;
    two.clear(&two.alice).await;
    on_hers.shows(&left, has(AttachmentState::Remote)).await;
    two.bob.chats().delete_chat(two.id.clone()).await.unwrap();
    two.until(on_hers.shows(&left, has(AttachmentState::Gone))).await;
}

/// The app still has its copy, and can say so or try something else.
#[tokio::test]
async fn a_file_that_cannot_go_stays_with_the_app() {
    let two = Two::talk().await;
    two.lose_bob().await;
    let hers = two.open(&two.alice).await;
    let copies = Copies::new();
    let refused = async |message: NewMessage| code(hers.send(message).await);
    let answer = NewMessage {
        reply_to: Some("nothing".to_owned()),
        ..copies.file("a.txt", b"Hi")
    };
    assert_eq!(refused(answer).await, INVALID_INPUT);
    assert_eq!(refused(copies.file("a.txt", b"")).await, EMPTY);
    two.alice.chats().block_peer(two.id.clone()).await.unwrap();
    assert_eq!(refused(copies.file("a.txt", b"Hi")).await, PEER_BLOCKED);
    assert_eq!(fs::read(copies.path()).unwrap(), b"Hi");
    two.alice.chats().unblock_peer(two.id.clone()).await.unwrap();
    hers.send(copies.file("a.txt", b"Hi")).await.unwrap();
    // The archive has nothing of those before.
    let data = Path::new(&two.alice.core.host.data_dir);
    assert_eq!((kept_in(data), copies.are_gone()), (1, true));
}

/// What the server does not give comes from the phone of the one who sent it.
/// Whoever sends on what does not come hears why.
#[tokio::test]
async fn a_file_that_does_not_come_says_why() {
    let two = Two::talk().await;
    two.lose_bob().await;
    let hers = two.open(&two.alice).await;
    let mut on_hers = Pane::of(&hers, WindowStart::Latest).await;
    let plan = hers.send(Copies::new().file("计划.pdf", b"a plan")).await.unwrap();
    two.until(on_hers.shows(&plan, is(&SendState::Sent))).await;
    two.alice.core.set_network(NetworkKind::None);
    two.bob.core.set_network(NetworkKind::Wifi);
    let his = two.open(&two.bob).await;
    let mut on_his = Pane::of(&his, WindowStart::Latest).await;
    two.until(on_his.shows(&plan, has(AttachmentState::Remote))).await;

    let back = || ForwardTarget::Chat {
        chat_id: two.id.clone(),
    };
    let busy = UsirError::new(ErrorKind::Unavailable, M_UNKNOWN, "busy");
    let refused = UsirError::new(ErrorKind::Forbidden, M_FORBIDDEN, "not for you");
    for (error, kind, state) in [
        (busy.clone(), busy.kind, AttachmentState::Failed { error: busy }),
        (refused, ErrorKind::Network, AttachmentState::Paused),
    ] {
        two.world.matrix.fail_files(Some(error));
        let goes = forward(&two.bob.core, &his, &plan, back());
        let failed = two.world.meanwhile(Duration::from_secs(1), goes).await;
        assert_eq!(failed.unwrap_err().kind, kind);
        on_his.shows(&plan, has(state)).await;
    }
    two.alice.core.set_network(NetworkKind::Wifi);
    two.until(on_his.shows(&plan, is_here)).await;
}
