// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use futures::FutureExt;
use serde_json::json;
use tempfile::TempDir;
use tokio::runtime::Builder;
use usir_dm::delivery::{DM_KEY, MSG};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::clock::ManualClock;
use usir_types::archive::{MessageRecord, Mutation, RecalledBy};
use usir_types::{JoinMode, MasterKey, MessageId, Timestamp};

use super::*;
use crate::stand_in::{
    CHANNEL, CHAT, LEFT, OWNER, PEER as BOB, SPACE, USER as ME, channel, chat as chat_with, record, show_all,
};

/// Whom the app does not know, only the server.
const CAROL: &str = "@carol:a.usir.test";
/// The ID of the message in the chat.
const MESSAGE: &str = "0190a0c0-0000-7000-8000-000000000001";
const LIMIT: Duration = Duration::from_secs(25);

/// A phone with what the app left on it, and what its server says.
struct Phone {
    kept: Vec<Mutation>,
    language: Option<Language>,
    /// The answer to the question for the event; there is never one for
    /// `None`.
    answer: Option<Result<RoomEvent>>,
    /// Of which event the server tells.
    event: EventId,
    closed: Arc<AtomicBool>,
    /// Where the archive would be.
    dir: TempDir,
}

struct Reader {
    answer: Option<Result<RoomEvent>>,
    closed: Arc<AtomicBool>,
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl EventReader for Reader {
    async fn event(&self, _room: &RoomId, _event: &EventId, _rule: &KeyRule) -> Result<RoomEvent> {
        match &self.answer {
            Some(answer) => answer.clone(),
            None => futures::future::pending().await,
        }
    }

    async fn member_name(&self, _room: &RoomId, user: &UserId) -> Result<Option<String>> {
        match user.as_str() {
            CAROL => Ok(Some("Carol".to_owned())),
            _ => Err(UsirError::internal(
                "the server is asked only for whom the app does not know",
            )),
        }
    }
}

impl Phone {
    fn new(kept: impl IntoIterator<Item = Mutation>, answer: impl Into<Option<Result<RoomEvent>>>) -> Self {
        Self {
            kept: kept.into_iter().collect(),
            language: None,
            answer: answer.into(),
            event: "$event".into(),
            closed: Arc::default(),
            dir: tempfile::tempdir().unwrap(),
        }
    }

    /// One whose user wants to see everything in the notifications.
    fn showing_all(mut self) -> Self {
        self.kept.push(show_all());
        self
    }

    async fn app(&self) -> Result<Option<AppData>> {
        let archive = MemoryArchive::new();
        archive.commit(self.kept.clone()).await?;
        let reader = Reader {
            answer: self.answer.clone(),
            closed: Arc::clone(&self.closed),
        };
        Ok(Some(AppData {
            me: ME.into(),
            language: self.language,
            archive: Some(Kept {
                archive: Box::new(archive),
                announced: Announced::beside(self.dir.path()),
                key: Zeroizing::new([7; 32]),
            }),
            reader: async move { Ok(Box::new(reader) as Box<dyn EventReader>) }.boxed(),
        }))
    }

    /// The notice for the event that the server has, or for one in the chat.
    fn notice(&self) -> Notice {
        let room = match &self.answer {
            Some(Ok(event)) => event.room_id.clone(),
            _ => CHAT.into(),
        };
        notice_of(self.app(), &room, &self.event)
    }

    fn outcome(&self) -> Outcome {
        self.notice().outcome
    }

