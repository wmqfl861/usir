// SPDX-License-Identifier: AGPL-3.0-only

//! What a backup file holds of the conversations, as the pages show it.

use std::fs;
use std::time::Duration;

use futures::FutureExt as _;
use serde_json::{Value, json};
use tempfile::TempDir;
use usir_community::KeptCommunities;
use usir_core::SystemClock;
use usir_core::backup_files::BackupFile;
use usir_core::online::Connection;
use usir_testkit::platform::SeededRng;
use usir_types::archive::{ConversationRecord, FileRole, Mutation, RecalledBy, codes};
use usir_types::{Clock as _, ErrorKind, EventId, MessageId, Timestamp, UserId};

use super::*;
use crate::api::chats::PreviewKind;
use crate::api::community::CommunityRole;
use crate::api::conversation::{
    Conversation, ForwardTarget, GapState, MentionTarget, MessageContent, MessageView, TimelineNote, UnprovenReason,
    WindowEdge, WindowEdges,
};
use crate::backup::tests::{PASSWORD, change, direct_chat, put_file, talk};
use crate::conversation::files::Files;
use crate::conversation::tests::{Pane, png};
use crate::session::tests::{Phone, World};

mod samples;

/// A file that is open to be read, on a phone without an account.
struct Reader {
    phone: Phone,
    dir: TempDir,
    contents: Arc<FileArchive>,
}

impl Reader {
    /// Reads what `phone` has now.
    async fn of(world: &World, phone: &Phone) -> Self {
        Self::of_file(world, phone.writes_a_backup("a.usir").await).await
    }

    async fn of_file(world: &World, path: String) -> Self {
        let file = BackupFile::open(path.into(), PASSWORD).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let contents = file
            .read(dir.path(), Arc::new(SeededRng::new(3)), |_| Ok(()))
            .await
            .unwrap();
        Self {
            phone: world.phone().await,
            dir,
            contents: Arc::new(contents),
        }
    }

    async fn opens(&self, id: &ConversationId) -> Result<Arc<dyn Backend>, UsirError> {
        open(&self.phone.core, &self.contents, id.clone()).await
    }
}

/// How many archives of files there are in a data directory.
fn archives(dir: &TempDir) -> usize {
    fs::read_dir(dir.path().join("reading")).unwrap().count()
}

/// The conversation `id` with these messages in it, each sent by somebody and
/// with an ID, the time being its place.
async fn has(phone: &Phone, id: &ConversationId, kind: ConversationKind, messages: Vec<(&UserId, Value)>) {
    let present = phone.core.online.present().await.unwrap();
    let archive = present.archive().unwrap();
    let mut all = Vec::new();
    if archive.conversation(id).await.unwrap().is_none() {
        all.push(Mutation::PutConversation(ConversationRecord {
            id: id.clone(),
            kind,
            room_id: None,
            last_activity: Timestamp::from_millis(0),
            data: json!({}),
        }));
    }
    for (at, (sender, content)) in (1..).zip(messages) {
        all.push(Mutation::PutMessage(record(id, at, sender, content)));
    }
    archive.commit(all).await.unwrap();
}

/// The message `$at`.
fn record(id: &ConversationId, at: i64, sender: &UserId, content: Value) -> MessageRecord {
    let event = EventId::new(format!("${at}"));
    MessageRecord {
        conversation: id.clone(),
        id: MessageId::of_event(&event),
        sender: sender.clone(),
        timestamp: Timestamp::from_millis(at),
        event_id: Some(event),
        content,
    }
}

fn text(body: &str) -> Value {
    json!({ "msgtype": "m.text", "body": body })
}

/// Nobody can do anything with it, and nothing of it comes from the network.
fn leads_nowhere(view: &MessageView) {
    assert!(view.actions.is_empty() && view.sending.is_none(), "{view:?}");
    assert!(view.sender.as_ref().is_some_and(|sender| sender.avatar.is_none()));
}

