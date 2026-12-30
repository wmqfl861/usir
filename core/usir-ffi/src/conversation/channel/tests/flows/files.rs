// SPDX-License-Identifier: AGPL-3.0-only

//! The files that somebody sends, from the copy that the app makes to what
//! the others get.

use std::fs;
use std::path::Path;

use usir_media::codes::EMPTY;
use usir_types::archive::FileRole;
use usir_types::error_codes::USIR_MEDIA_QUOTA_EXCEEDED;

use super::*;
use crate::api::conversation::{AttachmentInfo, AttachmentState, FileRoute};
use crate::api::task::TaskProgress;
use crate::conversation::files::{Files, Origin};
use crate::conversation::tests::{Copies, DOT, file_of, is_here, kept_in, plain};

/// A photo with everything in it that cameras and programs write besides the
/// picture, such as the place. Each such thing says `hidden` somewhere.
const PHOTO: &[u8] = include_bytes!("../../../../../../usir-media/tests/files/pictures/camera.jpg");

/// More than goes to the server in one piece.
const LARGE: usize = 200_000;

fn files<'a>(app: &'a App, channel: &'a Channel) -> Files<'a> {
    Files {
        core: &app.phone.core,
        conversation: channel.conversation(),
        origin: Origin::Server,
    }
}

fn last(items: &[TimelineItem]) -> &MessageView {
    match items.last() {
        Some(TimelineItem::Message { message }) => message,
        other => panic!("{other:?}"),
    }
}

impl Two {
    /// What Bob gets of the last message, once there are so many: the message
    /// as he sees it, and its file.
    async fn bob_gets(&self, to_him: &mut Pane, count: usize) -> (MessageView, Vec<u8>) {
        self.bob_gets_in(&self.his, to_him, count).await
    }

    /// The same in another channel.
    async fn bob_gets_in(&self, channel: &Channel, to_him: &mut Pane, count: usize) -> (MessageView, Vec<u8>) {
        let items = to_him.items.shows(|items| items.len() == count).await;
        let id = last(&items).message_id.clone();
        let his = files(&self.bob, channel);
        his.download(id.clone()).await.unwrap();
        let shown = self.meanwhile(to_him.shows(&id, is_here)).await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("saved");
        his.export(id, path.to_string_lossy().into_owned()).await.unwrap();
        (shown, fs::read(path).unwrap())
    }
}

#[tokio::test]
async fn what_somebody_sends_gets_to_the_others() {
    let two = Two::meet().await;
    let mut to_her = Pane::of(&two.hers, WindowStart::Latest).await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    let hi = two.alice_sends(text("Hi")).await;
    to_her.shows(hi.as_str(), |_| true).await;
    let copies = Copies::new();
    let info = |name: &str, size: usize, media_type: &str| AttachmentInfo {
        name: Some(name.to_owned()),
        size: Some(size as u64),
        media_type: Some(media_type.to_owned()),
        state: AttachmentState::Local,
    };
    let image = NewContent::Image {
        path: copies.of(DOT),
        original: false,
        name: None,
    };
    let answer = NewMessage {
        content: image,
        reply_to: Some(hi.to_string()),
    };
    let sent = two.hers.send(answer).await.unwrap();
    // It is the core library's from now on, and the app has it from there.
    assert!(copies.are_gone());
    let own = files(&two.alice, &two.hers);
    assert_eq!(own.media(sent.clone()).await.unwrap(), DOT);
    assert!(!own.thumbnail(sent.clone()).await.unwrap().is_empty());
    let shown = to_her.shows(&sent, is(SendState::Sent)).await;
    let there = MessageContent::Image {
        file: info("image.gif", DOT.len(), "image/gif"),
        width: Some(1),
        height: Some(1),
    };
    assert_eq!(shown.content, there);
    let (shown, file) = two.bob_gets(&mut to_him, 2).await;
    assert_eq!((shown.content, &file[..]), (there, DOT));
    assert_eq!(shown.quote.unwrap().message_id, hi.to_string());
    let his = files(&two.bob, &two.his);
    let small = his.thumbnail(shown.message_id).await.unwrap();
    assert_eq!(small, own.thumbnail(sent).await.unwrap());

    let voice = NewContent::Voice {
        path: copies.of(b"Hi"),
        duration_ms: 1500,
        waveform: vec![0, 100, 50],
    };
    let sent = two.hers.send(plain(voice)).await.unwrap();
    let shown = to_her.shows(&sent, is(SendState::Sent)).await;
    let there = MessageContent::Voice {
        file: info("voice.m4a", 2, "audio/mp4"),
        duration_ms: Some(1500),
        waveform: vec![0, 100, 50],
    };
    assert_eq!(shown.content, there);
    let (shown, file) = two.bob_gets(&mut to_him, 3).await;
    assert_eq!((shown.content, &file[..]), (there, &b"Hi"[..]));

    let plan = vec![7; LARGE];
    let sent = two.hers.send(copies.file("计划.pdf", &plan)).await.unwrap();
    let shown = two.meanwhile(to_her.shows(&sent, is(SendState::Sent))).await;
    let there = MessageContent::File {
        file: info("计划.pdf", LARGE, "application/pdf"),
    };
    assert_eq!(shown.content, there);
    let (shown, file) = two.bob_gets(&mut to_him, 4).await;
    assert_eq!((shown.content, file), (there, plan));
    assert!(copies.are_gone());
}

