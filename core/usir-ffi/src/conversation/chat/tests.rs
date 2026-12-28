// SPDX-License-Identifier: AGPL-3.0-only

//! The private chats from what the app calls to what it shows of them, between
//! two phones.

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::json;
use usir_core::SystemClock;
use usir_core::online::Connection;
use usir_dm::codes::{IDENTITY_UNCONFIRMED, PEER_BLOCKED};
use usir_dm::delivery::{OutgoingStatus, Path};
use usir_dm::engine;
use usir_dm::events::PEER_RECORD;
use usir_types::archive::{Mutation, RecalledBy};
use usir_types::error::codes::{INVALID_INPUT, M_USER_SUSPENDED, NO_SESSION, NOT_FOUND, UNSUPPORTED};
use usir_types::matrix::SyncItem;
use usir_types::media::MediaUri;
use usir_types::signaling::event_types::OFFER;
use usir_types::{MatrixGateway, RoomId, Timestamp};

use super::*;
use crate::api::app::NetworkKind;
use crate::api::chats::{ChatState, ChatSummary, MessagePath, PreviewKind};
use crate::api::conversation::{
    AttachmentState, Mention, MentionTarget, NewContent, NewMessage, QuotedMessage, UnprovenReason, WindowEdge,
};
use crate::api::reports::{OperatorReport, OperatorReportTarget, ReportReason, ReportsApi};
use crate::api::security::{ContactRef, SecurityApi};
use crate::chats::tests::active_chat;
use crate::conversation::files::Files;
use crate::conversation::tests::Pane;
use crate::session::tests::chats::{by_id, request};
use crate::session::tests::{Phone, Screen, World};

/// Longer than anything that the engine does by itself while an app is open.
const STEP: Duration = Duration::from_millis(100);

/// Two phones that have a chat.
struct Two {
    world: World,
    alice: Phone,
    bob: Phone,
    id: String,
}

impl Two {
    /// Alice has asked Bob for a chat with "Hello", and he accepted, which
    /// both phones know.
    async fn talk() -> Self {
        let world = World::new();
        let (alice, bob) = (world.phone().await, world.phone().await);
        let a = alice.chats_as(&world, "alice@mail.test").await;
        let b = bob.chats_as(&world, "bob@mail.test").await;
        for (user, name) in [(a, "Alice"), (b.clone(), "Bob")] {
            world.matrix.set_global_name(&UserId::new(user), Some(name)).unwrap();
        }
        let asked = alice.chats().start_chat(request(by_id(&b), "Hello")).await;
        let two = Self {
            id: asked.unwrap(),
            world,
            alice,
            bob,
        };
        two.bob.list().shows(|list| !list.is_empty()).await;
        two.bob.chats().accept_request(two.id.clone(), false).await.unwrap();
        for phone in [&two.alice, &two.bob] {
            let mut list = phone.list();
            list.shows(|list| list[0].state == ChatState::Active).await;
        }
        two
    }

    async fn open(&self, phone: &Phone) -> Chat {
        Chat::open(phone.core.clone(), self.id.clone()).await.unwrap()
    }

    /// The chat on both phones, each with a window on the latest messages in
    /// which it has started.
    async fn opened(&self) -> [(Chat, Pane); 2] {
        let mut opened = Vec::new();
        for phone in [&self.alice, &self.bob] {
            let chat = self.open(phone).await;
            let mut pane = Pane::of(&chat, WindowStart::Latest).await;
            pane.items.shows(|items| items.len() == 2).await;
            opened.push((chat, pane));
        }
        opened.try_into().ok().unwrap()
    }

    /// Bob's phone is out of reach. With no page open yet this means that
    /// there will be no channel between the two before it comes back.
    async fn lose_bob(&self) {
        self.bob.core.set_network(NetworkKind::None);
        let mut connection = self.bob.core.online.connection();
        connection.wait_for(|now| *now == Connection::NoNetwork).await.unwrap();
    }

    /// Waits for `what` while the time goes on.
    async fn until<T>(&self, what: impl Future<Output = T>) -> T {
        self.world.meanwhile(STEP, what).await
    }

    async fn room(&self) -> RoomId {
        let id = ConversationId::new(&self.id);
        let chat = archive(&self.alice).await.conversation(&id).await.unwrap();
        chat.unwrap().room_id.unwrap()
    }