#[tokio::test]
async fn a_chat_shows_as_it_was() {
    let world = World::new();
    let [alice, bob] = talk(&world).await;
    let [alice_id, bob_id] = [&alice, &bob].map(|phone| UserId::new(phone.core.user_id().unwrap()));
    let present = alice.core.online.present().await.unwrap();
    let archive = present.archive().unwrap();
    let chat = direct_chat(&**archive).await;
    let id = &chat.id;
    let answer = json!({ "msgtype": "m.text", "body": "Fine", "org.usir.dm": { "reply_to": "$1" } });
    let info = json!({ "size": 5, "mimetype": "application/pdf" });
    let file = json!({ "msgtype": "m.file", "body": "plan.pdf", "url": "mxc://peer.test/plan", "info": info });
    let messages = vec![
        (&bob_id, text("How are you?")),
        (&alice_id, answer),
        (&bob_id, file),
        (&bob_id, text("Oh")),
    ];
    has(&alice, id, ConversationKind::Direct, messages).await;
    let mut gone = record(id, 4, &bob_id, text("Oh"));
    gone.recall(RecalledBy::Sender);
    let mut unproven = record(id, 5, &alice_id, text("Hm"));
    assert!(unproven.mark_from_old_backup());
    let more = [gone, unproven].map(Mutation::PutMessage);
    archive.commit(more.into()).await.unwrap();

    let reader = Reader::of(&world, &alice).await;
    let page = reader.opens(id).await.unwrap();
    let state = ConversationState {
        no_send: Some(NoSendReason::Archive),
        unread: 0,
        unread_mentions: 0,
        mute: MuteState {
            muted: false,
            mentions: None,
        },
        may_mention_everyone: false,
        other_accounts: Vec::new(),
    };
    assert_eq!(page.state().collect::<Vec<_>>().await, [state]);
    for start in [WindowStart::Latest, WindowStart::FirstUnread, WindowStart::FirstMention] {
        let window = page.open_window(start).await.unwrap();
        let place = window.place();
        assert_eq!((&place.message_id, &place.first_unread), (&None, &None));
    }

    let mut pane = Pane::of(&*page, WindowStart::Latest).await;
    let hers = pane.shows("$1", |_| true).await;
    let peer = hers.sender.as_ref().unwrap();
    assert_eq!((hers.outgoing, peer.name.as_deref()), (false, Some("Bob")));
    let fine = pane.shows("$2", |_| true).await;
    let quoted = fine.quote.as_ref().unwrap().quoted.as_ref().unwrap();
    assert_eq!((fine.outgoing, quoted.text.as_deref()), (true, Some("How are you?")));
    let mut plan = pane.shows("$3", |_| true).await;
    assert_eq!(file_of(&mut plan.content).unwrap().state, AttachmentState::Gone);
    let gone = pane.shows("$4", |_| true).await;
    assert!(matches!(gone.content, MessageContent::Recalled { .. }));
    let unproven = pane.shows("$5", |_| true).await;
    assert_eq!(unproven.unproven, Some(UnprovenReason::OldBackup));
    for view in [&hers, &fine, &plan, &gone, &unproven] {
        leads_nowhere(view);
    }
    let items = pane.items.shows(|_| true).await;
    let has_started = |item: &TimelineItem| {
        matches!(
            item,
            TimelineItem::Note {
                note: TimelineNote::ChatStarted,
                ..
            }
        )
    };
    assert!(items.len() == 7 && items.iter().any(has_started), "{items:?}");
    let ends = WindowEdges {
        older: WindowEdge::End {
            start: Some(HistoryStart::Archive),
        },
        newer: WindowEdge::End { start: None },
    };
    pane.edges.shows(|edges| *edges == ends).await;

    let at = WindowStart::Message {
        message_id: "$1".to_owned(),
    };
    let window = page.open_window(at).await.unwrap();
    assert_eq!(window.place().message_id.as_deref(), Some("$1"));
    let page = Conversation::new(alice.core.clone(), page);
    let id_of = |n: i64| format!("${n}");
    let chat_id = id.to_string();
    let sent_on = page.forward(id_of(2), ForwardTarget::Chat { chat_id }).await;
    let taken_back = page.recall(id_of(2)).await;
    for answer in [sent_on, taken_back] {
        assert_eq!(answer.unwrap_err().kind, ErrorKind::Unsupported);
    }
}