/// Whether the user sends the original or not.
#[tokio::test]
async fn nobody_learns_where_a_photo_was_taken() {
    let two = Two::meet().await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    let copies = Copies::new();
    let has = |file: &[u8], part: &[u8]| file.windows(part.len()).any(|found| found == part);
    assert!(has(PHOTO, b"hidden"));
    for (original, count) in [(false, 1), (true, 2)] {
        let photo = NewContent::Image {
            path: copies.of(PHOTO),
            original,
            name: Some("camera.jpg".to_owned()),
        };
        two.hers.send(plain(photo)).await.unwrap();
        let (shown, file) = two.bob_gets(&mut to_him, count).await;
        assert_eq!(file_of(&shown).name.as_deref(), Some("camera.jpg"));
        assert!(!has(&file, b"hidden"));
        // An original looks exactly as it did.
        assert_eq!(has(PHOTO, file.last_chunk::<100>().unwrap()), original);
    }
}

/// The app still has its copy, and can say so or try something else.
#[tokio::test]
async fn what_cannot_go_stays_with_the_app() {
    let two = Two::meet().await;
    let copies = Copies::new();
    let refused = async |message: NewMessage| two.hers.send(message).await.unwrap_err().code;
    let image = || {
        plain(NewContent::Image {
            path: copies.of(b"no image"),
            original: true,
            name: Some("a.png".to_owned()),
        })
    };
    assert_eq!(refused(image()).await, INVALID_INPUT);
    assert_eq!(fs::read(copies.path()).unwrap(), b"no image");
    assert_eq!(refused(copies.file("a.txt", b"")).await, EMPTY);
    assert_eq!(
        refused(copies.file("a".repeat(50_000).as_str(), b"Hi")).await,
        INVALID_INPUT
    );
    let answer = NewMessage {
        reply_to: Some("$nothing".to_owned()),
        ..copies.file("a.txt", b"Hi")
    };
    assert_eq!(refused(answer).await, NOT_FOUND);
    two.world.suspend(&two.alice.user, true);
    let is_suspended = |state: &ConversationState| state.no_send.is_some();
    two.meanwhile(Screen::of(two.hers.state()).shows(is_suspended)).await;
    assert_eq!(refused(copies.file("a.txt", b"Hi")).await, UsirError::suspended().code);
    assert!(!copies.are_gone());
    // The archive has nothing of all that.
    let data = Path::new(&two.alice.phone.core.host.data_dir);
    assert_eq!(kept_in(data), 0);
    two.world.suspend(&two.alice.user, false);
    let may_send = |state: &ConversationState| state.no_send.is_none();
    two.meanwhile(Screen::of(two.hers.state()).shows(may_send)).await;
    two.hers.send(copies.file("a.txt", b"Hi")).await.unwrap();
    assert_eq!((kept_in(data), copies.are_gone()), (1, true));
}