    /// Alice puts a recovery key aside. Gives it once the server has the
    /// record of who her peer is, which the key protects.
    async fn protected(&self) -> String {
        let security = SecurityApi::new(self.alice.core.clone());
        let secret = security.generate_recovery_key();
        security.set_recovery(secret.clone()).await.unwrap();
        let (matrix, room) = (matrix(&self.alice), self.room().await);
        for _ in 0..2000 {
            if matrix.room_account_data(&room, PEER_RECORD).await.unwrap().is_some() {
                return secret;
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        panic!("the server does not get the record");
    }

    /// Alice has another phone in place of the old one, and no backup: the
    /// recovery key opens what the server keeps for her.
    async fn restored(&self, recovery: String) -> Phone {
        let phone = self.world.phone().await;
        phone.log_in(&self.world, "alice@mail.test").await;
        phone.auth.complete_takeover().await.unwrap();
        let task = phone.backup().restore_from_server(Some(recovery)).await.unwrap();
        self.until(task.wait()).await.unwrap();
        phone
    }
}

fn matrix(phone: &Phone) -> Arc<dyn MatrixGateway> {
    phone.core.account.state().login.unwrap().device.matrix
}

async fn archive(phone: &Phone) -> Arc<SqlArchive> {
    let present = phone.core.online.present().await.unwrap();
    present.archive().unwrap().clone()
}

fn text(body: &str) -> MessageContent {
    MessageContent::Text {
        text: body.to_owned(),
        mentions: Vec::new(),
    }
}

fn write(body: &str) -> NewMessage {
    NewMessage {
        content: NewContent::Text {
            text: body.to_owned(),
            mentions: Vec::new(),
        },
        reply_to: None,
    }
}

fn code<T>(result: Result<T, UsirError>) -> String {
    result.err().expect("an error").code
}

fn waits(reason: WaitReason) -> SendState {
    SendState::Waiting { reason }
}

fn is(state: &SendState) -> impl Fn(&MessageView) -> bool + use<> {
    let state = Some(state.clone());
    move |view| view.sending == state
}

fn messages(items: &[TimelineItem]) -> Vec<&MessageView> {
    let messages = items.iter().filter_map(|item| match item {
        TimelineItem::Message { message } => Some(message),
        TimelineItem::Note { .. } | TimelineItem::Gap { .. } => None,
    });
    messages.collect()
}

#[tokio::test]
async fn what_the_two_say_shows_on_both_phones() {
    use MessageAction::{Forward, Quote as Answer, Recall, Report};
    let two = Two::talk().await;
    let [(hers, mut on_hers), (his, mut on_his)] = two.opened().await;
    // The note of the request is the first message.
    let items = on_hers.items.shows(|_| true).await;
    let note = messages(&items)[0].clone();
    let expected = MessageView {
        message_id: note.message_id.clone(),
        sender: Some(MessageSender {
            member_id: "me".to_owned(),
            name: None,
            avatar: None,
            role: None,
        }),
        outgoing: true,
        sent_at_ms: two.world.clock.now().as_millis(),
        content: text("Hello"),
        quote: None,
        mentions_me: false,
        unproven: None,
        deleted_by_operator: false,
        sending: Some(SendState::Delivered),
        path: Some(MessagePath::Server),
        actions: vec![Answer, Forward, Recall],
    };
    assert_eq!(note, expected);
    let TimelineItem::Note { id, at_ms, note: line } = &items[1] else {
        panic!("{items:?}");
    };
    assert!(*line == TimelineNote::ChatStarted && *at_ms > note.sent_at_ms);
    let from_her = Some(MessageSender {
        member_id: "peer".to_owned(),
        name: Some("Alice".to_owned()),
        avatar: None,
        role: None,
    });
    let items = on_his.items.shows(|_| true).await;
    let came = MessageView {
        sender: from_her,
        outgoing: false,
        sending: None,
        actions: vec![Answer, Forward, Report],
        ..expected
    };
    assert_eq!(*messages(&items)[0], came);

    let answer = NewMessage {
        reply_to: Some(note.message_id.clone()),
        ..write(" Hi! \n")
    };
    let hi = his.send(answer).await.unwrap();
    let quote = |sender_name: Option<&str>, outgoing| {
        Some(Quote {
            message_id: note.message_id.clone(),
            quoted: Some(QuotedMessage {
                sender_name: sender_name.map(str::to_owned),
                outgoing,
                kind: PreviewKind::Text,
                text: Some("Hello".to_owned()),
            }),
        })
    };
    let shown = two.until(on_hers.shows(&hi, |_| true)).await;
    assert_eq!((shown.content, shown.quote), (text("Hi!"), quote(None, true)));
    assert_eq!(shown.sender.unwrap().name.as_deref(), Some("Bob"));
    let own = two.until(on_his.shows(&hi, is(&SendState::Delivered))).await;
    assert_eq!((own.quote, own.path.is_some()), (quote(Some("Alice"), false), true));

    // What is taken back is so in the answers as well.
    hers.recall(note.message_id.clone()).await.unwrap();
    let is_gone = |view: &MessageView| {
        let quoted = view.quote.as_ref().unwrap().quoted.as_ref().unwrap();
        (quoted.kind, &quoted.text) == (PreviewKind::Recalled, &None)
    };
    for (pane, outgoing) in [(&mut on_hers, true), (&mut on_his, false)] {
        two.until(pane.shows(&hi, is_gone)).await;
        let by = crate::api::conversation::RecalledBy::Sender;
        // The answer can say so a moment before the message does.
        let is_recalled = |view: &MessageView| matches!(view.content, MessageContent::Recalled { .. });
        let gone = pane.shows(&note.message_id, is_recalled).await;
        assert_eq!(
            (gone.content, gone.outgoing),
            (MessageContent::Recalled { by }, outgoing)
        );
        assert_eq!(gone.actions, []);
    }
    // Neither is a message that anybody has.
    for nothing in [id.clone(), "nothing".to_owned()] {
        assert_eq!(code(his.message(&nothing).await), NOT_FOUND);
        assert_eq!(code(his.recall(nothing.clone()).await), NOT_FOUND);
        let there = WindowStart::Message { message_id: nothing };
        assert_eq!(code(his.open_window(there).await), NOT_FOUND);
    }
    assert_eq!(his.message(&hi).await.unwrap().id.as_str(), hi);
}

#[tokio::test]
async fn a_message_says_what_it_waits_for() {
    use MessageAction::{AllowServer, Forward, Quote as Answer, Recall};
    let two = Two::talk().await;
    two.lose_bob().await;
    let hers = two.open(&two.alice).await;
    let mut pane = Pane::of(&hers, WindowStart::Latest).await;
    let mut state = Screen::of(hers.state());
    let api = two.alice.chats();
    api.set_never_server(two.id.clone(), Some(true)).await.unwrap();

    let psst = hers.send(write("Psst")).await.unwrap();
    let asks = two.until(pane.shows(&psst, is(&SendState::AsksForServer))).await;
    assert_eq!((asks.path, asks.actions), (None, vec![AllowServer, Recall]));
    hers.answer_server_question(psst.clone(), false).await.unwrap();
    let kept = pane.shows(&psst, is(&waits(WaitReason::MyChoice))).await;
    assert_eq!(kept.actions, [AllowServer, Recall]);
    hers.answer_server_question(psst.clone(), true).await.unwrap();
    let sent = two.until(pane.shows(&psst, is(&SendState::Sent))).await;
    assert_eq!(
        (sent.path, sent.actions),
        (Some(MessagePath::Server), vec![Answer, Forward, Recall])
    );

    // Without the network nothing goes.
    two.alice.core.set_network(NetworkKind::None);
    let [first, second] = [hers.send(write("Oh")), hers.send(write("Are you there?"))];
    let (first, second) = (first.await.unwrap(), second.await.unwrap());
    let offline = waits(WaitReason::Network);
    let waiting = pane.shows(&first, is(&offline)).await;
    assert_eq!((waiting.path, waiting.actions), (None, vec![Recall]));
    // One that never left goes away without a trace.
    hers.recall(first.clone()).await.unwrap();
    pane.items
        .shows(|items| messages(items).iter().all(|message| message.message_id != first))
        .await;

    api.block_peer(two.id.clone()).await.unwrap();
    let error = |view: &MessageView| match &view.sending {
        Some(SendState::Failed { error }) => Some(error.code.clone()),
        _ => None,
    };
    // It goes by itself once they are not blocked any more.
    let is_kept = |view: &MessageView| error(view).is_some() && view.actions == [Recall];
    let failed = pane.shows(&second, is_kept).await;
    assert_eq!(error(&failed).unwrap(), PEER_BLOCKED);
    let blocked = state.shows(|state| state.no_send.is_some()).await;
    assert_eq!(blocked.no_send, Some(NoSendReason::PeerBlocked));
    assert_eq!(code(hers.send(write("No")).await), PEER_BLOCKED);
    api.unblock_peer(two.id.clone()).await.unwrap();
    pane.shows(&second, is(&offline)).await;
    state.shows(|state| state.no_send.is_none()).await;
    for phone in [&two.alice, &two.bob] {
        phone.core.set_network(NetworkKind::Wifi);
    }
    let mut paths = Vec::new();
    for id in [psst, second] {
        let came = two.until(pane.shows(&id, is(&SendState::Delivered))).await;
        paths.push(came.path);
    }
    assert_eq!(paths, [Some(MessagePath::Server), Some(MessagePath::Direct)]);
}

#[tokio::test]
async fn a_chat_says_what_is_unread() {
    let two = Two::talk().await;
    let (hers, his) = (two.open(&two.alice).await, two.open(&two.bob).await);
    let mut state = Screen::of(his.state());
    let nothing = ConversationState {
        no_send: None,
        unread: 0,
        unread_mentions: 0,
        mute: MuteState {
            muted: false,
            mentions: None,
        },
        may_mention_everyone: false,
        other_accounts: Vec::new(),
    };
    assert_eq!(state.shows(|_| true).await, nothing);
    let unread = |unread| ConversationState {
        unread,
        ..nothing.clone()
    };
    let mut sent = Vec::new();
    for body in ["1", "2", "3"] {
        sent.push(hers.send(write(body)).await.unwrap());
        let count = sent.len() as u32;
        let now = two.until(state.shows(|state| state.unread == count)).await;
        assert_eq!(now, unread(count));
        // What he writes himself he need not read.
        his.send(write("Yes")).await.unwrap();
    }
    let place = async |start| {
        let window = his.open_window(start).await.unwrap();
        let place = window.place().clone();
        (place.message_id, place.first_unread)
    };
    let first = Some(sent[0].clone());
    assert_eq!(place(WindowStart::FirstUnread).await, (first.clone(), first.clone()));

    // Nor one that she takes back.
    hers.recall(sent[1].clone()).await.unwrap();
    two.until(state.shows(|state| state.unread == 2)).await;
    assert_eq!(place(WindowStart::Latest).await, (None, first));
    his.mark_read(sent[0].clone()).await.unwrap();
    assert_eq!(state.shows(|state| state.unread < 2).await, unread(1));
    // Nor what is no message: that she left.
    two.alice.chats().delete_chat(two.id.clone()).await.unwrap();
    two.until(state.shows(|state| state.no_send.is_some())).await;
    let last = Some(sent[2].clone());
    assert_eq!(place(WindowStart::FirstMention).await, (last.clone(), last));
    his.mark_read(sent[2].clone()).await.unwrap();
    state.shows(|state| state.unread == 0).await;
    assert_eq!(place(WindowStart::FirstUnread).await, (None, None));
    assert_eq!(code(his.mark_read("nothing".to_owned()).await), NOT_FOUND);
}

#[tokio::test]
async fn whoever_does_not_belong_in_the_room_is_named() {
    let two = Two::talk().await;
    two.lose_bob().await;
    let third = two.world.phone().await;
    let user = third.chats_as(&two.world, "mallory@mail.test").await;
    let hers = two.open(&two.alice).await;
    let mut state = Screen::of(hers.state());
    let room = RoomId::new(two.id.strip_prefix("dm/").unwrap());
    two.world
        .matrix
        .set_global_name(&UserId::new(&user), Some("Bob"))
        .unwrap();
    two.world.matrix.force_join(&room, &UserId::new(&user)).unwrap();
    // The gateway tells of it with what comes next.
    hers.send(write("Hi")).await.unwrap();
    let now = two.until(state.shows(|state| !state.other_accounts.is_empty())).await;
    let mallory = RoomAccount {
        user_id: user,
        name: Some("Bob".to_owned()),
    };
    assert_eq!((now.other_accounts, now.no_send), (vec![mallory], None));

    let login = third.core.account.state().login.unwrap();
    login.device.matrix.leave(&room).await.unwrap();
    // The engine looks again whenever the user opens the chat.
    let _again = two.open(&two.alice).await;
    state.shows(|state| state.other_accounts.is_empty()).await;
}

#[tokio::test]
async fn a_chat_that_is_over_stays_to_be_read_until_it_is_deleted() {
    let two = Two::talk().await;
    let [(hers, mut pane), (his, _)] = two.opened().await;
    let mut state = Screen::of(hers.state());
    let draft = Draft {
        text: "See you ".to_owned(),
        mentions: Vec::new(),
        reply_to: None,
    };
    assert_eq!(hers.draft().await.unwrap(), None);
    hers.save_draft(Some(draft.clone())).await.unwrap();
    assert_eq!(hers.draft().await.unwrap(), Some(draft.clone()));
    assert_eq!(his.draft().await.unwrap(), None);

    two.bob.chats().delete_chat(two.id.clone()).await.unwrap();
    let is_over = |state: &ConversationState| state.no_send == Some(NoSendReason::ChatNotActive);
    state.shows(is_over).await;
    let items = pane.items.shows(|items| items.len() == 3).await;
    let left = matches!(&items[2], TimelineItem::Note { note, .. } if *note == TimelineNote::PeerLeft);
    assert!(left, "{items:?}");
    let note = messages(&items)[0].message_id.clone();
    let stays = pane.shows(&note, |view| view.actions.len() == 2).await;
    assert_eq!(stays.actions, [MessageAction::Forward, MessageAction::Recall]);
    let mut his_state = Screen::of(his.state());
    his_state.shows(is_over).await;

    // Of one that the user deletes nothing stays, on no page.
    two.alice.chats().delete_chat(two.id.clone()).await.unwrap();
    pane.items.shows(Vec::is_empty).await;
    assert_eq!(state.shows(is_over).await.unread, 0);
    assert_eq!(code(hers.save_draft(Some(draft)).await), NOT_FOUND);
    assert_eq!(hers.draft().await.unwrap(), None);
    assert_eq!(code(hers.send(write("Hey")).await), NOT_FOUND);
    assert_eq!(code(hers.set_muted(true).await), NOT_FOUND);
    let again = Chat::open(two.alice.core.clone(), two.id.clone()).await;
    assert_eq!(code(again), NOT_FOUND);
}

/// That shows at once, whether or not the server is there.
#[tokio::test]
async fn a_chat_is_muted_on_its_page_and_in_the_list() {
    let two = Two::talk().await;
    let (hers, his) = (two.open(&two.alice).await, two.open(&two.bob).await);
    let (mut state, mut list) = (Screen::of(hers.state()), two.alice.list());
    let is = |muted| MuteState { muted, mentions: None };
    state.shows(|state| state.mute == is(false)).await;
    two.world.server.set_reachable(false);
    for muted in [true, false, true] {
        hers.set_muted(muted).await.unwrap();
        state.shows(|state| state.mute == is(muted)).await;
        list.shows(|list| list[0].muted == muted).await;
    }
    // It is hers alone.
    assert_eq!(Screen::of(his.state()).shows(|_| true).await.mute, is(false));

    // Whoever may only read the chats sees it as well.
    two.alice.core.account.log_out(true).await.unwrap();
    let is_over = |state: &ConversationState| state.no_send == Some(NoSendReason::AccountReadOnly);
    assert_eq!(state.shows(is_over).await.mute, is(true));
    assert_eq!(code(hers.set_muted(false).await), NO_SESSION);
}

/// What went through the servers comes from there, as in a channel. What came
/// straight from the peer's phone is nowhere else.
#[tokio::test]
async fn a_file_comes_from_the_servers() {
    let two = Two::talk().await;
    let [(hers, mut pane), _] = two.opened().await;
    let bob = UserId::new(two.bob.core.user_id().unwrap());
    let uri = "mxc://peer.test/plan";
    let server = &two.world.matrix;
    server.put_file(&MediaUri::parse(uri).unwrap(), b"a plan");
    for (id, uri) in [("plan", Some(uri)), ("photo", None)] {
        let came = MessageRecord {
            conversation: ConversationId::new(&two.id),
            id: MessageId::new(id),
            sender: bob.clone(),
            timestamp: two.world.clock.now(),
            event_id: None,
            content: json!({ "msgtype": "m.file", "body": id, "url": uri }),
        };
        archive(&two.alice)
            .await
            .commit(vec![Mutation::PutMessage(came)])
            .await
            .unwrap();
    }
    let is = |state: AttachmentState| move |view: &MessageView| matches!(&view.content, MessageContent::File { file } if file.state == state);
    pane.shows("photo", is(AttachmentState::Gone)).await;
    pane.shows("plan", is(AttachmentState::Remote)).await;

    let files = Files {
        core: &two.alice.core,
        conversation: hers.conversation(),
        backup: None,
    };
    server.stop_files_after(Some(0));
    files.download("plan".to_owned()).await.unwrap();
    pane.shows("plan", is(AttachmentState::Transferring)).await;
    server.stop_files_after(None);
    pane.shows("plan", is(AttachmentState::Local)).await;
    two.alice.auth.log_out(true).await.unwrap();
    let is_read_only = |view: &MessageView| view.actions.is_empty() && is(AttachmentState::Local)(view);
    pane.shows("plan", is_read_only).await;
}

#[tokio::test]
async fn a_chat_stays_to_be_read_after_the_login() {
    let two = Two::talk().await;
    let [(hers, mut pane), (his, _)] = two.opened().await;
    let mut state = Screen::of(hers.state());
    let hi = his.send(write("Hi")).await.unwrap();
    two.until(pane.shows(&hi, |_| true)).await;
    let unsent = hers.send(write("Oh")).await.unwrap();
    pane.shows(&unsent, |_| true).await;

    two.alice.auth.log_out(true).await.unwrap();
    let read_only = Some(NoSendReason::AccountReadOnly);
    state.shows(|state| state.no_send == read_only).await;
    let kept = pane.shows(&hi, |view| view.actions.is_empty()).await;
    assert_eq!(kept.sender.unwrap().name.as_deref(), Some("Bob"));
    let own = pane.shows(&unsent, |view| view.actions.is_empty()).await;
    assert_ne!(own.sending, Some(SendState::Sending), "nobody sends it");
    // A page that opens now shows the same.
    let again = two.open(&two.alice).await;
    let mut anew = Pane::of(&again, WindowStart::Latest).await;
    let items = pane.items.shows(|_| true).await;
    assert_eq!(anew.items.shows(|_| true).await, items);
    assert_eq!(Screen::of(again.state()).shows(|_| true).await.no_send, read_only);
    assert!(again.message(&hi).await.is_ok());
    assert_eq!(again.draft().await.unwrap(), None);
    // She has not seen what he wrote. Now she has.
    assert_eq!(Screen::of(again.state()).shows(|_| true).await.unread, 1);
    again.mark_read(hi.clone()).await.unwrap();
    state.shows(|state| state.unread == 0).await;
    for refused in [
        again.recall(unsent.clone()).await,
        again.save_draft(None).await,
        again.send(write("Hey")).await.map(drop),
    ] {
        assert_eq!(code(refused), NO_SESSION);
    }

    two.alice.auth.log_out(false).await.unwrap();
    state
        .shows(|state| state.no_send == Some(NoSendReason::ChatNotActive))
        .await;
    assert_eq!(code(again.open_window(WindowStart::Latest).await), NO_SESSION);
    let again = Chat::open(two.alice.core.clone(), two.id.clone()).await;
    assert_eq!(code(again), NO_SESSION);
}

/// The operator of her server suspends Alice's account.
#[tokio::test]
async fn a_suspended_account_reads_and_takes_back() {
    let two = Two::talk().await;
    // Without a channel between the two everything goes through the servers.
    two.lose_bob().await;
    let hers = two.open(&two.alice).await;
    let (mut state, mut pane) = (Screen::of(hers.state()), Pane::of(&hers, WindowStart::Latest).await);
    let items = pane.items.shows(|items| items.len() == 2).await;
    let note = messages(&items)[0].clone();
    assert_eq!(note.actions.len(), 3);
    let alice = UserId::new(two.alice.core.user_id().unwrap());
    two.world.suspend(&alice, true);
    // Her phone does not know that yet.
    let unsent = hers.send(write("Oh")).await.unwrap();

    let read_only = Some(NoSendReason::AccountReadOnly);
    two.until(state.shows(|state| state.no_send == read_only)).await;
    let failed = SendState::Failed {
        error: UsirError::suspended(),
    };
    let is_kept = |view: &MessageView| is(&failed)(view) && view.actions == [MessageAction::Recall];
    pane.shows(&unsent, is_kept).await;
    for refused in [
        hers.send(write("Hey")).await.map(drop),
        hers.send_now(unsent.clone()).await,
    ] {
        assert_eq!(code(refused), M_USER_SUSPENDED);
    }
    // What he writes comes, and she can still take back what she said.
    two.bob.core.set_network(NetworkKind::Wifi);
    let his = two.open(&two.bob).await;
    let mut on_his = Pane::of(&his, WindowStart::Latest).await;
    let there = his.send(write("Are you there?")).await.unwrap();
    two.until(pane.shows(&there, |view| view.actions.is_empty())).await;
    let shown = pane.shows(&note.message_id, |view| view.actions.len() == 1).await;
    assert_eq!(shown.actions, [MessageAction::Recall]);
    hers.recall(note.message_id.clone()).await.unwrap();
    let is_gone = |view: &MessageView| matches!(view.content, MessageContent::Recalled { .. });
    two.until(on_his.shows(&note.message_id, is_gone)).await;

    two.world.suspend(&alice, false);
    // The phone asks only every few minutes.
    let is_over = state.shows(|state| state.no_send.is_none());
    two.world.meanwhile(Duration::from_secs(5), is_over).await;
    two.until(on_his.shows(&unsent, |view| view.content == text("Oh")))
        .await;
    two.until(pane.shows(&there, |view| view.actions.len() == 3)).await;
}

/// A new phone has only what the server keeps. The record there says who the
/// peer is, so nobody has to ask the user.
#[tokio::test]
async fn a_chat_from_the_server_goes_on() {
    let two = Two::talk().await;
    let recovery = two.protected().await;
    let phone = two.restored(recovery).await;
    let list = phone.list().shows(|list| !list.is_empty()).await;
    let ChatSummary { peer_name, alerts, .. } = &list[0];
    assert_eq!((peer_name.as_deref(), &alerts[..]), (Some("Bob"), &[][..]));
    let page = two.open(&phone).await;
    let state = Screen::of(page.state()).shows(|_| true).await;
    assert_eq!((state.no_send, state.other_accounts), (None, Vec::new()));

    let his = two.open(&two.bob).await;
    let mut pane = Pane::of(&his, WindowStart::Latest).await;
    let back = page.send(write("I am back")).await.unwrap();
    let came = two.until(pane.shows(&back, |_| true)).await;
    assert_eq!(came.content, text("I am back"));
}

/// The key backup opens what the two have said in the last days. It does not
/// say who wrote that.
#[tokio::test]
async fn a_new_phone_shows_what_was_said_before() {
    use MessageAction::{Forward, Quote as Answer, Recall, Report};
    let two = Two::talk().await;
    let recovery = two.protected().await;
    // Each one is away when the other one writes.
    let mut left = Vec::new();
    for (writer, reader) in [(&two.alice, &two.bob), (&two.bob, &two.alice)] {
        reader.core.set_network(NetworkKind::None);
        let mut connection = reader.core.online.connection();
        connection.wait_for(|now| *now == Connection::NoNetwork).await.unwrap();
        let page = two.open(writer).await;
        let id = page.send(write("Are you there?")).await.unwrap();
        let mut pane = Pane::of(&page, WindowStart::Latest).await;
        two.until(pane.shows(&id, is(&SendState::Sent))).await;
        drop((page, pane));
        reader.core.set_network(NetworkKind::Wifi);
        let mut pane = Pane::of(&two.open(reader).await, WindowStart::Latest).await;
        two.until(pane.shows(&id, |_| true)).await;
        left.push(id);
    }
    let user = UserId::new(two.alice.core.user_id().unwrap());
    let has_both = async {
        while two.world.matrix.key_backup(&user, None).unwrap().count < 2 {
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
    };
    two.until(has_both).await;

    let phone = two.restored(recovery).await;
    phone.list().shows(|list| !list.is_empty()).await;
    let mut pane = Pane::of(&two.open(&phone).await, WindowStart::Latest).await;
    let through_server = Some(MessagePath::Server);
    let ways = [
        (Some(SendState::Sent), vec![Answer, Forward, Recall]),
        (None, vec![Answer, Forward, Report]),
    ];
    for (id, (sending, actions)) in left.iter().zip(ways) {
        let shown = two.until(pane.shows(id, |_| true)).await;
        assert_eq!(shown.content, text("Are you there?"));
        assert_eq!(shown.unproven, Some(UnprovenReason::HandedOver));
        assert_eq!((shown.sending, shown.path), (sending, through_server));
        assert_eq!(shown.actions, actions);
    }
    assert_eq!(phone.list().shows(|_| true).await[0].unread_count, 0);
}

/// The same with a record that nobody can read, and with an account in the
/// room that does not belong there.
#[tokio::test]
async fn the_user_says_who_the_peer_of_a_chat_from_the_server_is() {
    let two = Two::talk().await;
    let (mallory, room) = (two.world.phone().await, two.room().await);
    let third = mallory.chats_as(&two.world, "mallory@mail.test").await;
    two.world.matrix.force_join(&room, &UserId::new(&third)).unwrap();
    let recovery = two.protected().await;
    let old = matrix(&two.alice);
    old.set_room_account_data(&room, PEER_RECORD, json!({})).await.unwrap();
    let phone = two.restored(recovery).await;

    let choose = ChatAlert::PeerChoiceNeeded;
    let mut list = phone.list();
    let shown = list.shows(|list| !list.is_empty()).await;
    let summary = &shown[0];
    assert_eq!((&summary.chat_id, &summary.alerts), (&two.id, &vec![choose]));
    assert_eq!((&summary.peer_name, &summary.peer_user_id), (&None, &None));
    let page = two.open(&phone).await;
    let mut states = Screen::of(page.state());
    let state = states.shows(|_| true).await;
    assert_eq!(state.no_send, Some(NoSendReason::ChatAlert { alert: choose }));
    let accounts = |state: ConversationState| state.other_accounts.into_iter().map(|account| account.user_id);
    let him = two.bob.core.user_id().unwrap();
    let all = BTreeSet::from([him.clone(), third.clone()]);
    assert_eq!(accounts(state).collect::<BTreeSet<_>>(), all);

    // The app can do nothing about a peer that nobody has named.
    let (chats, security) = (phone.chats(), SecurityApi::new(phone.core.clone()));
    let contact = ContactRef::Chat {
        chat_id: two.id.clone(),
    };
    let report = OperatorReport {
        target: OperatorReportTarget::Chat {
            chat_id: two.id.clone(),
            message_ids: Vec::new(),
            note: false,
        },
        reason: ReportReason::Harassment,
        comment: None,
        forward: false,
    };
    for refused in [
        chats.block_peer(two.id.clone()).await,
        security.contact_identity(contact.clone(), None).await.map(drop),
        security.confirm_contact(contact, String::new()).await.map(drop),
        ReportsApi::new(phone.core.clone()).submit(report).await.map(drop),
    ] {
        assert_eq!(code(refused), IDENTITY_UNCONFIRMED);
    }
    chats.unblock_peer(two.id.clone()).await.unwrap();
    assert_eq!(code(page.choose_peer("@nobody:here".to_owned()).await), NOT_FOUND);

    page.choose_peer(him.clone()).await.unwrap();
    let state = states.shows(|state| state.no_send.is_none()).await;
    assert!(accounts(state).eq([third]));
    let shown = list.shows(|list| list[0].peer_user_id.as_ref() == Some(&him)).await;
    let ChatSummary { peer_name, alerts, .. } = &shown[0];
    let expected = (Some("Bob"), &[ChatAlert::ExtraAccount][..]);
    assert_eq!((peer_name.as_deref(), &alerts[..]), expected);
    chats.block_peer(two.id.clone()).await.unwrap();
}

/// The phone of the peer hears from this one for as long as the page is open.
#[tokio::test]
async fn a_page_that_is_closed_calls_nobody() {
    let two = Two::talk().await;
    two.lose_bob().await;
    let his = two.bob.core.account.state().login.unwrap().device.matrix;
    let calls = async || {
        let items = his.sync_once(Duration::ZERO).await.unwrap();
        let is_offer = |item: &&SyncItem| matches!(item, SyncItem::ToDevice(event) if event.event_type == OFFER);
        items.iter().filter(is_offer).count()
    };
    let step = Duration::from_millis(500);
    let page = two.open(&two.alice).await;
    // One at once, and the next half a minute later.
    let two_calls = async {
        let mut came = 0;
        while came < 2 {
            came += calls().await;
            SystemClock.sleep(Duration::from_millis(1)).await;
        }
    };
    two.world.meanwhile(step, two_calls).await;
    drop(page);
    // Another one would come after a minute.
    let since = two.world.clock.now();
    let two_minutes = async {
        while two.world.clock.now().saturating_duration_since(since) < Duration::from_secs(120) {
            SystemClock.sleep(Duration::from_millis(1)).await;
        }
    };
    two.world.meanwhile(step, two_minutes).await;
    assert_eq!(calls().await, 0);
}

#[test]
fn the_app_says_what_keeps_the_user_from_sending() {
    use engine::ChatAlert::{ExtraAccount, IdentityChanged, IdentityUpdating, PeerChoiceNeeded, PeerUnconfirmed};
    use engine::ChatState::{Active, PeerLeft};
    let asks = |alert| Some(NoSendReason::ChatAlert { alert });
    for (blocked, state, alerts, reason) in [
        (false, Active, vec![], None),
        // The messages wait for the other one, a moment.
        (false, Active, vec![ExtraAccount, IdentityUpdating], None),
        (
            false,
            Active,
            vec![ExtraAccount, IdentityChanged],
            asks(ChatAlert::IdentityChanged),
        ),
        (
            false,
            Active,
            vec![ExtraAccount, PeerUnconfirmed],
            asks(ChatAlert::PeerUnconfirmed),
        ),
        (false, Active, vec![PeerChoiceNeeded], asks(ChatAlert::PeerChoiceNeeded)),
        (
            false,
            PeerLeft,
            vec![IdentityChanged],
            Some(NoSendReason::ChatNotActive),
        ),
        (true, PeerLeft, vec![IdentityChanged], Some(NoSendReason::PeerBlocked)),
    ] {
        let chat = ChatView {
            blocked,
            state,
            alerts,
            ..active_chat()
        };
        assert_eq!(no_send(&chat), reason, "{chat:?}");
    }
}

#[test]
fn the_app_says_how_far_a_message_is() {
    use OutgoingState::{Delivered, FromBackup, NotReceived, Pending, Sent, Transferring};
    let waits_for = |what| Some(Progress::Waits(what));
    for (kept, progress, goes, shown) in [
        (None, None, true, SendState::Sent),
        (Some(Sent), None, true, SendState::Sent),
        (Some(NotReceived), None, true, SendState::NotReceived),
        (Some(Pending), None, true, SendState::Sending),
        // It goes once somebody is logged in.
        (Some(Pending), None, false, waits(WaitReason::Network)),
        // The peer has it already, but not its file.
        (Some(Transferring), None, true, SendState::Sending),
        (Some(Transferring), None, false, waits(WaitReason::Network)),
        // This one does not, before the user says so.
        (Some(FromBackup), None, true, waits(WaitReason::FromBackup)),
        (Some(FromBackup), None, false, waits(WaitReason::FromBackup)),
        (
            Some(FromBackup),
            waits_for(WaitsFor::FromBackup),
            true,
            waits(WaitReason::FromBackup),
        ),
        // The engine knows better, except when it has come.
        (
            Some(Pending),
            waits_for(WaitsFor::PeerChoice),
            true,
            waits(WaitReason::PeerChoice),
        ),
        (Some(Pending), Some(Progress::NotReceived), true, SendState::NotReceived),
        (Some(Delivered), Some(Progress::Sent), true, SendState::Delivered),
    ] {
        let recalled = sending(true, kept, progress.clone(), goes);
        assert_eq!(sending(false, kept, progress, goes), shown);
        // What was taken back waits for nothing any more.
        let came = kept == Some(Delivered);
        assert_eq!(recalled, if came { SendState::Delivered } else { SendState::Sent });
    }
}

#[test]
fn the_app_offers_what_the_user_can_do_with_a_message() {
    use MessageAction::{AllowServer, Forward, Quote as Answer, Recall, Report, SendNow};
    let failed = SendState::Failed {
        error: UsirError::unsupported(""),
    };
    let gone = [Answer, Forward, Recall];
    for (sending, may) in [
        (None, &[Answer, Forward, Report][..]),
        (Some(SendState::Sent), &gone),
        (Some(SendState::Delivered), &gone),
        (Some(SendState::NotReceived), &gone),
        (Some(SendState::Sending), &[Recall]),
        (Some(waits(WaitReason::Network)), &[Recall]),
        (Some(waits(WaitReason::MyChoice)), &[AllowServer, Recall]),
        (Some(SendState::AsksForServer), &[AllowServer, Recall]),
        (Some(waits(WaitReason::FromBackup)), &[SendNow, Recall]),
        (Some(failed), &[SendNow, Recall]),
    ] {
        let offered = |says: &MessageContent, may_send| actions(says, sending.as_ref(), may_send);
        let without = |others: &[MessageAction]| {
            let left = may.iter().filter(|action| !others.contains(action));
            left.copied().collect::<Vec<_>>()
        };
        assert_eq!(offered(&text("Hi"), true), may, "{sending:?}");
        assert_eq!(offered(&text("Hi"), false), without(&[Answer, SendNow]), "{sending:?}");
        // Nobody knows what one from a later version says.
        let unknown = offered(&MessageContent::Unknown, true);
        assert_eq!(unknown, without(&[Answer, Forward, Report]), "{sending:?}");
        let by = crate::api::conversation::RecalledBy::Sender;
        assert_eq!(offered(&MessageContent::Recalled { by }, true), []);
    }
}

/// What comes from elsewhere than the engine of this phone.
#[tokio::test]
async fn what_this_phone_cannot_vouch_for_says_so() {
    let two = Two::talk().await;
    let [(hers, mut pane), _] = two.opened().await;
    let (chat, him) = (
        ConversationId::new(&two.id),
        UserId::new(two.bob.core.user_id().unwrap()),
    );
    let archive = archive(&two.alice).await;
    let note = messages(&pane.items.shows(|_| true).await)[0].message_id.clone();
    let line = |id: &str, note: Value| MessageRecord {
        conversation: chat.clone(),
        id: MessageId::new(id),
        sender: him.clone(),
        timestamp: Timestamp::from_millis(i64::MAX - 1),
        event_id: None,
        content: json!({ "org.usir.note": note }),
    };
    let mut old = MessageRecord {
        content: json!({ "msgtype": "m.text", "body": "Then", DM_KEY: { "reply_to": note } }),
        ..line("old", Value::Null)
    };
    assert!(old.mark_from_old_backup());
    let mut unheard = MessageRecord {
        content: json!({ "msgtype": "m.text", "body": "?", DM_KEY: { "reply_to": "over" } }),
        ..line("unheard", Value::Null)
    };
    unheard.recall(RecalledBy::Sender);
    // Taken back while nobody knew whether the server had it.
    let mut own = MessageRecord {
        sender: UserId::new(two.alice.core.user_id().unwrap()),
        ..line("own", Value::Null)
    };
    own.recall(RecalledBy::Sender);
    let status = OutgoingStatus {
        state: OutgoingState::Pending,
        paths: BTreeSet::from([Path::Server]),
        events: Vec::new(),
    };
    let status = Mutation::SetRecord {
        module: RECORD_MODULE.to_owned(),
        key: Delivery::outgoing_key(&chat, &own.id),
        value: Some(serde_json::to_vec(&status).unwrap()),
    };
    let records = vec![
        line("later", json!({ "type": "of a later version" })),
        old,
        MessageRecord {
            content: json!({ "msgtype": "m.text", "body": "Now", DM_KEY: { "reply_to": "later" } }),
            ..line("now", Value::Null)
        },
        unheard,
        own,
    ];
    let records = records.into_iter().map(Mutation::PutMessage);
    archive.commit(records.chain([status]).collect()).await.unwrap();

    let old = pane.shows("old", |_| true).await;
    assert_eq!(old.unproven, Some(UnprovenReason::OldBackup));
    assert_eq!(old.quote.unwrap().quoted.unwrap().text.as_deref(), Some("Hello"));
    // A line is nothing that anybody answers.
    let now = pane.shows("now", |_| true).await;
    let nothing = Quote {
        message_id: "later".to_owned(),
        quoted: None,
    };
    assert_eq!((now.unproven, now.quote), (None, Some(nothing)));
    let gone = pane.shows("unheard", |_| true).await;
    assert_eq!((gone.quote, gone.actions), (None, Vec::new()));
    // It waits for nothing any more.
    let own = pane.shows("own", |_| true).await;
    let shown = (own.sending, own.path, own.actions);
    assert_eq!(shown, (Some(SendState::Sent), Some(MessagePath::Server), Vec::new()));
    // Nor does one show that this version does not know.
    let items = pane.items.shows(|items| items.len() >= 6).await;
    assert_eq!(items.len(), 6, "{items:?}");

    // Which message shows anew when a record changes.
    let shown = hers.now().await.unwrap();
    let id = MessageId::new("now");
    let elsewhere = ConversationId::new("dm/!elsewhere");
    let about = |module: &str, key: String| {
        let module = module.to_owned();
        shown.about(&ArchiveChange::RecordChanged { module, key })
    };
    for key in [
        Delivery::outgoing_key(&chat, &id),
        Delivery::incoming_key(&chat, &id, Path::Direct),
    ] {
        assert_eq!(about("others", key.clone()), Anew::Nothing);
        assert_eq!(about(RECORD_MODULE, key), Anew::Message(id.clone()));
    }
    let other = Delivery::outgoing_key(&elsewhere, &id);
    assert_eq!(about(RECORD_MODULE, other), Anew::Nothing);
    assert_eq!(about(RECORD_MODULE, Delivery::record_key(&chat)), Anew::Nothing);

    // The beginning is here as long as the line is that says so.
    let mut edges = Vec::new();
    for start in [true, false] {
        if !start {
            let gone = Mutation::DeleteMessage {
                conversation: chat.clone(),
                id: Delivery::started_id(),
            };
            archive.commit(vec![gone]).await.unwrap();
        }
        let mut pane = Pane::of(&hers, WindowStart::Latest).await;
        edges.push(pane.edges.shows(|_| true).await.older);
    }
    let end = |reason| WindowEdge::End { start: Some(reason) };
    assert_eq!(edges, [end(HistoryStart::Beginning), end(HistoryStart::Deleted)]);
}

#[tokio::test]
async fn only_what_the_app_can_send_goes() {
    let two = Two::talk().await;
    let [(hers, _), _] = two.opened().await;
    let mention = Mention {
        start: 0,
        end: 4,
        target: MentionTarget::Everyone,
    };
    let to_all = NewContent::Text {
        text: "@all".to_owned(),
        mentions: vec![mention],
    };
    let to_all = NewMessage {
        content: to_all,
        reply_to: None,
    };
    for message in [to_all, write(" ")] {
        assert_eq!(code(hers.send(message).await), INVALID_INPUT);
    }
    assert_eq!(code(hers.set_mention_alerts(true).await), UNSUPPORTED);
    assert_eq!(code(hers.delete("1".to_owned()).await), UNSUPPORTED);
}