/// What the backup has of the pictures, voice messages and files is there, and
/// the rest is gone: whoever wrote the file says where it could come from.
#[tokio::test]
async fn the_pictures_come_from_the_file() {
    let world = World::new();
    let [alice, bob] = talk(&world).await;
    let bob_id = UserId::new(bob.core.user_id().unwrap());
    let present = alice.core.online.present().await.unwrap();
    let archive = present.archive().unwrap();
    let chat = direct_chat(&**archive).await.id;
    let channel = ConversationId::of_channel(&RoomId::new("!books"));
    let (small, large) = (png(300, 200), [png(3000, 2000), vec![7; 300_000]].concat());
    let said = |kind: &str| {
        let info = json!({ "size": 5, "thumbnail_url": "mxc://peer.test/small", "thumbnail_info": { "size": 5 } });
        let mut content = json!({ "msgtype": kind, "body": "a", "url": "mxc://peer.test/a", "info": info });
        if kind == "m.audio" {
            content["org.matrix.msc3245.voice"] = json!({});
        }
        content
    };
    let kinds = ["m.image", "m.image", "m.image", "m.image", "m.audio", "m.file"];
    let files: [(i64, FileRole, &[u8]); 7] = [
        (1, FileRole::Picture, &large),
        (1, FileRole::Small, &small),
        (2, FileRole::Picture, &large),
        (3, FileRole::Small, &small),
        (5, FileRole::Voice, b"a voice"),
        (6, FileRole::Document, b""),
        (6, FileRole::Small, b"no picture"),
    ];
    for (id, kind) in [(&chat, ConversationKind::Direct), (&channel, ConversationKind::Channel)] {
        let messages = kinds.map(|kind| (&bob_id, said(kind)));
        has(&alice, id, kind, messages.into()).await;
        for (n, role, content) in files {
            put_file(&**archive, id, &MessageId::new(format!("${n}")), role, content).await;
        }
    }

    let reader = Reader::of(&world, &alice).await;
    // The app deletes its copy of the file.
    fs::remove_file(alice.file("a.usir")).unwrap();
    // Whatever becomes of the same files in an account.
    drop(present);
    alice.core.set_foreground(false);
    let rests = alice.core.online.rest_in_background();
    world.meanwhile(Duration::from_millis(100), rests).await;
    let not_here = Err(ErrorKind::NotFound);
    for id in [&chat, &channel] {
        let page = reader.opens(id).await.unwrap();
        let mut pane = Pane::of(&*page, WindowStart::Latest).await;
        let (here, gone) = (AttachmentState::Local, AttachmentState::Gone);
        for (n, state) in (1..).zip([&here, &here, &gone, &gone, &here, &here]) {
            let mut view = pane.shows(&format!("${n}"), |_| true).await;
            leads_nowhere(&view);
            assert_eq!(&file_of(&mut view.content).unwrap().state, state, "{n}");
        }
        let files = Files {
            core: &alice.core,
            conversation: page.conversation(),
            origin: page.origin(),
        };
        let mut progress = files.progress("$1".to_owned());
        assert_eq!(progress.next().now_or_never(), Some(None));

        let page = Conversation::new(reader.phone.core.clone(), page);
        let kind_of = |error: UsirError| error.kind;
        let neither = Err(ErrorKind::InvalidInput);
        // What the list shows, what the page of an image or the player gets, and
        // what the user can save.
        for (n, in_the_list, open, saved) in [
            (1, Ok(small.clone()), Ok(large.clone()), Ok(large.clone())),
            (2, not_here.clone(), Ok(large.clone()), Ok(large.clone())),
            (3, Ok(small.clone()), not_here.clone(), not_here.clone()),
            (4, not_here.clone(), not_here.clone(), not_here.clone()),
            (5, not_here.clone(), Ok(b"a voice".to_vec()), Ok(b"a voice".to_vec())),
            (6, not_here.clone(), neither, Ok(Vec::new())),
            (7, not_here.clone(), not_here.clone(), not_here.clone()),
        ] {
            let of = || format!("${n}");
            assert_eq!(page.thumbnail(of()).await.map_err(kind_of), in_the_list, "{n}");
            assert_eq!(page.media(of()).await.map_err(kind_of), open, "{n}");
            // Whatever is here is here, and nothing is on its way.
            assert_eq!(
                page.download(of()).await.map_err(kind_of),
                saved.clone().map(drop),
                "{n}"
            );
            page.cancel_download(of()).await.unwrap();
            let path = reader.dir.path().join("saved");
            let is_saved = page.export_attachment(of(), path.to_string_lossy().into_owned()).await;
            assert_eq!(is_saved.map_err(kind_of), saved.clone().map(drop), "{n}");
            assert_eq!(fs::read(&path).ok(), saved.clone().ok(), "{n}");
            if saved.is_ok() {
                fs::remove_file(path).unwrap();
            }
        }
    }
}