/// The app shows how much of it has gone. Without a network it waits, and the
/// app has it all the same.
#[tokio::test]
async fn a_file_says_how_far_it_is() {
    let two = Two::meet().await;
    let mut to_her = Pane::of(&two.hers, WindowStart::Latest).await;
    let copies = Copies::new();
    let own = files(&two.alice, &two.hers);
    two.alice_has_a_server(false).await;
    let sent = two.hers.send(copies.file("计划.pdf", &[7; LARGE])).await.unwrap();
    let is_so = |sending: SendState, state: AttachmentState| {
        move |view: &MessageView| view.sending.as_ref() == Some(&sending) && file_of(view).state == state
    };
    let shown = two.meanwhile(to_her.shows(&sent, is_so(WAITS, AttachmentState::Local)));
    let shown = shown.await;
    assert_eq!(shown.actions, [MessageAction::Forward, MessageAction::Recall]);
    assert_eq!(own.progress(sent.clone()).next().await, None);
    // Whoever makes room on the phone does not lose it.
    let clear = Mutation::ClearFiles {
        conversation: two.hers.place.id.clone(),
        role: FileRole::Document,
    };
    two.alice.archive().await.commit(vec![clear]).await.unwrap();

    two.world.matrix.stop_files_after(Some(2));
    two.alice_has_a_server(true).await;
    let leaves = is_so(SendState::Sending, AttachmentState::Transferring);
    two.meanwhile(to_her.shows(&sent, leaves)).await;
    let mut progress = Screen::of(own.progress(sent.clone()));
    let is_half_way = |progress: &TaskProgress| {
        assert_eq!(
            (progress.total, progress.stage.as_str()),
            (Some(LARGE as u64), "upload")
        );
        progress.done == 128 << 10
    };
    two.meanwhile(progress.shows(is_half_way)).await;
    two.world.matrix.stop_files_after(None);
    two.meanwhile(progress.ends()).await;
    let is_there = is_so(SendState::Sent, AttachmentState::Local);
    two.meanwhile(to_her.shows(&sent, is_there)).await;
}

/// It stays until the user has done something about it.
#[tokio::test]
async fn a_file_that_the_server_refuses_can_go_later() {
    use MessageAction::{Forward, Recall, SendNow};
    let two = Two::meet().await;
    let mut to_her = Pane::of(&two.hers, WindowStart::Latest).await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    let copies = Copies::new();
    two.world.server.set_file_limits(1000, 1000);
    let sent = two.hers.send(copies.file("计划.pdf", &[7; 2000])).await.unwrap();
    let has_failed = |view: &MessageView| {
        let error = view.sending.as_ref().and_then(|sending| match sending {
            SendState::Failed { error } => Some(error.code.as_str()),
            _ => None,
        });
        error == Some(USIR_MEDIA_QUOTA_EXCEEDED)
    };
    let shown = two.meanwhile(to_her.shows(&sent, has_failed)).await;
    assert_eq!(file_of(&shown).state, AttachmentState::Local);
    assert_eq!(shown.actions, [SendNow, Forward, Recall]);
    two.world.server.set_file_limits(5000, 5000);
    two.hers.send_now(sent.clone()).await.unwrap();
    two.meanwhile(to_her.shows(&sent, is(SendState::Sent))).await;
    assert_eq!(two.bob_gets(&mut to_him, 1).await.1, vec![7; 2000]);
}

/// Whoever has got a file can send it on without having looked at it, and the
/// others get the same.
#[tokio::test]
async fn what_somebody_has_got_goes_on() {
    let two = Two::meet().await;
    let mut to_her = Pane::of(&two.hers, WindowStart::Latest).await;
    let community_id = two.hers.place.community.id();
    let announcements = || ForwardTarget::Channel {
        community_id: community_id.clone(),
        key: "announcements".to_owned(),
    };
    let his = two.bob.channel(&community_id, "announcements").await;
    let mut to_him = Pane::of(&his, WindowStart::Latest).await;
    let copies = Copies::new();
    let image = |path| NewContent::Image {
        path,
        original: true,
        name: Some("Dot.GIF".to_owned()),
    };
    let voice = |path| NewContent::Voice {
        path,
        duration_ms: 1500,
        waveform: vec![0, 33, 100],
    };
    let file = |path| NewContent::File {
        path,
        name: "计划.pdf".to_owned(),
    };
    type Content = fn(String) -> NewContent;
    let all: [(&[u8], Content); 3] = [(DOT, image), (b"Hi", voice), (&[7; LARGE], file)];
    for (count, (bytes, content)) in (1..).zip(all) {
        let sent = two.his.send(plain(content(copies.of(bytes)))).await.unwrap();
        let items = two.meanwhile(to_her.items.shows(|items| items.len() == count));
        let came = last(&items.await).clone();
        assert_eq!(file_of(&came).state, AttachmentState::Remote);
        let goes = forward(&two.alice.phone.core, &two.hers, &came.message_id, announcements());
        two.meanwhile(goes).await.unwrap();
        let came = to_her.shows(&came.message_id, is_here).await;
        let (shown, there) = two.bob_gets_in(&his, &mut to_him, count).await;
        assert!((&shown.content, &there[..]) == (&came.content, bytes), "{shown:?}");

        // Bob may not write there, and nothing of it stays with him.
        let data = Path::new(&two.bob.phone.core.host.data_dir);
        let before = kept_in(data);
        let refused = forward(&two.bob.phone.core, &two.his, &sent, announcements()).await;
        assert_eq!(refused.unwrap_err().code, codes::M_FORBIDDEN);
        assert_eq!(kept_in(data), before);
    }
}