    /// The number on the icon, and that of the notification.
    fn unread(&self) -> (u32, u32) {
        let unread = self.notice().unread.expect("the archive is there");
        (unread.badge, unread.number)
    }
}

fn notice_of(app: impl Future<Output = Result<Option<AppData>>>, room: &RoomId, event: &EventId) -> Notice {
    let clock = ManualClock::default();
    let runtime = Builder::new_current_thread().build().unwrap();
    runtime.block_on(notice(app, &clock, room, event, LIMIT))
}

fn at(millis: i64) -> Timestamp {
    Timestamp::from_millis(millis)
}

fn setting(name: &str, value: Value) -> Mutation {
    Mutation::SetSetting {
        key: format!("privacy.{name}"),
        value: Some(value),
    }
}

fn chat() -> Mutation {
    chat_with(json!({}))
}

fn chat_id() -> ConversationId {
    ConversationId::of_direct_chat(&CHAT.into())
}

fn channel_id() -> ConversationId {
    ConversationId::of_channel(&CHANNEL.into())
}

/// Somebody of the community whose messages the phone has.
fn person(user: &str, name: &str) -> Mutation {
    record(
        "community",
        format!("person/{SPACE}/{user}"),
        &json!({ "v": 1, "name": name }),
    )
}

fn signed(master_key: Option<&str>) -> EventEncryption {
    EventEncryption::Decrypted {
        sender_device: Some("PHONE".into()),
        sender_master_key: master_key.map(MasterKey::new),
        room_key: "session".into(),
    }
}

fn event(room: &str, sender: &str, event_type: &str, content: Value, encryption: EventEncryption) -> RoomEvent {
    RoomEvent {
        room_id: room.into(),
        event_id: "$event".into(),
        sender: sender.into(),
        event_type: event_type.to_owned(),
        state_key: None,
        origin_server_ts: at(10),
        content,
        encryption,
        replaces: None,
        sent_as: None,
    }
}

fn text(body: &str) -> Value {
    json!({ "msgtype": "m.text", "body": body })
}

/// A message of the chat, with the fields for its delivery.
fn of_chat(mut content: Value) -> RoomEvent {
    content[DM_KEY] = json!({ "v": 1, "id": MESSAGE, "seq": 1, "epoch": 1, "clock": 1 });
    event(CHAT, BOB, MSG, content, signed(Some("bob's")))
}

/// One that this phone cannot read yet.
fn sealed() -> RoomEvent {
    RoomEvent {
        encryption: EventEncryption::UnableToDecrypt,
        ..of_chat(text("hello"))
    }
}

/// A message of the channel, which only the people of the community can read.
fn of_channel(sender: &str, content: Value) -> RoomEvent {
    event(CHANNEL, sender, "m.room.message", content, signed(Some("whoever's")))
}

/// The message `id` as the archive has it.
fn kept(conversation: ConversationId, id: &str, sender: &str, timestamp: i64) -> MessageRecord {
    MessageRecord {
        conversation,
        id: MessageId::new(id),
        sender: sender.into(),
        timestamp: at(timestamp),
        event_id: Some("$event".into()),
        content: text("hello"),
    }
}

fn unread(conversation: ConversationId, count: u32) -> Mutation {
    Mutation::SetUnread { conversation, count }
}

fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

#[test]
fn shows_only_the_name_of_the_conversation_at_first() {
    let phone = Phone::new([chat()], Ok(of_chat(text("hello"))));
    let name = |title, community| Text {
        title: some(title),
        community,
        ..Text::default()
    };
    let expected = Notice {
        outcome: Outcome::Read,
        is_news: true,
        unread: Some(Unread { badge: 1, number: 1 }),
        text: name("Bob", None),
    };
    assert!(phone.notice() == expected);

    let phone = Phone::new(channel(JoinMode::Approval), Ok(of_channel(CAROL, text("hello"))));
    let text = name("Garden", some("Birds"));
    assert!(phone.notice() == Notice { text, ..expected });
}

#[test]
fn shows_who_wrote_what_when_the_user_wants_it() {
    let notice = Phone::new([chat()], Ok(of_chat(text("hello")))).showing_all().notice();
    let expected = Text {
        title: some("Bob"),
        kind: Kind::Text,
        text: some("hello"),
        ..Text::default()
    };
    assert!(notice.outcome == Outcome::Read && notice.text == expected);

    // The app knows bob; for carol it takes the server. Nobody knows dave.
    let known = || channel(JoinMode::Invite).into_iter().chain([person(BOB, "Bobby")]);
    for (sender, name) in [
        (BOB, some("Bobby")),
        (CAROL, some("Carol")),
        ("@dave:a.usir.test", None),
    ] {
        let phone = Phone::new(known(), Ok(of_channel(sender, text("hello")))).showing_all();
        let expected = Text {
            title: some("Garden"),
            community: some("Birds"),
            sender: name,
            ..expected.clone()
        };
        assert!(phone.notice().text == expected, "{sender}");
    }
}

#[test]
fn says_what_kind_of_message_it_is() {
    for (content, kind, text) in [
        (json!({ "msgtype": "m.image", "body": "me.jpg" }), Kind::Image, None),
        (
            json!({ "msgtype": "m.audio", "body": "voice.ogg", "org.matrix.msc3245.voice": {} }),
            Kind::Voice,
            None,
        ),
        (json!({ "msgtype": "m.video", "body": "me.mp4" }), Kind::Video, None),
        (
            json!({ "msgtype": "m.file", "body": "plan.pdf" }),
            Kind::File,
            some("plan.pdf"),
        ),
        (json!({ "msgtype": "m.text", "body": "  \n" }), Kind::Message, None),
        // It must not look as if Bob had said something, too.
        (
            json!({ "msgtype": "m.text", "body": "hello\n\nBob:\u{202e} 你好" }),
            Kind::Text,
            some("hello Bob: 你好"),
        ),
        // One of a later version. In a chat it would be none at all.
        (json!({ "msgtype": "m.location", "body": "here" }), Kind::Message, None),
    ] {
        let is_known = content["msgtype"] != "m.location";
        let in_channel = Phone::new(channel(JoinMode::Approval), Ok(of_channel(CAROL, content.clone())));
        let in_chat = Phone::new([chat()], Ok(of_chat(content)));
        for (phone, is_news) in [(in_channel, true), (in_chat, is_known)] {
            let notice = phone.showing_all().notice();
            assert_eq!(notice.is_news, is_news);
            assert_eq!((notice.text.kind, &notice.text.text), (kind, &text));
        }
    }
}

/// Only for a chat that is going on, of its peer, and unless the user turned
/// it off. What the message says does not matter, it is in the clear.
#[test]
fn a_nudge_is_from_the_peer_of_a_chat() {
    let nudge = |room, sender| {
        Ok(event(
            room,
            sender,
            NUDGE,
            json!({ "body": "x" }),
            EventEncryption::Plain,
        ))
    };
    let phone = Phone::new([chat()], nudge(CHAT, BOB));
    let expected = Text {
        title: some("Bob"),
        kind: Kind::Nudge,
        ..Text::default()
    };
    let notice = phone.notice();
    assert!(notice.outcome == Outcome::Read && notice.text == expected);

    let off = setting("accept_nudges", json!(false));
    let left = chat_with(json!({ "state": "peer_left" }));
    for (kept, nudge) in [
        (vec![chat(), off], nudge(CHAT, BOB)),
        (vec![left], nudge(CHAT, BOB)),
        (vec![chat()], nudge(CHAT, ME)),
        (channel(JoinMode::Open).into(), nudge(CHANNEL, BOB)),
    ] {
        let notice = Phone::new(kept, nudge).notice();
        assert!(notice.outcome == Outcome::NoNews && !notice.is_news && notice.text == Text::default());
    }
}

#[test]
fn does_not_take_the_servers_word_for_the_sender() {
    // The device is not signed by the registered identity, or the message
    // came in the clear.
    let mut message = of_chat(text("hello"));
    for encryption in [EventEncryption::Plain, signed(None), signed(Some("made up"))] {
        message.encryption = encryption;
        let notice = Phone::new([chat()], Ok(message.clone())).showing_all().notice();
        let expected = Text {
            title: some("Bob"),
            ..Text::default()
        };
        assert!(notice.outcome == Outcome::NotVouched && notice.is_news && notice.text == expected);
    }
    // Somebody else in the chat.
    message.sender = CAROL.into();
    message.encryption = signed(Some("bob's"));
    assert_eq!(Phone::new([chat()], Ok(message)).outcome(), Outcome::NotVouched);

    let mut message = of_channel(BOB, text("hello"));
    for encryption in [EventEncryption::Plain, signed(None)] {
        message.encryption = encryption;
        let phone = Phone::new(channel(JoinMode::Approval), Ok(message.clone()));
        assert_eq!(phone.outcome(), Outcome::NotVouched);
    }
    // Nobody vouches for anything where everybody may come in, and the app
    // writes nothing encrypted there.
    let phone = Phone::new(channel(JoinMode::Open), Ok(message.clone()));
    assert_eq!(phone.outcome(), Outcome::NotVouched);
    message.encryption = EventEncryption::Plain;
    let phone = Phone::new(channel(JoinMode::Open), Ok(message));
    assert_eq!(phone.outcome(), Outcome::Read);
}

#[test]
fn what_the_user_has_seen_or_does_not_want_is_no_news() {
    let in_chat = || Ok(of_chat(text("hello")));
    let in_channel = || Ok(of_channel(BOB, text("hello")));
    let mut own = of_chat(text("hello"));
    own.sender = ME.into();
    let put = Mutation::PutMessage;
    let mut recalled = kept(chat_id(), MESSAGE, BOB, 10);
    recalled.recall(RecalledBy::Sender);
    let read = kept(channel_id(), "$event", BOB, 5);
    let blocked = record(
        "dm",
        format!("block/{BOB}"),
        &json!({ "id": "1", "user": BOB, "shown": true, "since": 0 }),
    );
    let with = |more: Vec<Mutation>| channel(JoinMode::Approval).into_iter().chain(more).collect::<Vec<_>>();
    for (what, kept, answer, is_news) in [
        (
            "seen",
            vec![chat(), put(kept(chat_id(), MESSAGE, BOB, 10))],
            in_chat(),
            false,
        ),
        (
            // It came over a direct connection.
            "there and not seen",
            vec![chat(), put(kept(chat_id(), MESSAGE, BOB, 10)), unread(chat_id(), 1)],
            in_chat(),
            true,
        ),
        (
            "taken back",
            vec![chat(), put(recalled), unread(chat_id(), 1)],
            in_chat(),
            false,
        ),
        ("blocked", vec![chat(), blocked.clone()], in_chat(), false),
        (
            "blocked instead of confirmed",
            vec![chat_with(json!({ "registration": null })), blocked],
            in_chat(),
            false,
        ),
        ("seen in a channel", with(vec![put(read)]), in_channel(), false),
        (
            "after what was seen",
            with(vec![put(kept(channel_id(), "$event", BOB, 6))]),
            in_channel(),
            true,
        ),
        ("their own", vec![chat()], Ok(own), false),
        (
            "their own in a channel",
            with(vec![]),
            Ok(of_channel(ME, text("hello"))),
            false,
        ),
    ] {
        let notice = Phone::new(kept, answer).showing_all().notice();
        let outcome = match is_news {
            true => Outcome::Read,
            false => Outcome::NoNews,
        };
        assert_eq!((notice.outcome, notice.is_news), (outcome, is_news), "{what}");
        assert_eq!(notice.text == Text::default(), !is_news, "{what}");
    }

    // Something that is no message.
    let mut other = of_channel(BOB, json!({ "msgtype": "m.text", "body": "hello" }));
    other.event_type = "m.reaction".to_owned();
    let phone = Phone::new(channel(JoinMode::Approval), Ok(other));
    assert_eq!(phone.outcome(), Outcome::NoNews);
    let mut other = of_chat(text("hello"));
    other.event_type = "org.usir.dm.other".to_owned();
    assert_eq!(Phone::new([chat()], Ok(other)).outcome(), Outcome::NoNews);
}

/// The server may not have heard of it yet, or it asks the phone about more
/// than it has to.
#[test]
fn what_the_user_has_muted_is_no_news() {
    let quiet = |room: &str, how: &str| record("notices", format!("quiet/{room}"), &json!({ "quiet": how }));
    let mut mention = text("hello");
    mention["m.mentions"] = json!({ "user_ids": [ME] });
    let (news, mention) = (
        || Ok(of_channel(BOB, text("hello"))),
        || Ok(of_channel(BOB, mention.clone())),
    );
    let mut unreadable = of_channel(BOB, text("hello"));
    unreadable.encryption = EventEncryption::UnableToDecrypt;
    let phone = |room: &str, how: &str, answer: Result<RoomEvent>| {
        let known = [chat()].into_iter().chain(channel(JoinMode::Approval));
        let messages = [unread(chat_id(), 5), unread(channel_id(), 2), quiet(room, how)];
        Phone::new(known.chain(messages), answer).showing_all()
    };
    for (what, phone, outcome, badge) in [
        (
            "a muted chat",
            phone(CHAT, "all", Ok(of_chat(text("hello")))),
            Outcome::NoNews,
            2,
        ),
        ("another one", phone(CHAT, "all", news()), Outcome::Read, 3),
        (
            "a muted channel",
            phone(CHANNEL, "but_mentions", news()),
            Outcome::NoNews,
            5,
        ),
        // It calls the user, but it is not more to read than the app shows.
        ("a mention", phone(CHANNEL, "but_mentions", mention()), Outcome::Read, 5),
        ("unwanted", phone(CHANNEL, "all", mention()), Outcome::NoNews, 5),
        // The server told of it, so it is probably a mention.
        (
            "cannot be read yet",
            phone(CHANNEL, "but_mentions", Ok(unreadable)),
            Outcome::NoKey,
            5,
        ),
        // Only the channels of a community are conversations.
        ("only the community", phone(SPACE, "all", news()), Outcome::Read, 8),
    ] {
        let notice = phone.notice();
        assert_eq!(notice.outcome, outcome, "{what}");
        assert_eq!(notice.is_news, outcome != Outcome::NoNews, "{what}");
        assert_eq!(notice.text == Text::default(), !notice.is_news, "{what}");
        assert_eq!(notice.unread.unwrap().badge, badge, "{what}");
    }

    // The server is not even asked for the message of a muted chat.
    let mut unasked = phone(CHAT, "all", Ok(sealed()));
    unasked.answer = None;
    assert_eq!(unasked.outcome(), Outcome::NoNews);
}

#[test]
fn says_why_there_is_nothing_to_show() {
    let notice = Phone::new([chat()], Ok(sealed())).showing_all().notice();
    assert_eq!((notice.outcome, notice.is_news), (Outcome::NoKey, true));
    assert_eq!(notice.text.title, some("Bob"));

    for (kind, expected) in [
        (ErrorKind::Network, Outcome::NoServer),
        (ErrorKind::Unavailable, Outcome::NoServer),
        (ErrorKind::RateLimited, Outcome::NoServer),
        (ErrorKind::Unauthorized, Outcome::LoggedOut),
        (ErrorKind::NotFound, Outcome::NoEvent),
        (ErrorKind::Forbidden, Outcome::NoEvent),
        (ErrorKind::Conflict, Outcome::AppFirst),
        (ErrorKind::InvalidInput, Outcome::Failed),
        (ErrorKind::Internal, Outcome::Failed),
    ] {
        let error = UsirError::new(kind, "M_CODE", "for the test");
        let notice = Phone::new([chat()], Err(error)).notice();
        assert_eq!(notice.outcome, expected, "{kind:?}");
        // Whatever it was about is gone, and with it the name.
        let is_news = expected != Outcome::NoEvent;
        assert_eq!((notice.is_news, notice.text.title.is_some()), (is_news, is_news));
    }
}

#[test]
fn knows_only_what_the_app_left() {
    let (chat_room, id) = (CHAT.into(), "$event".into());
    let nobody = notice_of(async { Ok(None) }, &chat_room, &id);
    assert_eq!((nobody.outcome, nobody.is_news), (Outcome::NotSetUp, true));
    let locked = UsirError::new(ErrorKind::Unavailable, LOCKED, "for the test");
    let locked = notice_of(async { Err(locked) }, &chat_room, &id);
    assert_eq!((locked.outcome, locked.is_news), (Outcome::Locked, true));

    let phone = Phone::new([chat()], None);
    let updated = async {
        let app = phone.app().await?;
        Ok(app.map(|app| AppData { archive: None, ..app }))
    };
    let updated = notice_of(updated, &chat_room, &id);
    assert_eq!((updated.outcome, updated.unread), (Outcome::AppFirst, None));
    assert_eq!(
        notice_of(phone.app(), &"!other:a.usir.test".into(), &id).outcome,
        Outcome::NotSetUp
    );

    // A request that the user has not accepted, a chat whose peer they have
    // not confirmed, and a room that this phone has not seen to be the chat's.
    for changes in [
        json!({ "state": "incoming" }),
        json!({ "registration": null }),
        json!({ "room_checked": false }),
    ] {
        let phone = Phone::new([chat_with(changes)], Ok(of_chat(text("hello"))));
        let notice = phone.notice();
        assert!(notice.outcome == Outcome::NotSetUp && notice.text == Text::default());
    }
}

/// As the app shows them.
#[test]
fn the_names_of_conversations() {
    let source = json!({ "server_name": "a.usir.test", "space_id": SPACE });
    let through_community = json!({ "source": source, "at": 0 });
    for (changes, title) in [
        (json!({ "display_name": null }), some(BOB)),
        (json!({ "display_name": "\u{202e}\n", "name": "Bobby" }), some(BOB)),
        (json!({ "display_name": "Bob\u{202e}\n" }), some("Bob")),
        (json!({ "display_name": "Bo".repeat(80) }), Some("Bo".repeat(50))),
        // Of somebody from a community the app shows no account.
        (
            json!({ "state": "requested", "request": through_community, "name": "Bobby" }),
            some("Bobby"),
        ),
        (json!({ "state": "requested", "request": through_community }), None),
    ] {
        let phone = Phone::new([chat_with(changes.clone())], Ok(sealed()));
        let notice = phone.notice();
        assert_eq!(
            (notice.outcome, notice.text.title),
            (Outcome::NoKey, title),
            "{changes}"
        );
    }

    // A channel that the community has no more.
    let mut kept = channel(JoinMode::Approval);
    let Mutation::SetRecord { value, .. } = &mut kept[0] else {
        panic!("the community");
    };
    let mut community: Value = serde_json::from_slice(value.as_deref().unwrap()).unwrap();
    community["space"]["channels"] = json!([]);
    *value = Some(community.to_string().into_bytes());
    let text = Phone::new(kept, Ok(of_channel(BOB, text("hello")))).notice().text;
    assert_eq!((text.title, text.community), (some("Birds"), None));
}

/// The number on the icon is that of the app and of what the app does not have
/// yet.
#[test]
fn a_message_counts_once_whether_or_not_the_app_has_it() {
    let messages = [unread(chat_id(), 3), unread(channel_id(), 2)];
    let known = [chat()].into_iter().chain(channel(JoinMode::Approval)).chain(messages);
    let mut phone = Phone::new(known, Ok(of_chat(text("hello"))));
    for _ in 0..2 {
        assert_eq!(phone.unread(), (6, 4));
    }
    let mut another = of_channel(CAROL, text("hello"));
    another.event_id = "$another".into();
    phone.answer = Some(Ok(another));
    phone.event = "$another".into();
    assert_eq!(phone.unread(), (7, 3));
    // Once the app has it, it is one of those that the app counts.
    for (conversation, id) in [(chat_id(), MESSAGE), (channel_id(), "$another")] {
        let mut kept = kept(conversation, id, CAROL, 10);
        kept.event_id = Some("$third".into());
        phone.kept.push(Mutation::PutMessage(kept));
    }
    phone.event = "$third".into();
    assert_eq!(phone.unread(), (7, 3));

    let app = |answer| Phone::new([chat(), unread(chat_id(), 1)], answer);
    let refused = |kind| Err(UsirError::new(kind, "M_CODE", "for the test"));
    let nudge = event(CHAT, BOB, NUDGE, json!({}), EventEncryption::Plain);
    for (what, answer, expected) in [
        ("cannot be read yet", Ok(sealed()), (2, 2)),
        ("cannot be fetched", refused(ErrorKind::Network), (2, 2)),
        ("is gone", refused(ErrorKind::NotFound), (1, 1)),
        ("does not come for this login", refused(ErrorKind::Unauthorized), (1, 1)),
        ("is no message", Ok(nudge), (1, 1)),
    ] {
        assert_eq!(app(answer).unread(), expected, "{what}");
    }
    // The first message of a chat that the app does not know yet.
    let phone = Phone::new([], Ok(of_chat(text("hello"))));
    assert_eq!((phone.outcome(), phone.unread()), (Outcome::NotSetUp, (1, 1)));
}

#[test]
fn a_message_can_mention_the_user() {
    let to = |mentions: Value| {
        let mut content = text("hello");
        content["m.mentions"] = mentions;
        content
    };
    let known = || channel(JoinMode::Approval).into_iter().chain([unread(channel_id(), 2)]);
    let (me, everyone) = (json!({ "user_ids": [BOB, ME] }), json!({ "room": true }));
    for (sender, mentions, is_mentioned) in [
        (BOB, me.clone(), true),
        (BOB, json!({ "user_ids": [CAROL] }), false),
        (BOB, json!({}), false),
        // Only those who run the community reach everyone, while they are in it.
        (OWNER, everyone.clone(), true),
        (LEFT, everyone.clone(), false),
        (BOB, everyone, false),
    ] {
        let phone = Phone::new(known(), Ok(of_channel(sender, to(mentions.clone()))));
        let notice = phone.notice();
        assert_eq!(notice.text.mentions_me, is_mentioned, "{sender}: {mentions}");
        // The user sees that much without the preview.
        assert_eq!((notice.text.kind, notice.text.sender), (Kind::Message, None));
        // Another notification has the others.
        let number = if is_mentioned { 1 } else { 3 };
        assert_eq!(phone.unread(), (3, number));
    }

    let phone = Phone::new([chat()], Ok(of_chat(to(me.clone()))));
    assert!(!phone.notice().text.mentions_me);
    // Whoever the server says it is cannot call the user.
    let mut made_up = of_channel(BOB, to(me));
    made_up.encryption = signed(None);
    let notice = Phone::new(known(), Ok(made_up)).notice();
    assert!(notice.outcome == Outcome::NotVouched && !notice.text.mentions_me);
}

#[tokio::test]
async fn stops_when_the_time_is_up_and_closes_the_reader() {
    let clock = ManualClock::default();
    let phone = Phone::new([chat()], None);
    let (room, id) = (CHAT.into(), "$event".into());
    let mut waiting = Box::pin(notice(phone.app(), &clock, &room, &id, LIMIT));
    assert!(waiting.as_mut().now_or_never().is_none());
    clock.advance(LIMIT - Duration::from_millis(1));
    assert!(waiting.as_mut().now_or_never().is_none());
    assert!(!phone.closed.load(Ordering::SeqCst));
    clock.advance(Duration::from_millis(1));
    let notice = waiting.await;
    // What it knew by then.
    assert_eq!((notice.outcome, notice.text.title), (Outcome::TimedOut, some("Bob")));
    assert!(phone.closed.load(Ordering::SeqCst));
}

/// Swift and Kotlin read this.
#[test]
fn a_notice_as_json() {
    let shown = |notice: &Notice| serde_json::to_value(notice).unwrap();
    let mut phone = Phone::new(channel(JoinMode::Approval), Ok(of_channel(CAROL, text("hello")))).showing_all();
    phone.language = Some(Language::ChineseSimplified);
    let notice = phone.notice();
    let expected = json!({
        "outcome": "read",
        "is_news": true,
        "language": "zh-Hans",
        "title": "Garden",
        "community": "Birds",
        "sender": "Carol",
        "mentions_me": false,
        "kind": "text",
        "text": "hello",
        "badge": 1,
        "number": 1,
    });
    assert_eq!(shown(&notice), expected);
    // A log has nothing of it.
    assert_eq!(format!("{notice:?}"), "Notice { outcome: Read, .. }");

    let mut to_me = of_channel(CAROL, text("hello"));
    to_me.content["m.mentions"] = json!({ "user_ids": [ME] });
    phone.answer = Some(Ok(to_me));
    assert_eq!(shown(&phone.notice())["mentions_me"], true);
    phone.answer = Some(Ok(of_channel(ME, text("hello"))));
    let expected = json!({
        "outcome": "no_news",
        "is_news": false,
        "badge": 1,
        "number": 1,
        "language": "zh-Hans",
        "mentions_me": false,
        "kind": "message",
    });
    assert_eq!(shown(&phone.notice()), expected);
    let notice = Notice::new(Outcome::NotSetUp, Text::default());
    let expected = json!({ "outcome": "not_set_up", "is_news": true, "mentions_me": false, "kind": "message" });
    assert_eq!(shown(&notice), expected);
}