/// It stays, as nothing could bring it once more. The app says that it is
/// damaged.
#[tokio::test]
async fn a_damaged_picture_stays_damaged() {
    let world = World::new();
    let [alice, bob] = talk(&world).await;
    let bob_id = UserId::new(bob.core.user_id().unwrap());
    let present = alice.core.online.present().await.unwrap();
    let archive = present.archive().unwrap();
    let chat = direct_chat(&**archive).await.id;
    let picture = json!({ "msgtype": "m.image", "body": "a", "url": "mxc://peer.test/a" });
    has(&alice, &chat, ConversationKind::Direct, vec![(&bob_id, picture)]).await;
    let (id, content) = (MessageId::new("$1"), [png(300, 200), vec![7; 200_000]].concat());
    put_file(&**archive, &chat, &id, FileRole::Picture, &content).await;
    let path = alice.writes_a_backup("a.usir").await;
    let mut written = fs::read(&path).unwrap();
    let in_the_picture = written.len() - 100_000;
    written[in_the_picture] ^= 1;
    fs::write(&path, written).unwrap();

    let reader = Reader::of_file(&world, path).await;
    let page = reader.opens(&chat).await.unwrap();
    let page = Conversation::new(reader.phone.core.clone(), page);
    for _ in 0..2 {
        let damaged = page.media(id.to_string()).await.unwrap_err();
        assert_eq!(damaged.code, codes::FILE_DAMAGED);
        let not_small = page.thumbnail(id.to_string()).await.unwrap_err();
        assert_eq!(not_small.kind, ErrorKind::NotFound);
    }
}

/// The files that belong to an archive are there as long as a page shows it.
#[tokio::test]
async fn an_archive_goes_with_the_last_page() {
    let world = World::new();
    let [alice, bob] = talk(&world).await;
    let bob_id = UserId::new(bob.core.user_id().unwrap());
    let id = ConversationId::of_channel(&RoomId::new("!books"));
    let many = vec![(&bob_id, text("Hi")); 250];
    has(&alice, &id, ConversationKind::Channel, many).await;
    let reader = Reader::of(&world, &alice).await;
    let page = reader.opens(&id).await.unwrap();
    let Reader { phone, dir, contents } = reader;
    drop(contents);
    let mut pane = Pane::of(&*page, WindowStart::Latest).await;
    drop(page);
    pane.items.shows(|items| items.len() == 100).await;
    pane.window.load_older().await;
    pane.items.shows(|items| items.len() == 200).await;
    pane.window.load_older().await;
    let first = pane.shows("$1", |_| true).await;
    // Nobody knows the community, and so nobody in it.
    let sender = first.sender.unwrap();
    assert_eq!((sender.name, sender.role), (None, None));
    assert_eq!(archives(&dir), 1);
    drop((pane, phone));
    for _ in 0..2000 {
        if archives(&dir) == 0 {
            return;
        }
        SystemClock.sleep(Duration::from_millis(5)).await;
    }
    panic!("the archive is still there");
}