/// From a channel to a private chat, and from there to a channel.
#[tokio::test]
async fn what_somebody_has_got_goes_on_in_private() {
    let two = Two::meet().await;
    let chat_id = two.talk_in_private().await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    let hers = Chat::open(two.alice.phone.core.clone(), chat_id.clone()).await.unwrap();
    let mut to_her = Pane::of(&hers, WindowStart::Latest).await;
    let copies = Copies::new();
    let image = NewContent::Image {
        path: copies.of(DOT),
        original: true,
        name: Some("Dot.GIF".to_owned()),
    };
    two.hers.send(plain(image)).await.unwrap();
    let (there, _) = two.bob_gets(&mut to_him, 1).await;
    let private = ForwardTarget::Chat { chat_id };
    let goes = forward(&two.bob.phone.core, &two.his, &there.message_id, private);
    goes.await.unwrap();

    let is_image = |item: &TimelineItem| match item {
        TimelineItem::Message { message } => matches!(message.content, MessageContent::Image { .. }),
        _ => false,
    };
    let came = to_her.items.shows(|items| items.last().is_some_and(is_image));
    let came = last(&two.meanwhile(came).await).message_id.clone();
    let channel = ForwardTarget::Channel {
        community_id: two.hers.place.community.id(),
        key: two.hers.place.key.clone(),
    };
    let goes = forward(&two.alice.phone.core, &hers, &came, channel);
    two.meanwhile(goes).await.unwrap();
    assert_eq!(to_her.shows(&came, is_here).await.content, there.content);
    let (shown, file) = two.bob_gets(&mut to_him, 2).await;
    assert_eq!((shown.content, &file[..]), (there.content, DOT));
}

/// The user does not have to wait until the server has it.
#[tokio::test]
async fn an_own_file_goes_on_before_it_has_gone() {
    let two = Two::meet().await;
    let mut to_him = Pane::of(&two.his, WindowStart::Latest).await;
    two.alice_has_a_server(false).await;
    let sent = two.hers.send(Copies::new().file("a.txt", b"Hi")).await.unwrap();
    let here = ForwardTarget::Channel {
        community_id: two.hers.place.community.id(),
        key: two.hers.place.key.clone(),
    };
    forward(&two.alice.phone.core, &two.hers, &sent, here).await.unwrap();
    two.alice_has_a_server(true).await;
    two.meanwhile(to_him.items.shows(|items| items.len() == 2)).await;
    let (shown, file) = two.bob_gets(&mut to_him, 2).await;
    assert_eq!(
        (file_of(&shown).name.as_deref(), &file[..]),
        (Some("a.txt"), &b"Hi"[..])
    );
}

/// So that the app can say so before the user waits for a file that is too
/// large.
#[tokio::test]
async fn a_channel_says_how_large_a_file_can_be() {
    let two = Two::meet().await;
    let route = |max_bytes| FileRoute { path: None, max_bytes };
    let says = async || two.hers.file_route().await.unwrap();
    assert_eq!(says().await, route(Some(100 << 20)));
    two.world.server.set_info(|info| info.limits.file_bytes = None);
    two.meanwhile(async {
        while says().await != route(None) {
            tokio::task::yield_now().await;
        }
    })
    .await;
}