/// Whoever wrote the file says where the pictures are, and would learn that
/// somebody looks at it.
#[tokio::test]
async fn a_channel_shows_who_is_who_without_pictures() {
    let world = World::new();
    let [alice, bob] = talk(&world).await;
    let [alice_id, bob_id] = [&alice, &bob].map(|phone| UserId::new(phone.core.user_id().unwrap()));
    let (community, room) = alice.creates_a_community().await;
    let id = ConversationId::of_channel(&room);
    let mut to_alice = text("@all: look");
    to_alice["m.mentions"] = json!({ "user_ids": [], "room": true });
    let place = json!({ "start": 0, "end": 4, "room": true });
    to_alice["org.usir.mentions"] = json!({ "v": 1, "places": [place] });
    let mut answer = text("Where?");
    answer["m.relates_to"] = json!({ "m.in_reply_to": { "event_id": "$1" } });
    let messages = vec![
        (&alice_id, to_alice),
        (&alice_id, json!({ "org.usir.local": { "gap": "g" } })),
        (&bob_id, answer),
    ];
    has(&alice, &id, ConversationKind::Channel, messages).await;
    alice.auth.log_out(true).await.unwrap();
    // What worked for the login may still write what it knows of the
    // community.
    let mut connection = alice.core.online.connection();
    connection.wait_for(|now| *now == Connection::Idle).await.unwrap();
    let present = alice.core.online.present().await.unwrap();
    let archive = present.archive().unwrap();
    let key = format!("space/{}", community.space_id);
    let space = archive.record("community", &key).await.unwrap().unwrap();
    let mut space: Value = serde_json::from_slice(&space).unwrap();
    let picture = "mxc://peer.test/picture";
    space["space"]["members"][alice_id.as_str()]["avatar"] = picture.into();
    // How the phone keeps somebody who has written there.
    let person = json!({ "v": 1, "name": "小本", "avatar": picture });
    let of_person = format!("person/{}/{bob_id}", community.space_id);
    let with_pictures = [(key, space), (of_person, person)].map(|(key, value)| Mutation::SetRecord {
        module: "community".to_owned(),
        key,
        value: Some(serde_json::to_vec(&value).unwrap()),
    });
    archive.commit(with_pictures.into()).await.unwrap();

    let reader = Reader::of(&world, &alice).await;
    let kept = KeptCommunities::read(&**reader.contents.archive(), alice_id.clone())
        .await
        .unwrap();
    let [owner, member] = [&alice_id, &bob_id].map(|user| kept.sender(&community.space_id, user).unwrap());
    assert_eq!(
        [&owner, &member].map(|sender| sender.avatar.as_deref()),
        [Some(picture); 2]
    );
    let page = reader.opens(&id).await.unwrap();
    let mut pane = Pane::of(&*page, WindowStart::Latest).await;
    let look = pane.shows("$1", |_| true).await;
    leads_nowhere(&look);
    let sender = look.sender.unwrap();
    assert_eq!(
        (sender.name, sender.role),
        (owner.display_name, Some(CommunityRole::Owner))
    );
    let MessageContent::Text { mentions, .. } = look.content else {
        panic!("a text");
    };
    assert_eq!(mentions[0].target, MentionTarget::Everyone);
    let where_to = pane.shows("$3", |_| true).await;
    leads_nowhere(&where_to);
    let sender = where_to.sender.unwrap();
    assert_eq!((sender.name.as_deref(), sender.role), (Some("小本"), None));
    let quoted = where_to.quote.unwrap().quoted.unwrap();
    assert_eq!(
        (quoted.kind, quoted.text.as_deref()),
        (PreviewKind::Text, Some("@all: look"))
    );

    // What was missing then nobody fetches now.
    let gap = |state: GapState| TimelineItem::Gap {
        id: "$2".to_owned(),
        state,
    };
    let items = pane.items.shows(|items| items.len() == 3).await;
    assert_eq!(items[1], gap(GapState::Open));
    pane.window.fill_gap("$2".to_owned()).await;
    let is_refused = |item: &TimelineItem| match item {
        TimelineItem::Gap {
            state: GapState::Failed { error },
            ..
        } => error.kind == ErrorKind::Unsupported,
        _ => false,
    };
    pane.items.shows(|items| is_refused(&items[1])).await;
}

/// Anybody can have written the file, and anything can be in it.
#[tokio::test]
async fn no_message_keeps_the_others_from_the_user() {
    const MANY: i64 = 2000;
    let world = World::new();
    let [alice, _bob] = talk(&world).await;
    let alice_id = UserId::new(alice.core.user_id().unwrap());
    let (_, room) = alice.creates_a_community().await;
    let present = alice.core.online.present().await.unwrap();
    let chat = direct_chat(&**present.archive().unwrap()).await;
    let of_her = json!({ "start": 0, "end": 3, "user_id": alice_id });
    let whole = json!({
        "body": "Hi! 👋",
        "filename": "a.png",
        "url": "mxc://peer.test/a",
        "info": { "w": 640, "h": 480, "size": 5, "duration": 5, "mimetype": "image/png" },
        "org.matrix.msc3245.voice": {},
        "org.matrix.msc1767.audio": { "duration": 5, "waveform": [0, 1024] },
        "org.usir.dm": { "reply_to": "$1" },
        "m.relates_to": { "m.in_reply_to": { "event_id": "$1" } },
        "m.mentions": { "user_ids": [alice_id], "room": true },
        "org.usir.mentions": { "v": 1, "places": [of_her] },
        "org.usir.local": { "sent_at": 5, "stamp": "AAAAAAAAAAA", "doubt": "handed_over" },
    });
    let alone = [
        json!({ "org.usir.note": { "type": "peer_left" } }),
        json!({ "org.usir.recalled": "sender", "org.usir.unproven": "old_backup" }),
        json!({ "org.usir.local": { "gap": "g" } }),
        json!({ "org.usir.local": { "unreadable": "key_missing", "sealed": { "session_id": "s" } } }),
    ];
    let types = ["m.text", "m.image", "m.audio", "m.video", "m.file", "m.poll"];
    let rng = SeededRng::new(7);
    let channel = ConversationId::of_channel(&room);
    for (id, kind) in [
        (&chat.id, ConversationKind::Direct),
        (&channel, ConversationKind::Channel),
    ] {
        let contents = (0..MANY as usize).map(|round| {
            let mut content = match alone.get(round % 9) {
                Some(content) => content.clone(),
                None => whole.clone(),
            };
            if round % 9 >= alone.len() {
                content["msgtype"] = types[round % types.len()].into();
            }
            for _ in 0..round % 5 {
                change(&mut content, &rng);
            }
            (&alice_id, content)
        });
        has(&alice, id, kind, contents.collect()).await;
    }

    let reader = Reader::of(&world, &alice).await;
    for id in [&chat.id, &channel] {
        let page = reader.opens(id).await.unwrap();
        let mut shown = 0;
        // Each of these is a message.
        for at in (6..MANY).step_by(99) {
            let start = WindowStart::Message {
                message_id: format!("${at}"),
            };
            let mut pane = Pane::of(&*page, start).await;
            shown += pane.items.shows(|_| true).await.len();
        }
        // Not everything shows, such as a note that nobody knows.
        assert!(shown > 1000, "{shown}");
    }
}
